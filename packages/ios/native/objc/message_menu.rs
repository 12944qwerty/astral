use core::cell::RefCell;
use core::time::Duration;
use std::sync::{Once, OnceLock};

use block2::{DynBlock, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::ffi::{
    class_getInstanceMethod, class_replaceMethod, method_getImplementation, method_getTypeEncoding,
    method_setImplementation,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{Message, class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect};
use objc2_foundation::{NSArray, NSHashTable, NSString};

use super::phoenix_image::window as phoenix_window;
use super::shared::Sendable;

const OVERFLOW_ACTION_PREFIX: &str = "astral.tap.overflow.";
const CHANNEL_PREFIX: &str = "navigation.channel:";
const TOUCHES: isize = 0;
const BEGAN: isize = 0;
const MESSAGE_DEPTH: u32 = 12;
const LABEL_DEPTH: usize = 6;
const INVISIBLE_ALPHA: CGFloat = 0.01;
const OVERLAY_ESCAPE: Duration = Duration::from_millis(300);

type SendEvent = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
type HitTest =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, CGPoint, *mut AnyObject) -> *mut AnyObject;

unsafe extern "C" {
    fn AstralNoteTouch(touch: &AnyObject);
    fn AstralPhoenixRefreshDecorations();
    fn CGRectContainsPoint(rect: CGRect, point: CGPoint) -> bool;
}

static ORIGINAL_SEND_EVENT: OnceLock<SendEvent> = OnceLock::new();
static ORIGINAL_HIT_TEST: OnceLock<HitTest> = OnceLock::new();

thread_local! {
    static OVERFLOW_ACTIONS: RefCell<Option<Retained<NSHashTable<AnyObject>>>> = const { RefCell::new(None) };
}

fn identifier_of(view: &AnyObject) -> Option<String> {
    let identifier: Option<Retained<NSString>> =
        unsafe { msg_send![view, accessibilityIdentifier] };
    identifier
        .map(|identifier| identifier.to_string())
        .filter(|identifier| !identifier.is_empty())
}

fn superview(view: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![view, superview] }
}

fn ancestors(view: &AnyObject) -> impl Iterator<Item = Retained<AnyObject>> {
    core::iter::successors(Some(view.retain()), |current| superview(current))
}

fn is_overflow_action(view: &AnyObject) -> bool {
    identifier_of(view).is_some_and(|identifier| identifier.starts_with(OVERFLOW_ACTION_PREFIX))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralTrackOverflowAction(view: &AnyObject) {
    if !is_overflow_action(view) {
        return;
    }
    OVERFLOW_ACTIONS.with_borrow_mut(|actions| {
        actions
            .get_or_insert_with(NSHashTable::weakObjectsHashTable)
            .addObject(Some(view));
    });
}

fn visible_at_point(view: &AnyObject, window: &AnyObject, point: CGPoint) -> bool {
    for ancestor in ancestors(view).take_while(|ancestor| !core::ptr::eq(&**ancestor, window)) {
        let hidden: bool = unsafe { msg_send![&*ancestor, isHidden] };
        let alpha: CGFloat = unsafe { msg_send![&*ancestor, alpha] };
        let interactive: bool = unsafe { msg_send![&*ancestor, isUserInteractionEnabled] };
        if hidden || alpha < INVISIBLE_ALPHA || !interactive {
            return false;
        }
        let clips: bool = unsafe { msg_send![&*ancestor, clipsToBounds] };
        if !core::ptr::eq(&*ancestor, view) && clips {
            let bounds: CGRect = unsafe { msg_send![&*ancestor, bounds] };
            let local: CGPoint =
                unsafe { msg_send![&*ancestor, convertPoint: point, fromView: window] };
            if !unsafe { CGRectContainsPoint(bounds, local) } {
                return false;
            }
        }
    }
    true
}

fn topmost(controller: Retained<AnyObject>) -> Retained<AnyObject> {
    let mut top = controller;
    loop {
        let presented: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*top, presentedViewController] };
        match presented {
            Some(presented) => top = presented,
            None => return top,
        }
    }
}

