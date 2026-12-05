use core::cell::{Cell, RefCell};
use core::f64::consts::{FRAC_PI_2, PI};
use core::time::Duration;
use std::sync::{Once, OnceLock};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{Message, class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use objc2_ui_kit::UIEdgeInsets;

use astral_core::render::tooltip::{self, AstralTooltipRect};

use crate::phoenix::image::window;
use crate::runtime::core_graphics::{Bezier, color_of, rgb, shape_layer};
use crate::runtime::shared::Shared;
use crate::runtime::swizzle::{self, Kind};

const TAP_PREFIX: &str = "astral.tap.";
const TAG_PREFIX: &str = "astral.tag.";
const KEYBOARD_GUARD: f64 = 0.6;
const NEARBY_SLOP: CGFloat = 16.0;
const NEARBY_SEARCH_LIMIT: usize = 400;
const NEARBY_LEVELS: usize = 3;
const FADE_SECONDS: f64 = 0.15;
const FONT_SIZE: CGFloat = 13.0;
const TOUCH_BEGAN: isize = 0;
const LIGHT_STYLE: isize = 1;
const SHADOW_OPACITY: f32 = 0.24;
const SHADOW_RADIUS: CGFloat = 6.0;
const SHADOW_OFFSET: CGSize = CGSize {
    width: 0.0,
    height: 2.0,
};

type Resign = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
type EndEditing = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Bool) -> Bool;

unsafe extern "C" {
    static UIFontWeightMedium: CGFloat;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CGRectContainsPoint(rect: CGRect, point: CGPoint) -> bool;
    fn CGRectInset(rect: CGRect, dx: CGFloat, dy: CGFloat) -> CGRect;
}

static TEXT_VIEW_RESIGN: OnceLock<Resign> = OnceLock::new();
static TEXT_FIELD_RESIGN: OnceLock<Resign> = OnceLock::new();
static END_EDITING: OnceLock<EndEditing> = OnceLock::new();

thread_local! {
    static LAST_TOUCH: Cell<CGPoint> = const { Cell::new(CGPoint::new(0.0, 0.0)) };
    static ANCHOR: RefCell<Option<Weak<AnyObject>>> = const { RefCell::new(None) };
    static TOOLTIP: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static OPENING_TOUCH: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static KEEP_KEYBOARD_UNTIL: Cell<f64> = const { Cell::new(0.0) };
}

fn is_pressable(view: &AnyObject) -> bool {
    let identifier: Option<Retained<NSString>> =
        unsafe { msg_send![view, accessibilityIdentifier] };
    identifier.is_some_and(|identifier| {
        let identifier = identifier.to_string();
        identifier.starts_with(TAP_PREFIX) || identifier.starts_with(TAG_PREFIX)
    })
}

fn superview(view: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![view, superview] }
}

fn tap_anchor(view: &AnyObject) -> Option<Retained<AnyObject>> {
    core::iter::successors(Some(view.retain()), |current| superview(current))
        .find(|current| is_pressable(current))
}

fn window_frame(view: &AnyObject) -> CGRect {
    let bounds: CGRect = unsafe { msg_send![view, bounds] };
    let nothing: *const AnyObject = core::ptr::null();
    unsafe { msg_send![view, convertRect: bounds, toView: nothing] }
}

fn nearby_tap_view(touched: &AnyObject, point: CGPoint) -> Option<Retained<AnyObject>> {
    let root = core::iter::successors(Some(touched.retain()), |current| superview(current))
        .take(NEARBY_LEVELS + 1)
        .last()?;
    let mut pending = std::collections::VecDeque::from([root]);
    let mut best: Option<(Retained<AnyObject>, CGFloat)> = None;
    let mut visited = 0;
    while let Some(view) = pending.pop_front() {
        if visited >= NEARBY_SEARCH_LIMIT {
            break;
        }
        visited += 1;
        let hidden: bool = unsafe { msg_send![&*view, isHidden] };
        if !hidden && is_pressable(&view) {
            let frame = window_frame(&view);
            let area = frame.size.width * frame.size.height;
            let near = unsafe {
                CGRectContainsPoint(CGRectInset(frame, -NEARBY_SLOP, -NEARBY_SLOP), point)
            };
            if near && best.as_ref().is_none_or(|(_, smallest)| area < *smallest) {
                best = Some((view.clone(), area));
            }
        }
        let children: Retained<objc2_foundation::NSArray<AnyObject>> =
            unsafe { msg_send![&*view, subviews] };
        pending.extend(children.iter());
    }
    best.map(|(view, _)| view)
}

