use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{msg_send, sel};
use serde_json::{Value, json};

const HINGE_CLOSED: isize = 1;
const HINGE_PARTIALLY_OPEN: isize = 2;
const HINGE_FULLY_OPEN: isize = 3;

static WATCHING: AtomicBool = AtomicBool::new(false);
static HINGE: Mutex<Option<(isize, f64)>> = Mutex::new(None);

fn responds(object: &AnyObject, selector: Sel) -> bool {
    let answer: Bool = unsafe { msg_send![object, respondsToSelector: selector] };
    answer.as_bool()
}

fn remember_hinge(update: *mut AnyObject) {
    let hinge: Option<Retained<AnyObject>> =
        unsafe { update.as_ref() }.and_then(|update| unsafe { msg_send![update, hinge] });
    let reading = hinge.map(|hinge| {
        let status: isize = unsafe { msg_send![&*hinge, status] };
        let angle: f64 = unsafe { msg_send![&*hinge, angle] };
        (status, angle)
    });
    *HINGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = reading;
}

pub fn watch_hinge(window: &AnyObject) {
    let Some(class) = AnyClass::get(c"UIHingeInteraction") else {
        return;
    };
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let handler = RcBlock::new(|_: *mut AnyObject, update: *mut AnyObject| remember_hinge(update));
    let allocated: Allocated<AnyObject> = unsafe { msg_send![class, alloc] };
    let interaction: Retained<AnyObject> =
        unsafe { msg_send![allocated, initWithUpdateHandler: &*handler] };
    let _: () = unsafe { msg_send![window, addInteraction: &*interaction] };
}

fn fold_state(status: isize) -> Option<&'static str> {
    match status {
        HINGE_CLOSED => Some("closed"),
        HINGE_PARTIALLY_OPEN => Some("half_opened"),
        HINGE_FULLY_OPEN => Some("flat"),
        _ => None,
    }
}

pub fn fold() -> Value {
    let reading = *HINGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reading
        .and_then(|(status, angle)| {
            fold_state(status).map(|state| json!({ "state": state, "angle": angle }))
        })
        .unwrap_or(Value::Null)
}

pub fn orientation(window: &AnyObject) -> (Value, Value) {
    let scene: Option<Retained<AnyObject>> = unsafe { msg_send![window, windowScene] };
    let Some(scene) = scene.filter(|scene| responds(scene, sel!(effectiveGeometry))) else {
        return (Value::Null, Value::Null);
    };
    let geometry: Retained<AnyObject> = unsafe { msg_send![&*scene, effectiveGeometry] };
    let interface: isize = unsafe { msg_send![&*geometry, interfaceOrientation] };
    let named = match interface {
        1 | 2 => json!("portrait"),
        3 | 4 => json!("landscape"),
        _ => Value::Null,
    };
    let locked = if responds(&geometry, sel!(isInterfaceOrientationLocked)) {
        let locked: Bool = unsafe { msg_send![&*geometry, isInterfaceOrientationLocked] };
        json!(locked.as_bool())
    } else {
        Value::Null
    };
    (named, locked)
}