fn overflow_hit(
    window: &AnyObject,
    point: CGPoint,
    event: &AnyObject,
) -> Option<Retained<AnyObject>> {
    let actions = OVERFLOW_ACTIONS.with_borrow(Clone::clone)?;
    if actions.count() == 0 {
        return None;
    }
    let key: bool = unsafe { msg_send![window, isKeyWindow] };
    if !key {
        return None;
    }
    let root: Option<Retained<AnyObject>> = unsafe { msg_send![window, rootViewController] };
    let active: Retained<AnyObject> = unsafe { msg_send![&*topmost(root?), view] };
    let views: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*actions, allObjects] };
    views.iter().find_map(|view| {
        let home: Option<Retained<AnyObject>> = unsafe { msg_send![&*view, window] };
        let inside: bool = unsafe { msg_send![&*view, isDescendantOfView: &*active] };
        let candidate = home.is_some_and(|home| core::ptr::eq(&*home, window))
            && is_overflow_action(&view)
            && inside
            && visible_at_point(&view, window, point);
        if !candidate {
            return None;
        }
        let local: CGPoint = unsafe { msg_send![&*view, convertPoint: point, fromView: window] };
        unsafe { msg_send![&*view, hitTest: local, withEvent: event] }
    })
}

unsafe extern "C-unwind" fn hit_test(
    window: *mut AnyObject,
    selector: Sel,
    point: CGPoint,
    event: *mut AnyObject,
) -> *mut AnyObject {
    let touches = unsafe { event.as_ref() }.filter(|event| {
        let kind: isize = unsafe { msg_send![*event, type] };
        kind == TOUCHES
    });
    if let (Some(window), Some(event)) = (unsafe { window.as_ref() }, touches)
        && let Some(hit) = overflow_hit(window, point, event)
    {
        return Retained::autorelease_return(hit);
    }
    ORIGINAL_HIT_TEST
        .get()
        .map_or(core::ptr::null_mut(), |original| unsafe {
            original(window, selector, point, event)
        })
}

fn message_in(view: &AnyObject, depth: u32) -> u64 {
    let found = identifier_of(view).map_or(0, |identifier| {
        astral_core::wire::message_menu::message_of_identifier(identifier.as_bytes())
    });
    if found != 0 || depth > MESSAGE_DEPTH {
        return found;
    }
    let children: Retained<NSArray<AnyObject>> = unsafe { msg_send![view, subviews] };
    children
        .iter()
        .map(|child| message_in(&child, depth + 1))
        .find(|message| *message != 0)
        .unwrap_or(0)
}

fn message_at(view: &AnyObject) -> u64 {
    ancestors(view)
        .find(|current| {
            identifier_of(current).is_some_and(|identifier| {
                astral_core::wire::message_menu::is_message_boundary(identifier.as_bytes())
            })
        })
        .map_or(0, |boundary| message_in(&boundary, 0))
}

fn note_pressed_channel(view: &AnyObject) {
    let Some(identifier) = ancestors(view).find_map(|current| {
        identifier_of(&current).filter(|identifier| identifier.starts_with(CHANNEL_PREFIX))
    }) else {
        return;
    };
    unsafe {
        astral_core::wire::ids::astral_wire_note_pressed_identifier(
            identifier.as_ptr(),
            identifier.len(),
        )
    };
}

fn note_pressed_profile_tab(view: &AnyObject) {
    if astral_core::wire::profile_tabs::astral_wire_profile_tab_active() == 0 {
        return;
    }
    let label = ancestors(view).take(LABEL_DEPTH).find_map(|current| {
        let label: Option<Retained<NSString>> = unsafe { msg_send![&*current, accessibilityLabel] };
        label
            .map(|label| label.to_string())
            .filter(|label| !label.is_empty())
    });
    let Some(label) = label else {
        return;
    };
    if unsafe {
        astral_core::wire::profile_tabs::astral_wire_note_pressed_label(label.as_ptr(), label.len())
    } != 0
    {
        unsafe { AstralPhoenixRefreshDecorations() };
    }
}

fn is_kind(object: &AnyObject, class: &AnyClass) -> bool {
    unsafe { msg_send![object, isKindOfClass: class] }
}

fn message_at_row(view: &AnyObject) -> u64 {
    let Some(cell) = ancestors(view).find(|current| is_kind(current, class!(UICollectionViewCell)))
    else {
        return 0;
    };
    let Some(list) = superview(&cell).and_then(|parent| {
        ancestors(&parent).find(|current| is_kind(current, class!(UICollectionView)))
    }) else {
        return 0;
    };
    let path: Option<Retained<AnyObject>> = unsafe { msg_send![&*list, indexPathForCell: &*cell] };
    path.map_or(0, |path| {
        let item: isize = unsafe { msg_send![&*path, item] };
        astral_core::wire::message_menu::astral_wire_message_at_row(item as i64)
    })
}

