use core::cell::{Cell, RefCell};
use core::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{Message, class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSString};
use objc2_ui_kit::UIImageRenderingMode;

use astral_core::lua::enums::Event;
use astral_core::render::cutout::{self, AstralCutoutFrame, Kind};

use crate::runtime::core_graphics::path_of;

const PHONE_IDIOM: isize = 0;
const ACTIVE_STATE: isize = 0;
const OCCLUSION_OPTIONS: usize = 1;
const BOTTOM_CORNERS: usize = 4 | 8;
const ALL_CORNERS: usize = usize::MAX;
const FADE_SECONDS: f64 = 0.2;
const FIRST_LAYOUT_DELAY: Duration = Duration::from_secs(1);
const SHOW_DELAY: Duration = Duration::from_millis(500);
const SCREEN_CHANGE_SETTLE: Duration = Duration::from_millis(500);
const ASPECT_FIT: isize = 1;

unsafe extern "C" {
    static UIApplicationDidBecomeActiveNotification: &'static NSString;
    static UIApplicationWillResignActiveNotification: &'static NSString;
    fn CGRectIsNull(rect: CGRect) -> bool;
    fn CGRectIntersectsRect(first: CGRect, second: CGRect) -> bool;
    fn CGRectContainsRect(outer: CGRect, inner: CGRect) -> bool;
    fn CGRectEqualToRect(first: CGRect, second: CGRect) -> bool;
}

thread_local! {
    static OVERLAY: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static OVERLAY_WINDOW: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static HINGE_INTERACTION: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static HINGE_WINDOW: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static UNDER_DISPLAY_CAMERA_SCREENS: RefCell<Vec<CGSize>> = const { RefCell::new(Vec::new()) };
    static INITIALIZED: Cell<bool> = const { Cell::new(false) };
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static SCREEN_CHANGES: Cell<u64> = const { Cell::new(0) };
}

fn same(first: Option<&AnyObject>, second: &AnyObject) -> bool {
    first.is_some_and(|first| core::ptr::eq(first, second))
}

fn responds(object: &AnyObject, selector: objc2::runtime::Sel) -> bool {
    unsafe { msg_send![object, respondsToSelector: selector] }
}

fn remove_overlay() {
    if let Some(overlay) = OVERLAY.take() {
        let _: () = unsafe { msg_send![&*overlay, removeFromSuperview] };
    }
    OVERLAY_WINDOW.set(None);
}

fn screen_size(window: &AnyObject) -> CGSize {
    let screen: Retained<AnyObject> = unsafe { msg_send![window, screen] };
    let bounds: CGRect = unsafe { msg_send![&*screen, bounds] };
    bounds.size
}

fn occlusion_kind() -> Option<Retained<AnyObject>> {
    let kinds = AnyClass::get(c"UIViewReservedRegionKind")?;
    let selector = sel!(occlusionRegionKind);
    let available: bool = unsafe { msg_send![kinds, respondsToSelector: selector] };
    if !available {
        return None;
    }
    unsafe { msg_send![kinds, occlusionRegionKind] }
}

fn occlusion_regions(window: &AnyObject) -> Option<Vec<Option<CGRect>>> {
    if !responds(window, sel!(reservedRegionsOfKind:options:)) {
        return None;
    }
    let kind = occlusion_kind()?;
    let regions: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![window, reservedRegionsOfKind: &*kind, options: OCCLUSION_OPTIONS] };
    let frames = regions
        .iter()
        .flat_map(|regions| regions.iter())
        .map(|region| {
            let readable = responds(&region, sel!(frame)) && responds(&region, sel!(isActive));
            let active: bool = readable && unsafe { msg_send![&*region, isActive] };
            active.then(|| -> CGRect { unsafe { msg_send![&*region, frame] } })
        });
    Some(frames.collect())
}

