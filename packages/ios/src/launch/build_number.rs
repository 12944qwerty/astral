use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::{NSBundle, NSString, ns_string};

use crate::runtime::shared::Shared;
use crate::runtime::swizzle::{Kind, class, replace};

type InfoGetter = unsafe extern "C-unwind" fn(*mut NSBundle, Sel) -> *mut AnyObject;
type InfoValueGetter =
    unsafe extern "C-unwind" fn(*mut NSBundle, Sel, *mut NSString) -> *mut AnyObject;

static ORIGINAL_BUILD: OnceLock<Shared<NSString>> = OnceLock::new();
static ORIGINAL_INFO: OnceLock<InfoGetter> = OnceLock::new();
static ORIGINAL_VALUE: OnceLock<InfoValueGetter> = OnceLock::new();
static RESTORED_INFO: OnceLock<Shared<AnyObject>> = OnceLock::new();

fn is_main(bundle: *mut NSBundle) -> bool {
    core::ptr::eq(bundle, Retained::as_ptr(&NSBundle::mainBundle()))
}

fn build_key() -> &'static NSString {
    ns_string!("CFBundleVersion")
}

fn restored(info: &AnyObject, build: &NSString) -> Retained<AnyObject> {
    let mutable: Retained<AnyObject> = unsafe { msg_send![info, mutableCopy] };
    let _: () = unsafe { msg_send![&*mutable, setObject: build, forKey: build_key()] };
    unsafe { msg_send![&*mutable, copy] }
}

unsafe extern "C-unwind" fn restored_info(bundle: *mut NSBundle, selector: Sel) -> *mut AnyObject {
    let Some(original) = ORIGINAL_INFO.get() else {
        return core::ptr::null_mut();
    };
    let info = unsafe { original(bundle, selector) };
    let (Some(build), Some(current)) = (ORIGINAL_BUILD.get(), unsafe { info.as_ref() }) else {
        return info;
    };
    if !is_main(bundle) {
        return info;
    }
    Retained::as_ptr(
        &RESTORED_INFO
            .get_or_init(|| Shared(restored(current, &build.0)))
            .0,
    )
    .cast_mut()
}

unsafe extern "C-unwind" fn restored_value(
    bundle: *mut NSBundle,
    selector: Sel,
    key: *mut NSString,
) -> *mut AnyObject {
    let asks_build = unsafe { key.as_ref() }.is_some_and(|key| key.isEqualToString(build_key()));
    if let Some(build) = ORIGINAL_BUILD
        .get()
        .filter(|_| asks_build && is_main(bundle))
    {
        return Retained::as_ptr(&build.0).cast_mut().cast();
    }
    match ORIGINAL_VALUE.get() {
        Some(original) => unsafe { original(bundle, selector, key) },
        None => core::ptr::null_mut(),
    }
}

fn original_build() -> Option<Retained<NSString>> {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(ns_string!("AstralDiscordBuild"))?
        .downcast::<NSString>()
        .ok()
        .filter(|build| build.length() > 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRestoreDiscordBuild() {
    let (Some(build), Some(bundle)) = (original_build(), class(c"NSBundle")) else {
        return;
    };
    if ORIGINAL_BUILD.set(Shared(build)).is_err() {
        return;
    }
    let info = unsafe {
        replace(
            bundle,
            &Kind::Instance,
            sel!(infoDictionary),
            core::mem::transmute::<InfoGetter, Imp>(restored_info),
        )
    };
    if let Some(info) = info {
        let _ = ORIGINAL_INFO.set(unsafe { core::mem::transmute::<Imp, InfoGetter>(info) });
    }
    let value = unsafe {
        replace(
            bundle,
            &Kind::Instance,
            sel!(objectForInfoDictionaryKey:),
            core::mem::transmute::<InfoValueGetter, Imp>(restored_value),
        )
    };
    if let Some(value) = value {
        let _ = ORIGINAL_VALUE.set(unsafe { core::mem::transmute::<Imp, InfoValueGetter>(value) });
    }
}
