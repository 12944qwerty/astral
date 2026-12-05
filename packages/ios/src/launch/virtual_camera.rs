use core::ffi::{CStr, c_int};

use block2::RcBlock;
use objc2::ffi::{
    class_addMethod, class_getInstanceMethod, imp_implementationWithBlock,
    method_getImplementation, method_getTypeEncoding, method_setImplementation,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2_foundation::NSString;

const CAMERA_STRINGS: [&CStr; 4] = [c"localizedName", c"uniqueID", c"modelID", c"manufacturer"];
const SYSTEM_STRING_LENGTH: usize = 64;

type StringGetter = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> *mut NSString;

fn system_string(name: &CStr) -> String {
    let mut value = [0u8; SYSTEM_STRING_LENGTH];
    let mut size = value.len() - 1;
    let read = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            &mut size,
            core::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return String::new();
    }
    CStr::from_bytes_until_nul(&value)
        .map(|text| text.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn is_virtual_device() -> bool {
    let mut present: c_int = 0;
    let mut size = core::mem::size_of::<c_int>();
    let read = unsafe {
        libc::sysctlbyname(
            c"kern.hv_vmm_present".as_ptr(),
            (&raw mut present).cast(),
            &mut size,
            core::ptr::null_mut(),
            0,
        )
    };
    read == 0 && present == 1
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralDeviceModel() -> *mut NSString {
    let suffix = if is_virtual_device() { " virtual" } else { "" };
    let model = format!(
        "{} {}{suffix}",
        system_string(c"hw.machine"),
        system_string(c"hw.model")
    );
    Retained::autorelease_return(NSString::from_str(&model))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralIsVirtualDevice() -> bool {
    is_virtual_device()
}

fn never_nil(class: &AnyClass, selector: Sel) {
    let method = unsafe { class_getInstanceMethod(class, selector) };
    if method.is_null() {
        return;
    }
    let Some(original) = (unsafe { method_getImplementation(method) }) else {
        return;
    };
    let original: StringGetter = unsafe { core::mem::transmute::<Imp, StringGetter>(original) };
    let guarded = RcBlock::new(move |device: *mut AnyObject| -> *mut NSString {
        let value = unsafe { original(device, selector) };
        if value.is_null() {
            Retained::autorelease_return(NSString::new())
        } else {
            value
        }
    });
    let guarded = unsafe { imp_implementationWithBlock(RcBlock::as_ptr(&guarded).cast()) };
    let types = unsafe { method_getTypeEncoding(method) };
    let added = unsafe {
        class_addMethod(
            core::ptr::from_ref(class).cast_mut(),
            selector,
            guarded,
            types,
        )
    };
    if !added.as_bool() {
        unsafe { method_setImplementation(method.cast_mut(), guarded) };
    }
}

fn inherits_from(class: &AnyClass, ancestor: &AnyClass) -> bool {
    let mut current = Some(class);
    while let Some(candidate) = current {
        if core::ptr::eq(candidate, ancestor) {
            return true;
        }
        current = candidate.superclass();
    }
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralFixVirtualCamera() {
    if !is_virtual_device() {
        return;
    }
    let Some(device) = AnyClass::get(c"AVCaptureDevice") else {
        return;
    };
    for class in AnyClass::classes()
        .iter()
        .filter(|class| inherits_from(class, device))
    {
        for name in CAMERA_STRINGS {
            never_nil(class, Sel::register(name));
        }
    }
}