fn overlay_allowed(window: &AnyObject, frame: CGRect) -> bool {
    if !responds(window, sel!(reservedRegionsOfKind:options:)) {
        return true;
    }
    let Some(regions) = occlusion_regions(window) else {
        return false;
    };
    let has_active = regions
        .iter()
        .flatten()
        .any(|region| unsafe { CGRectIntersectsRect(frame, *region) });
    let has_inactive = regions.iter().any(Option::is_none);
    let screen = screen_size(window);
    let previously_inactive = UNDER_DISPLAY_CAMERA_SCREENS.with_borrow_mut(|screens| {
        if has_inactive && !screens.contains(&screen) {
            screens.push(screen);
        }
        screens.contains(&screen)
    });
    cutout::overlay_allowed(has_active, has_inactive, previously_inactive)
}

fn is_active() -> bool {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let state: isize = unsafe { msg_send![&*application, applicationState] };
    state == ACTIVE_STATE
}

fn update_for_reserved_regions() {
    DispatchQueue::main().exec_async(|| {
        if is_active() {
            show_overlay();
        } else {
            remove_overlay();
        }
    });
}

fn emit_screen_change_when_settled() {
    DispatchQueue::main().exec_async(|| {
        let change = SCREEN_CHANGES.get() + 1;
        SCREEN_CHANGES.set(change);
        after(SCREEN_CHANGE_SETTLE, move || {
            if SCREEN_CHANGES.get() == change {
                crate::launch::bootstrap::emit_host_event(Event::ScreenChange);
            }
        });
    });
}

fn observe_hinge(window: Option<&AnyObject>) {
    let Some(window) = window else {
        return;
    };
    if HINGE_WINDOW.with_borrow(|current| same(current.as_deref(), window)) {
        return;
    }
    if let (Some(previous), Some(interaction)) = (
        HINGE_WINDOW.take(),
        HINGE_INTERACTION.with_borrow(Clone::clone),
    ) {
        let _: () = unsafe { msg_send![&*previous, removeInteraction: &*interaction] };
    }
    HINGE_WINDOW.set(Some(window.retain()));
    let Some(hinge) = AnyClass::get(c"UIHingeInteraction") else {
        return;
    };
    let initializer = sel!(initWithUpdateHandler:);
    let available: bool = unsafe { msg_send![hinge, instancesRespondToSelector: initializer] };
    if !available {
        return;
    }
    let handler = RcBlock::new(|_: *mut AnyObject, _: *mut AnyObject| {
        update_for_reserved_regions();
        emit_screen_change_when_settled();
    });
    let allocated: objc2::rc::Allocated<AnyObject> = unsafe { msg_send![hinge, alloc] };
    let interaction: Option<Retained<AnyObject>> =
        unsafe { msg_send![allocated, initWithUpdateHandler: &*handler] };
    if let Some(interaction) = &interaction {
        let _: () = unsafe { msg_send![window, addInteraction: &**interaction] };
    }
    HINGE_INTERACTION.set(interaction);
}

fn system_cutout(window: &AnyObject) -> Option<CGRect> {
    let traits: Retained<AnyObject> = unsafe { msg_send![window, traitCollection] };
    let idiom: isize = unsafe { msg_send![&*traits, userInterfaceIdiom] };
    if idiom != PHONE_IDIOM {
        return None;
    }
    let screen: Retained<AnyObject> = unsafe { msg_send![window, screen] };
    if !responds(&screen, sel!(_exclusionArea)) {
        return None;
    }
    let shape: Option<Retained<AnyObject>> = unsafe { msg_send![&*screen, _exclusionArea] };
    let shape = shape.filter(|shape| responds(shape, sel!(rect)))?;
    let rect: CGRect = unsafe { msg_send![&*shape, rect] };
    let missing = unsafe { CGRectIsNull(rect) };
    (!missing).then_some(rect)
}