fn note_touches(event: &AnyObject) {
    let touches: Retained<AnyObject> = unsafe { msg_send![event, allTouches] };
    let touches: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*touches, allObjects] };
    for touch in &touches {
        unsafe { AstralNoteTouch(&touch) };
    }
    let began = touches.iter().find_map(|touch| {
        let phase: isize = unsafe { msg_send![&*touch, phase] };
        let view: Option<Retained<AnyObject>> = unsafe { msg_send![&*touch, view] };
        view.filter(|_| phase == BEGAN)
    });
    let Some(view) = began else {
        return;
    };
    note_pressed_channel(&view);
    note_pressed_profile_tab(&view);
    let message = match message_at(&view) {
        0 => message_at_row(&view),
        found => found,
    };
    if message != 0 {
        astral_core::app::set_menu_message(
            astral_core::wire::ids::astral_wire_current_channel(),
            message,
        );
    }
}

unsafe extern "C-unwind" fn send_event(
    window: *mut AnyObject,
    selector: Sel,
    event: *mut AnyObject,
) {
    if let Some(event) = unsafe { event.as_ref() } {
        let kind: isize = unsafe { msg_send![event, type] };
        if kind == TOUCHES {
            note_touches(event);
        }
    }
    if let Some(original) = ORIGINAL_SEND_EVENT.get() {
        unsafe { original(window, selector, event) };
    }
}

fn top_controller() -> Option<Retained<AnyObject>> {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    let window_scene = class!(UIWindowScene);
    scenes
        .iter()
        .filter(|scene| is_kind(scene, window_scene))
        .flat_map(|scene| {
            let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
            windows.to_vec()
        })
        .find(|window| unsafe { msg_send![&**window, isKeyWindow] })
        .and_then(|window| unsafe { msg_send![&*window, rootViewController] })
        .map(topmost)
}

fn escape_overlay(overlay: &AnyObject) -> bool {
    let escaped: bool = unsafe { msg_send![overlay, accessibilityPerformEscape] };
    let view: Retained<AnyObject> = unsafe { msg_send![overlay, view] };
    escaped || unsafe { msg_send![&*view, accessibilityPerformEscape] }
}

fn dismiss(completion: RcBlock<dyn Fn()>) {
    let Some(top) = top_controller() else {
        completion.call(());
        return;
    };
    let presenting: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*top, presentingViewController] };
    if presenting.is_some() {
        let _: () = unsafe {
            msg_send![&*top, dismissViewControllerAnimated: true, completion: &*completion]
        };
        return;
    }
    let view: Retained<AnyObject> = unsafe { msg_send![&*top, view] };
    let home: Option<Retained<AnyObject>> = unsafe { msg_send![&*view, window] };
    let in_phoenix = match (home, phoenix_window()) {
        (Some(home), Some(phoenix)) => core::ptr::eq(&*home, &*phoenix),
        (None, None) => true,
        _ => false,
    };
    if !in_phoenix && escape_overlay(&top) {
        let later = DispatchTime::try_from(OVERLAY_ESCAPE).unwrap_or(DispatchTime::NOW);
        let pending = Sendable(completion);
        let _ = DispatchQueue::main().after(later, move || pending.into_inner().call(()));
        return;
    }
    completion.call(());
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralDismissMessageMenu(completion: &DynBlock<dyn Fn()>) {
    let pending = Sendable(completion.copy());
    DispatchQueue::main().exec_async(move || dismiss(pending.into_inner()));
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallMessageMenu() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let window = class!(UIWindow);
        let hit_test_selector = sel!(hitTest:withEvent:);
        let method = unsafe { class_getInstanceMethod(window, hit_test_selector) };
        if let Some(original) = unsafe { method_getImplementation(method) } {
            let _ =
                ORIGINAL_HIT_TEST.set(unsafe { core::mem::transmute::<Imp, HitTest>(original) });
            let replacement: HitTest = hit_test;
            unsafe {
                class_replaceMethod(
                    core::ptr::from_ref(window).cast_mut(),
                    hit_test_selector,
                    core::mem::transmute::<HitTest, Imp>(replacement),
                    method_getTypeEncoding(method),
                )
            };
        }
        let send = unsafe { class_getInstanceMethod(window, sel!(sendEvent:)) };
        let replacement: SendEvent = send_event;
        if let Some(original) = unsafe {
            method_setImplementation(
                send.cast_mut(),
                core::mem::transmute::<SendEvent, Imp>(replacement),
            )
        } {
            let _ = ORIGINAL_SEND_EVENT
                .set(unsafe { core::mem::transmute::<Imp, SendEvent>(original) });
        }
    });
}
