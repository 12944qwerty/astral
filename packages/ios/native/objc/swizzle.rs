use objc2::ffi::{class_getClassMethod, class_getInstanceMethod, method_setImplementation};
use objc2::runtime::{AnyClass, Imp, Sel};

pub enum Kind {
    Instance,
    Class,
}

pub fn class(name: &core::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

pub unsafe fn replace(
    class: &AnyClass,
    kind: &Kind,
    selector: Sel,
    replacement: Imp,
) -> Option<Imp> {
    let method = match kind {
        Kind::Instance => unsafe { class_getInstanceMethod(class, selector) },
        Kind::Class => unsafe { class_getClassMethod(class, selector) },
    };
    if method.is_null() {
        return None;
    }
    unsafe { method_setImplementation(method.cast_mut(), replacement) }
}
