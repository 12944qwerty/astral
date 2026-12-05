use core::ffi::{CStr, c_char, c_uint, c_void};

use objc2::ffi::{
    class_copyMethodList, method_getImplementation, method_getName, method_getTypeEncoding,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Method, Sel};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSString};

const PHOENIX_IMAGE: &str = "/PhoenixFatClient.framework/PhoenixFatClient";
const MACH_HEADER_64_MAGIC: u32 = 0xFEED_FACF;
const MACH_HEADER_64_LENGTH: usize = 32;
const LOAD_COMMAND_LENGTH: usize = 8;
const UUID_COMMAND: u32 = 0x1B;
const UUID_LENGTH: usize = 16;
const FOREGROUND_ACTIVE: isize = 0;

unsafe extern "C" {
    fn class_getImageName(class: *const AnyClass) -> *const c_char;
    fn _dyld_image_count() -> u32;
    fn _dyld_get_image_name(index: u32) -> *const c_char;
    fn _dyld_get_image_header(index: u32) -> *const c_void;
    fn free(pointer: *mut c_void);
}

fn is_phoenix_path(path: *const c_char) -> bool {
    !path.is_null()
        && unsafe { CStr::from_ptr(path) }
            .to_string_lossy()
            .contains(PHOENIX_IMAGE)
}

fn is_phoenix_class(class: Option<&AnyClass>) -> bool {
    class.is_some_and(|class| is_phoenix_path(unsafe { class_getImageName(class) }))
}

fn root_controller() -> Option<&'static AnyClass> {
    AnyClass::get(c"LibdiscordHost.RootController").filter(|root| is_phoenix_class(Some(root)))
}

fn phoenix_window(root: &AnyClass) -> Option<Retained<AnyObject>> {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    let window_scene = class!(UIWindowScene);
    scenes
        .iter()
        .filter(|scene| unsafe { msg_send![&**scene, isKindOfClass: window_scene] })
        .filter(|scene| {
            let state: isize = unsafe { msg_send![&**scene, activationState] };
            state == FOREGROUND_ACTIVE
        })
        .flat_map(|scene| {
            let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
            windows.to_vec()
        })
        .find(|window| {
            let hidden: bool = unsafe { msg_send![&**window, isHidden] };
            let controller: Option<Retained<AnyObject>> =
                unsafe { msg_send![&**window, rootViewController] };
            !hidden && controller.is_some_and(|controller| core::ptr::eq(controller.class(), root))
        })
}

pub fn window() -> Option<Retained<AnyObject>> {
    phoenix_window(root_controller()?)
}

pub fn top_controller() -> Option<Retained<AnyObject>> {
    let mut top: Retained<AnyObject> = unsafe { msg_send![&*window()?, rootViewController] };
    loop {
        let presented: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*top, presentedViewController] };
        let Some(presented) = presented else {
            return Some(top);
        };
        let leaving: bool = unsafe { msg_send![&*presented, isBeingDismissed] };
        if leaving {
            return Some(top);
        }
        top = presented;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixWindow() -> *mut AnyObject {
    window().map_or(core::ptr::null_mut(), Retained::autorelease_return)
}

fn owned_by_phoenix(method: *const Method) -> bool {
    let implementation = unsafe { method_getImplementation(method) };
    let mut owner: libc::Dl_info = unsafe { core::mem::zeroed() };
    let address = implementation.map_or(core::ptr::null(), |function| function as *const c_void);
    let found = unsafe { libc::dladdr(address, &mut owner) } != 0;
    found && is_phoenix_path(owner.dli_fname)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixOwnedMethod(
    class: *const AnyClass,
    selector: Sel,
    encoding: *const c_char,
) -> *const Method {
    let Some(class) = (unsafe { class.as_ref() }).filter(|class| is_phoenix_class(Some(class)))
    else {
        return core::ptr::null();
    };
    if encoding.is_null() {
        return core::ptr::null();
    }
    let wanted = unsafe { CStr::from_ptr(encoding) };
    let mut count: c_uint = 0;
    let methods = unsafe { class_copyMethodList(class, &mut count) };
    if methods.is_null() {
        return core::ptr::null();
    }
    let list = unsafe { core::slice::from_raw_parts(methods, count as usize) };
    let matched = list
        .iter()
        .copied()
        .find(|method| {
            let name = unsafe { method_getName(*method) };
            let types = unsafe { method_getTypeEncoding(*method) };
            name == Some(selector) && !types.is_null() && unsafe { CStr::from_ptr(types) } == wanted
        })
        .filter(|method| owned_by_phoenix(*method))
        .unwrap_or(core::ptr::null());
    unsafe { free(methods.cast()) };
    matched
}

fn phoenix_header() -> *const c_void {
    (0..unsafe { _dyld_image_count() })
        .find(|index| is_phoenix_path(unsafe { _dyld_get_image_name(*index) }))
        .map_or(core::ptr::null(), |index| unsafe {
            _dyld_get_image_header(index)
        })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixImage() -> *const c_void {
    phoenix_header()
}

fn read_u32(bytes: *const u8, offset: usize) -> u32 {
    let mut value = [0u8; 4];
    unsafe { core::ptr::copy_nonoverlapping(bytes.add(offset), value.as_mut_ptr(), value.len()) };
    u32::from_le_bytes(value)
}

fn format_uuid(bytes: &[u8]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn image_uuid(header: *const c_void) -> String {
    let bytes = header.cast::<u8>();
    if bytes.is_null() || read_u32(bytes, 0) != MACH_HEADER_64_MAGIC {
        return String::new();
    }
    let commands = read_u32(bytes, 16) as usize;
    let mut remaining = read_u32(bytes, 20) as usize;
    let mut offset = MACH_HEADER_64_LENGTH;
    for _ in 0..commands {
        if remaining < LOAD_COMMAND_LENGTH {
            break;
        }
        let command = read_u32(bytes, offset);
        let size = read_u32(bytes, offset + 4) as usize;
        if size < LOAD_COMMAND_LENGTH || size > remaining {
            break;
        }
        if command == UUID_COMMAND && size >= LOAD_COMMAND_LENGTH + UUID_LENGTH {
            let uuid = unsafe {
                core::slice::from_raw_parts(bytes.add(offset + LOAD_COMMAND_LENGTH), UUID_LENGTH)
            };
            return format_uuid(uuid);
        }
        offset += size;
        remaining -= size;
    }
    String::new()
}

pub fn phoenix_uuid() -> String {
    image_uuid(phoenix_header())
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixUUID() -> *mut NSString {
    Retained::autorelease_return(NSString::from_str(&image_uuid(phoenix_header())))
}

fn is_discord_app() -> bool {
    let bundle = NSBundle::mainBundle();
    if !bundle.bundlePath().to_string().ends_with(".app") {
        return false;
    }
    bundle.privateFrameworksPath().is_some_and(|frameworks| {
        std::path::Path::new(&frameworks.to_string())
            .join("PhoenixFatClient.framework")
            .exists()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralIsDiscordApp() -> Bool {
    Bool::new(is_discord_app())
}

pub fn compatibility() -> &'static str {
    if !is_discord_app() {
        return "unsupported-build";
    }
    let Some(text) = AnyClass::get(c"LibdiscordHost.TextBox") else {
        return "phoenix-image-unavailable";
    };
    if !is_phoenix_class(Some(text)) {
        return "unsupported-image";
    }
    if window().is_none() {
        return "phoenix-root-inactive";
    }
    "ready"
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixCompatibility() -> *mut NSString {
    Retained::autorelease_return(NSString::from_str(compatibility()))
}
