use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSData, NSString};

use crate::launch::virtual_camera::is_virtual_device;

const SESSION_FILE: &str = "session.plist";
const IMPORT_FILE: &str = "session-import.plist";
const SUCCESS: i32 = 0;
const BINARY_PLIST: usize = 200;
const ATOMIC_UNTIL_FIRST_UNLOCK: usize = 1 | 0x3000_0000;
const OWNER_ONLY: u32 = 0o600;

unsafe extern "C" {
    static kSecClass: &'static NSString;
    static kSecClassGenericPassword: &'static NSString;
    static kSecClassInternetPassword: &'static NSString;
    static kSecMatchLimit: &'static NSString;
    static kSecMatchLimitAll: &'static NSString;
    static kSecReturnAttributes: &'static NSString;
    static kSecReturnData: &'static NSString;
    static kSecValueData: &'static NSString;
    static kSecAttrService: &'static NSString;
    static kSecAttrAccount: &'static NSString;
    static kSecAttrServer: &'static NSString;
    static kSecAttrLabel: &'static NSString;
    static kSecAttrAccessible: &'static NSString;
    static kSecAttrAccessibleAfterFirstUnlock: &'static NSString;
    static UIApplicationDidEnterBackgroundNotification: &'static NSString;
    fn SecItemCopyMatching(query: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemAdd(attributes: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemDelete(query: *const AnyObject) -> i32;
}

fn mutable_dictionary() -> Retained<AnyObject> {
    unsafe { msg_send![class!(NSMutableDictionary), dictionary] }
}

fn set(dictionary: &AnyObject, key: &NSString, value: &AnyObject) {
    let _: () = unsafe { msg_send![dictionary, setObject: value, forKey: key] };
}

fn get(dictionary: &AnyObject, key: &NSString) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![dictionary, objectForKey: key] }
}

fn yes() -> Retained<AnyObject> {
    unsafe { msg_send![class!(NSNumber), numberWithBool: true] }
}

fn identity_keys() -> [&'static NSString; 3] {
    unsafe { [kSecAttrService, kSecAttrAccount, kSecAttrServer] }
}

fn class_key() -> Retained<NSString> {
    NSString::from_str("class")
}

fn data_key() -> Retained<NSString> {
    NSString::from_str("data")
}

fn kept_item(item_class: &NSString, item: &AnyObject) -> Option<Retained<AnyObject>> {
    let data = get(item, unsafe { kSecValueData })?;
    let kept = mutable_dictionary();
    set(&kept, &class_key(), item_class);
    set(&kept, &data_key(), &data);
    for key in identity_keys()
        .into_iter()
        .chain([unsafe { kSecAttrLabel }])
    {
        if let Some(value) = get(item, key) {
            set(&kept, key, &value);
        }
    }
    Some(kept)
}

fn read_items() -> Vec<Retained<AnyObject>> {
    let mut items = Vec::new();
    for item_class in unsafe { [kSecClassGenericPassword, kSecClassInternetPassword] } {
        let query = mutable_dictionary();
        unsafe {
            set(&query, kSecClass, item_class);
            set(&query, kSecMatchLimit, kSecMatchLimitAll);
            set(&query, kSecReturnAttributes, &yes());
            set(&query, kSecReturnData, &yes());
        }
        let mut found: *mut AnyObject = core::ptr::null_mut();
        if unsafe { SecItemCopyMatching(Retained::as_ptr(&query), &mut found) } != SUCCESS {
            continue;
        }
        let Some(found) = (unsafe { Retained::<NSArray<AnyObject>>::from_raw(found.cast()) })
        else {
            continue;
        };
        items.extend(found.iter().filter_map(|item| kept_item(item_class, &item)));
    }
    items
}

fn identity_of(item: &AnyObject, item_class: &AnyObject) -> Retained<AnyObject> {
    let identity = mutable_dictionary();
    set(&identity, unsafe { kSecClass }, item_class);
    for key in identity_keys() {
        if let Some(value) = get(item, key) {
            set(&identity, key, &value);
        }
    }
    identity
}

fn is_kind(object: &AnyObject, class: &AnyClass) -> bool {
    unsafe { msg_send![object, isKindOfClass: class] }
}

fn write_item(item: &AnyObject) {
    let (Some(item_class), Some(data)) = (get(item, &class_key()), get(item, &data_key())) else {
        return;
    };
    if !is_kind(&item_class, class!(NSString)) || !is_kind(&data, class!(NSData)) {
        return;
    }
    let identity = identity_of(item, &item_class);
    unsafe { SecItemDelete(Retained::as_ptr(&identity)) };
    let added: Retained<AnyObject> = unsafe { msg_send![&*identity, mutableCopy] };
    set(&added, unsafe { kSecValueData }, &data);
    if let Some(label) = get(item, unsafe { kSecAttrLabel }) {
        set(&added, unsafe { kSecAttrLabel }, &label);
    }
    set(&added, unsafe { kSecAttrAccessible }, unsafe {
        kSecAttrAccessibleAfterFirstUnlock
    });
    let status = unsafe { SecItemAdd(Retained::as_ptr(&added), core::ptr::null_mut()) };
    if status != SUCCESS {
        let service = get(item, unsafe { kSecAttrService })
            .and_then(|service| service.downcast::<NSString>().ok())
            .map(|service| service.to_string())
            .unwrap_or_default();
        astral_core::support::log::log(
            astral_core::support::log::WARNING,
            astral_core::support::log::DEFAULT_CATEGORY,
            &format!("Failed to restore keychain item {service}: {status}"),
        );
    }
}

fn import_session(path: &Path) {
    let file = NSString::from_str(&path.to_string_lossy());
    let items: Option<Retained<NSArray<AnyObject>>> =
        unsafe { msg_send![class!(NSArray), arrayWithContentsOfFile: &*file] };
    let dictionary = class!(NSDictionary);
    for item in items.iter().flat_map(|items| items.iter()) {
        if is_kind(&item, dictionary) {
            write_item(&item);
        }
    }
    let _ = std::fs::remove_file(path);
}

fn export_session(path: &Path) {
    let items = read_items();
    if items.is_empty() {
        return;
    }
    let list = NSArray::from_retained_slice(&items);
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let data: Option<Retained<NSData>> = unsafe {
        msg_send![class!(NSPropertyListSerialization), dataWithPropertyList: &*list, format: BINARY_PLIST, options: 0usize, error: failure]
    };
    let Some(data) = data else {
        return;
    };
    let file = NSString::from_str(&path.to_string_lossy());
    let _: bool = unsafe {
        msg_send![&*data, writeToFile: &*file, options: ATOMIC_UNTIL_FIRST_UNLOCK, error: failure]
    };
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(OWNER_ONLY));
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSyncVirtualSession(state_directory: &NSString) {
    if !is_virtual_device() {
        return;
    }
    let directory = Path::new(&state_directory.to_string()).to_path_buf();
    let import = directory.join(IMPORT_FILE);
    let session = directory.join(SESSION_FILE);
    if import.exists() {
        import_session(&import);
    }
    export_session(&session);
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let handler = RcBlock::new(move |_: NonNull<AnyObject>| export_session(&session));
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let _: Option<Retained<AnyObject>> = unsafe {
        msg_send![&*center, addObserverForName: UIApplicationDidEnterBackgroundNotification, object: nothing, queue: nothing, usingBlock: &*handler]
    };
}