pub fn screen_regions(window: &AnyObject) -> Vec<CGRect> {
    let screen: Retained<AnyObject> = unsafe { msg_send![window, screen] };
    let space: Retained<AnyObject> = unsafe { msg_send![&*screen, coordinateSpace] };
    let in_window = |frame: CGRect| -> CGRect {
        unsafe { msg_send![window, convertRect: frame, fromCoordinateSpace: &*space] }
    };
    let regions = occlusion_regions(window).unwrap_or_default();
    let mut frames: Vec<CGRect> = regions.into_iter().flatten().map(in_window).collect();
    if let Some(cutout) = system_cutout(window).map(in_window)
        && !frames
            .iter()
            .any(|region| unsafe { CGRectContainsRect(*region, cutout) })
    {
        frames.push(cutout);
    }
    frames
}

fn key_window() -> Option<Retained<AnyObject>> {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    scenes
        .iter()
        .filter(|scene| unsafe { msg_send![&**scene, isKindOfClass: class!(UIWindowScene)] })
        .find_map(|scene| {
            let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
            windows
                .iter()
                .find(|window| unsafe { msg_send![&**window, isKeyWindow] })
        })
}

fn area_of(rect: CGRect) -> AstralCutoutFrame {
    AstralCutoutFrame {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn logo_view(kind: Kind, area: AstralCutoutFrame) -> Retained<AnyObject> {
    let logo = cutout::logo_frame(kind, area);
    let frame = CGRect::new(
        CGPoint::new(logo.x, logo.y),
        CGSize::new(logo.width, logo.height),
    );
    let image_view: Retained<AnyObject> =
        unsafe { msg_send![msg_send![class!(UIImageView), alloc], initWithFrame: frame] };
    let directory = crate::launch::bootstrap::resource_directory();
    let svg = std::fs::read_to_string(format!("{directory}/assets/logo.svg")).unwrap_or_default();
    let points: CGFloat = logo.width.max(logo.height);
    let image = crate::assets::svg_raster::render(
        &NSString::from_str(&svg),
        points,
        UIImageRenderingMode::AlwaysOriginal,
    );
    let _: () = unsafe { msg_send![&*image_view, setImage: image.as_deref()] };
    let _: () = unsafe { msg_send![&*image_view, setContentMode: ASPECT_FIT] };
    image_view
}

fn overlay_view(frame: CGRect, kind: Kind, area: AstralCutoutFrame) -> Retained<AnyObject> {
    let overlay: Retained<AnyObject> =
        unsafe { msg_send![msg_send![class!(UIView), alloc], initWithFrame: frame] };
    let black: Retained<AnyObject> = unsafe { msg_send![class!(UIColor), blackColor] };
    let _: () = unsafe { msg_send![&*overlay, setBackgroundColor: &*black] };
    let _: () = unsafe { msg_send![&*overlay, setAlpha: 0.0 as CGFloat] };
    let _: () = unsafe { msg_send![&*overlay, setHidden: true] };
    let _: () = unsafe { msg_send![&*overlay, setUserInteractionEnabled: false] };
    let corners = if matches!(kind, Kind::Notch) {
        BOTTOM_CORNERS
    } else {
        ALL_CORNERS
    };
    let radius = cutout::corner_radius(kind, area);
    let bounds: CGRect = unsafe { msg_send![&*overlay, bounds] };
    let path: Retained<AnyObject> = unsafe {
        msg_send![class!(UIBezierPath), bezierPathWithRoundedRect: bounds, byRoundingCorners: corners, cornerRadii: CGSize::new(radius, radius)]
    };
    let mask: Retained<AnyObject> = unsafe { msg_send![class!(CAShapeLayer), layer] };
    let _: () = unsafe { msg_send![&*mask, setPath: path_of(&path)] };
    let layer: Retained<AnyObject> = unsafe { msg_send![&*overlay, layer] };
    let _: () = unsafe { msg_send![&*layer, setMask: &*mask] };
    let _: () = unsafe { msg_send![&*overlay, addSubview: &*logo_view(kind, area)] };
    overlay
}

fn create_overlay() {
    let Some(window) = key_window() else {
        return;
    };
    let Some(frame) = system_cutout(&window) else {
        return;
    };
    observe_hinge(Some(&window));
    if !overlay_allowed(&window, frame) {
        remove_overlay();
        return;
    }
    let area = area_of(frame);
    let bounds: CGRect = unsafe { msg_send![&*window, bounds] };
    let contained = unsafe { CGRectContainsRect(bounds, frame) };
    let Some(kind) = cutout::kind(area).filter(|_| contained) else {
        return;
    };
    let unchanged = OVERLAY.with_borrow(|overlay| {
        overlay.as_ref().is_some_and(|overlay| {
            let current: CGRect = unsafe { msg_send![&**overlay, frame] };
            unsafe { CGRectEqualToRect(current, frame) }
        })
    }) && OVERLAY_WINDOW.with_borrow(|current| same(current.as_deref(), &window));
    if unchanged {
        return;
    }
    remove_overlay();
    let overlay = overlay_view(frame, kind, area);
    let _: () = unsafe { msg_send![&*window, addSubview: &*overlay] };
    let _: () = unsafe { msg_send![&*window, bringSubviewToFront: &*overlay] };
    OVERLAY.set(Some(overlay));
    OVERLAY_WINDOW.set(Some(window));
}

fn is_hidden(overlay: &AnyObject) -> bool {
    unsafe { msg_send![overlay, isHidden] }
}

fn show_overlay() {
    if !ENABLED.get() {
        return;
    }
    observe_hinge(key_window().as_deref());
    create_overlay();
    let Some(overlay) = OVERLAY
        .with_borrow(Clone::clone)
        .filter(|overlay| is_hidden(overlay))
    else {
        return;
    };
    let _: () = unsafe { msg_send![&*overlay, setHidden: false] };
    let animations = RcBlock::new(move || {
        let _: () = unsafe { msg_send![&*overlay, setAlpha: 1.0 as CGFloat] };
    });
    let _: () = unsafe {
        msg_send![class!(UIView), animateWithDuration: FADE_SECONDS, animations: &*animations]
    };
}

fn hide_overlay() {
    let Some(overlay) = OVERLAY
        .with_borrow(Clone::clone)
        .filter(|overlay| !is_hidden(overlay))
    else {
        return;
    };
    let _: () = unsafe { msg_send![&*overlay, setHidden: true] };
    let _: () = unsafe { msg_send![&*overlay, setAlpha: 0.0 as CGFloat] };
}

fn observe(center: &AnyObject, name: &NSString, action: fn()) {
    let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
    let handler = RcBlock::new(move |_: *mut AnyObject| DispatchQueue::main().exec_async(action));
    let nothing: *const AnyObject = core::ptr::null();
    let _: Retained<AnyObject> = unsafe {
        msg_send![center, addObserverForName: name, object: nothing, queue: &*main, usingBlock: &*handler]
    };
}

fn after(delay: Duration, action: impl FnOnce() + Send + 'static) {
    let later = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(later, action);
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInitializeDynamicCutout() {
    if INITIALIZED.replace(true) {
        return;
    }
    if key_window().is_some_and(|window| system_cutout(&window).is_none()) {
        return;
    }
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    observe(
        &center,
        unsafe { UIApplicationDidBecomeActiveNotification },
        show_overlay,
    );
    observe(
        &center,
        unsafe { UIApplicationWillResignActiveNotification },
        hide_overlay,
    );
    after(FIRST_LAYOUT_DELAY, || {
        create_overlay();
        after(SHOW_DELAY, show_overlay);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSetDynamicCutoutEnabled(enabled: Bool) {
    let enabled = enabled.as_bool();
    DispatchQueue::main().exec_async(move || {
        ENABLED.set(enabled);
        if !enabled {
            hide_overlay();
            return;
        }
        AstralInitializeDynamicCutout();
        if is_active() {
            show_overlay();
        }
    });
}
