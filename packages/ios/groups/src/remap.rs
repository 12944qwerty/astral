use core::ffi::{CStr, c_void};
use std::sync::OnceLock;

use objc2::ffi::{class_getInstanceMethod, method_setImplementation};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;

const DISCORD_APP_GROUP: &str = "group.com.hammerandchisel.discord";
const APPLICATION_GROUPS: &str = "com.apple.security.application-groups";

type CreateFromSelf = unsafe extern "C" fn(*const c_void) -> *mut c_void;
type CopyEntitlement =
    unsafe extern "C" fn(*mut c_void, *const NSString, *mut *mut c_void) -> *mut AnyObject;
type GroupMethod =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSString) -> *mut AnyObject;

unsafe extern "C" {
    fn CFRelease(object: *mut c_void);
}

static SIGNED_GROUP: OnceLock<usize> = OnceLock::new();
static ORIGINAL_SUITE: OnceLock<GroupMethod> = OnceLock::new();
static ORIGINAL_CONTAINER: OnceLock<GroupMethod> = OnceLock::new();

#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static INSTALL: extern "C" fn() = install;

fn symbol<T>(name: &CStr) -> Option<T> {
    let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!address.is_null()).then(|| unsafe { core::mem::transmute_copy::<*mut c_void, T>(&address) })
}

fn first_group(groups: &AnyObject) -> Option<String> {
    let is_array: bool = unsafe { msg_send![groups, isKindOfClass: class!(NSArray)] };
    if !is_array {
        return None;
    }
    let count: usize = unsafe { msg_send![groups, count] };
    (0..count).find_map(|index| {
        let group: Retained<AnyObject> = unsafe { msg_send![groups, objectAtIndex: index] };
        let is_string: bool = unsafe { msg_send![&*group, isKindOfClass: class!(NSString)] };
        is_string.then(|| unsafe { Retained::cast_unchecked::<NSString>(group) }.to_string())
    })
}

fn signed_app_group() -> Option<String> {
    let create = symbol::<CreateFromSelf>(c"SecTaskCreateFromSelf")?;
    let copy = symbol::<CopyEntitlement>(c"SecTaskCopyValueForEntitlement")?;
    let task = unsafe { create(core::ptr::null()) };
    if task.is_null() {
        return None;
    }
    let key = NSString::from_str(APPLICATION_GROUPS);
    let value = unsafe { copy(task, &*key, core::ptr::null_mut()) };
    unsafe { CFRelease(task) };
    let groups = unsafe { Retained::from_raw(value) }?;
    first_group(&groups)
}

fn remapped(identifier: *mut NSString) -> *mut NSString {
    let Some(signed) = SIGNED_GROUP.get() else {
        return identifier;
    };
    let is_discord = unsafe { identifier.as_ref() }
        .is_some_and(|identifier| identifier.to_string() == DISCORD_APP_GROUP);
    if is_discord {
        *signed as *mut NSString
    } else {
        identifier
    }
}

unsafe extern "C-unwind" fn remapped_suite(
    this: *mut AnyObject,
    selector: Sel,
    suite: *mut NSString,
) -> *mut AnyObject {
    let original = ORIGINAL_SUITE
        .get()
        .expect("initWithSuiteName: was swizzled");
    unsafe { original(this, selector, remapped(suite)) }
}

unsafe extern "C-unwind" fn remapped_container(
    this: *mut AnyObject,
    selector: Sel,
    group: *mut NSString,
) -> *mut AnyObject {
    let original = ORIGINAL_CONTAINER
        .get()
        .expect("containerURLForSecurityApplicationGroupIdentifier: was swizzled");
    unsafe { original(this, selector, remapped(group)) }
}

fn swizzle(
    class: &AnyClass,
    selector: Sel,
    replacement: GroupMethod,
    original: &OnceLock<GroupMethod>,
) {
    let method = unsafe { class_getInstanceMethod(class, selector) };
    if method.is_null() {
        return;
    }
    let replacement = unsafe { core::mem::transmute::<GroupMethod, Imp>(replacement) };
    if let Some(previous) = unsafe { method_setImplementation(method.cast_mut(), replacement) } {
        let _ = original.set(unsafe { core::mem::transmute::<Imp, GroupMethod>(previous) });
    }
}

extern "C" fn install() {
    let Some(signed) = signed_app_group().filter(|group| group != DISCORD_APP_GROUP) else {
        return;
    };
    let _ = SIGNED_GROUP.set(Retained::into_raw(NSString::from_str(&signed)) as usize);
    swizzle(
        class!(NSUserDefaults),
        sel!(initWithSuiteName:),
        remapped_suite,
        &ORIGINAL_SUITE,
    );
    swizzle(
        class!(NSFileManager),
        sel!(containerURLForSecurityApplicationGroupIdentifier:),
        remapped_container,
        &ORIGINAL_CONTAINER,
    );
}