fn animate(update: impl Fn() + 'static, finished: impl Fn() + 'static) {
    let animations = RcBlock::new(update);
    let completion = RcBlock::new(move |_: Bool| finished());
    let _: () = unsafe {
        msg_send![class!(UIView), animateWithDuration: FADE_SECONDS, animations: &*animations, completion: &*completion]
    };
}

fn set_alpha(view: &AnyObject, alpha: CGFloat) {
    let _: () = unsafe { msg_send![view, setAlpha: alpha] };
}

fn dismiss_tooltip() {
    let Some(shown) = TOOLTIP.take() else {
        return;
    };
    let fading = shown.clone();
    animate(
        move || set_alpha(&fading, 0.0),
        move || {
            let _: () = unsafe { msg_send![&*shown, removeFromSuperview] };
        },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralNoteTouch(touch: &AnyObject) {
    let phase: isize = unsafe { msg_send![touch, phase] };
    let is_opening = || {
        OPENING_TOUCH.with_borrow(|opening| {
            opening
                .as_deref()
                .is_some_and(|opening| core::ptr::eq(opening, touch))
        })
    };
    if phase == TOUCH_BEGAN {
        if TOOLTIP.with_borrow(Option::is_some) && !is_opening() {
            dismiss_tooltip();
        }
        let nothing: *const AnyObject = core::ptr::null();
        let point: CGPoint = unsafe { msg_send![touch, locationInView: nothing] };
        LAST_TOUCH.set(point);
        let view: Option<Retained<AnyObject>> = unsafe { msg_send![touch, view] };
        let anchor =
            view.and_then(|view| tap_anchor(&view).or_else(|| nearby_tap_view(&view, point)));
        ANCHOR.set(anchor.as_deref().map(Weak::new));
        OPENING_TOUCH.set(Some(touch.retain()));
    }
    if ANCHOR.with_borrow(|anchor| anchor.as_ref().and_then(Weak::load).is_some()) && is_opening() {
        KEEP_KEYBOARD_UNTIL.set(unsafe { CFAbsoluteTimeGetCurrent() } + KEYBOARD_GUARD);
    }
}

fn keeping_keyboard() -> bool {
    let now = unsafe { CFAbsoluteTimeGetCurrent() };
    now < KEEP_KEYBOARD_UNTIL.get()
}

unsafe extern "C-unwind" fn text_view_resign(view: *mut AnyObject, selector: Sel) -> Bool {
    if keeping_keyboard() {
        return Bool::NO;
    }
    TEXT_VIEW_RESIGN
        .get()
        .map_or(Bool::YES, |original| unsafe { original(view, selector) })
}

unsafe extern "C-unwind" fn text_field_resign(field: *mut AnyObject, selector: Sel) -> Bool {
    if keeping_keyboard() {
        return Bool::NO;
    }
    TEXT_FIELD_RESIGN
        .get()
        .map_or(Bool::YES, |original| unsafe { original(field, selector) })
}

unsafe extern "C-unwind" fn end_editing(view: *mut AnyObject, selector: Sel, force: Bool) -> Bool {
    if keeping_keyboard() {
        return Bool::NO;
    }
    END_EDITING.get().map_or(Bool::YES, |original| unsafe {
        original(view, selector, force)
    })
}

fn hook_resign(class: &AnyClass, replacement: Resign, original: &OnceLock<Resign>) {
    let replacement = unsafe { core::mem::transmute::<Resign, Imp>(replacement) };
    if let Some(previous) = unsafe {
        swizzle::replace(
            class,
            &Kind::Instance,
            sel!(resignFirstResponder),
            replacement,
        )
    } {
        let _ = original.set(unsafe { core::mem::transmute::<Imp, Resign>(previous) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallTooltips() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        hook_resign(class!(UITextView), text_view_resign, &TEXT_VIEW_RESIGN);
        hook_resign(class!(UITextField), text_field_resign, &TEXT_FIELD_RESIGN);
        let replacement = unsafe { core::mem::transmute::<EndEditing, Imp>(end_editing) };
        if let Some(previous) = unsafe {
            swizzle::replace(
                class!(UIView),
                &Kind::Instance,
                sel!(endEditing:),
                replacement,
            )
        } {
            let _ = END_EDITING.set(unsafe { core::mem::transmute::<Imp, EndEditing>(previous) });
        }
    });
}

fn is_dark(window: &AnyObject) -> bool {
    let traits: Retained<AnyObject> = unsafe { msg_send![window, traitCollection] };
    let style: isize = unsafe { msg_send![&*traits, userInterfaceStyle] };
    style != LIGHT_STYLE
}

fn bubble_color(window: &AnyObject) -> Retained<AnyObject> {
    if is_dark(window) {
        rgb(0x3A, 0x3B, 0x41)
    } else {
        rgb(0xFF, 0xFF, 0xFF)
    }
}

fn text_color(window: &AnyObject) -> Retained<AnyObject> {
    if is_dark(window) {
        rgb(0xDB, 0xDE, 0xE1)
    } else {
        rgb(0x31, 0x33, 0x38)
    }
}

fn bubble_path(body: CGSize, arrow_x: CGFloat, arrow_up: bool) -> Bezier {
    let radius = tooltip::RADIUS;
    let half = tooltip::ARROW_HALF_WIDTH;
    let top = if arrow_up { tooltip::ARROW_HEIGHT } else { 0.0 };
    let bottom = top + body.height;
    let right = body.width;
    let path = Bezier::new();
    path.move_to(radius, top);
    if arrow_up {
        path.line_to(arrow_x - half, top);
        path.line_to(arrow_x, 0.0);
        path.line_to(arrow_x + half, top);
    }
    path.line_to(right - radius, top);
    path.arc(
        CGPoint::new(right - radius, top + radius),
        radius,
        -FRAC_PI_2,
        0.0,
    );
    path.line_to(right, bottom - radius);
    path.arc(
        CGPoint::new(right - radius, bottom - radius),
        radius,
        0.0,
        FRAC_PI_2,
    );
    if !arrow_up {
        path.line_to(arrow_x + half, bottom);
        path.line_to(arrow_x, bottom + tooltip::ARROW_HEIGHT);
        path.line_to(arrow_x - half, bottom);
    }
    path.line_to(radius, bottom);
    path.arc(CGPoint::new(radius, bottom - radius), radius, FRAC_PI_2, PI);
    path.line_to(0.0, top + radius);
    path.arc(CGPoint::new(radius, top + radius), radius, PI, -FRAC_PI_2);
    path.close();
    path
}

fn anchor_rect(window: &AnyObject) -> AstralTooltipRect {
    let anchor = ANCHOR.with_borrow(|anchor| anchor.as_ref().and_then(Weak::load));
    let home: Option<Retained<AnyObject>> = anchor
        .as_ref()
        .and_then(|anchor| unsafe { msg_send![&**anchor, window] });
    match anchor {
        Some(anchor) if home.is_some_and(|home| core::ptr::eq(&*home, window)) => {
            let bounds: CGRect = unsafe { msg_send![&*anchor, bounds] };
            let frame: CGRect = unsafe { msg_send![&*anchor, convertRect: bounds, toView: window] };
            AstralTooltipRect {
                x: frame.origin.x,
                y: frame.origin.y,
                width: frame.size.width,
                height: frame.size.height,
            }
        }
        _ => {
            let point = LAST_TOUCH.get();
            tooltip::touch_anchor(point.x, point.y)
        }
    }
}

fn make_label(text: &NSString, window: &AnyObject) -> Retained<AnyObject> {
    let label: Retained<AnyObject> = unsafe { msg_send![class!(UILabel), new] };
    let font: Retained<AnyObject> = unsafe {
        msg_send![class!(UIFont), systemFontOfSize: FONT_SIZE, weight: UIFontWeightMedium]
    };
    let _: () = unsafe { msg_send![&*label, setText: text] };
    let _: () = unsafe { msg_send![&*label, setTextColor: &*text_color(window)] };
    let _: () = unsafe { msg_send![&*label, setFont: &*font] };
    let _: () = unsafe { msg_send![&*label, setNumberOfLines: 0isize] };
    label
}

fn tooltip_view(text: &NSString, window: &AnyObject) -> Retained<AnyObject> {
    let label = make_label(text, window);
    let fitted: CGSize = unsafe {
        msg_send![&*label, sizeThatFits: CGSize::new(tooltip::MAX_TEXT_WIDTH, CGFloat::MAX)]
    };
    let bounds: CGRect = unsafe { msg_send![window, bounds] };
    let insets: UIEdgeInsets = unsafe { msg_send![window, safeAreaInsets] };
    let (width, height) = tooltip::body_size(fitted.width, fitted.height);
    let placed = tooltip::place(
        anchor_rect(window),
        width,
        height,
        bounds.size.width,
        insets.top,
    );
    let frame = CGRect::new(
        CGPoint::new(placed.x, placed.y),
        CGSize::new(placed.width, placed.height),
    );
    let bubble: Retained<AnyObject> =
        unsafe { msg_send![msg_send![class!(UIView), alloc], initWithFrame: frame] };
    let _: () = unsafe { msg_send![&*bubble, setUserInteractionEnabled: false] };
    let _: () = unsafe { msg_send![&*bubble, setIsAccessibilityElement: true] };
    let _: () = unsafe { msg_send![&*bubble, setAccessibilityLabel: text] };
    let body = CGSize::new(placed.width, placed.height - tooltip::ARROW_HEIGHT);
    let path = bubble_path(body, placed.arrow_x, placed.below);
    let shape = shape_layer(&path.0, &bubble_color(window));
    let black: Retained<AnyObject> = unsafe { msg_send![class!(UIColor), blackColor] };
    let _: () = unsafe { msg_send![&*shape, setShadowColor: color_of(&black)] };
    let _: () = unsafe { msg_send![&*shape, setShadowOpacity: SHADOW_OPACITY] };
    let _: () = unsafe { msg_send![&*shape, setShadowRadius: SHADOW_RADIUS] };
    let _: () = unsafe { msg_send![&*shape, setShadowOffset: SHADOW_OFFSET] };
    let layer: Retained<AnyObject> = unsafe { msg_send![&*bubble, layer] };
    let _: () = unsafe { msg_send![&*layer, addSublayer: &*shape] };
    let top = if placed.below {
        tooltip::ARROW_HEIGHT
    } else {
        0.0
    } + tooltip::PADDING_Y;
    let label_frame = CGRect::new(
        CGPoint::new(tooltip::PADDING_X, top),
        CGSize::new(fitted.width.ceil(), fitted.height.ceil()),
    );
    let _: () = unsafe { msg_send![&*label, setFrame: label_frame] };
    let _: () = unsafe { msg_send![&*bubble, addSubview: &*label] };
    bubble
}

fn show(text: &NSString) {
    let Some(window) = window() else {
        return;
    };
    if let Some(previous) = TOOLTIP.take() {
        let _: () = unsafe { msg_send![&*previous, removeFromSuperview] };
    }
    let bubble = tooltip_view(text, &window);
    set_alpha(&bubble, 0.0);
    let _: () = unsafe { msg_send![&*window, addSubview: &*bubble] };
    TOOLTIP.set(Some(bubble.clone()));
    let appearing = bubble.clone();
    animate(move || set_alpha(&appearing, 1.0), || {});
    let visible = Duration::from_millis(u64::from(tooltip::VISIBLE_MS));
    let later = DispatchTime::try_from(visible).unwrap_or(DispatchTime::NOW);
    let shown = Shared(bubble);
    let _ = DispatchQueue::main().after(later, move || {
        let current = TOOLTIP.with_borrow(|tooltip| {
            tooltip
                .as_deref()
                .is_some_and(|tooltip| core::ptr::eq(tooltip, shown.get()))
        });
        if current {
            dismiss_tooltip();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralShowTooltip(text: &NSString) {
    let text = Shared(text.retain());
    DispatchQueue::main().exec_async(move || show(text.get()));
}
