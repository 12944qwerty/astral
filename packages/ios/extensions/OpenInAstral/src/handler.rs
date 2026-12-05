use core::ffi::{CStr, c_char, c_int};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{ClassType, class, define_class, msg_send};
use objc2_foundation::{
    NSArray, NSDictionary, NSExtensionContext, NSExtensionItem, NSExtensionRequestHandling,
    NSNumber, NSString, NSUUID,
};

const BROWSER_LOGIN_STAGES: [&str; 6] = [
    "handoff-captured",
    "reader-loaded",
    "reader-failed",
    "token-unavailable",
    "handoff-created",
    "handoff-failed",
];

unsafe extern "C" {
    fn NSExtensionMain(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn NSLog(format: &NSString, ...);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SafariWebExtensionHandler"]
    struct SafariWebExtensionHandler;

    unsafe impl NSObjectProtocol for SafariWebExtensionHandler {}

    unsafe impl NSExtensionRequestHandling for SafariWebExtensionHandler {
        #[unsafe(method(beginRequestWithExtensionContext:))]
        fn begin_request(&self, context: &NSExtensionContext) {
            answer(context);
        }
    }
);

fn extension_key(symbol: &CStr, fallback: &str) -> Retained<NSString> {
    let address =
        unsafe { libc::dlsym(libc::RTLD_DEFAULT, symbol.as_ptr()) }.cast::<*mut NSString>();
    let key = unsafe { address.as_ref().and_then(|key| Retained::retain(*key)) };
    key.unwrap_or_else(|| NSString::from_str(fallback))
}

fn message_key() -> Retained<NSString> {
    extension_key(c"SFExtensionMessageKey", "message")
}

fn profile_key() -> Retained<NSString> {
    extension_key(c"SFExtensionProfileKey", "profile")
}

fn value_for(dictionary: &AnyObject, key: &NSString) -> Option<Retained<AnyObject>> {
    let is_dictionary: bool = unsafe { msg_send![dictionary, isKindOfClass: class!(NSDictionary)] };
    if !is_dictionary {
        return None;
    }
    unsafe { msg_send![dictionary, objectForKey: key] }
}

fn as_string(value: &AnyObject) -> Option<String> {
    let is_string: bool = unsafe { msg_send![value, isKindOfClass: class!(NSString)] };
    is_string.then(|| unsafe { &*core::ptr::from_ref(value).cast::<NSString>() }.to_string())
}

fn browser_login_stage(user_info: &AnyObject) -> Option<String> {
    let message = value_for(user_info, &message_key())?;
    let stage = value_for(&message, &NSString::from_str("browserLoginStage"))?;
    as_string(&stage).filter(|stage| BROWSER_LOGIN_STAGES.contains(&stage.as_str()))
}

fn profile_name(user_info: &AnyObject) -> String {
    let profile = value_for(user_info, &profile_key());
    let is_uuid = profile
        .as_ref()
        .is_some_and(|profile| unsafe { msg_send![&**profile, isKindOfClass: NSUUID::class()] });
    if !is_uuid {
        return "none".to_owned();
    }
    let uuid =
        unsafe { &*Retained::as_ptr(profile.as_ref().expect("checked above")).cast::<NSUUID>() };
    uuid.UUIDString().to_string()
}

fn request_user_info(context: &NSExtensionContext) -> Option<Retained<AnyObject>> {
    let items = context.inputItems();
    let first: Option<Retained<AnyObject>> = unsafe { msg_send![&*items, firstObject] };
    let item = first?;
    unsafe { msg_send![&*item, userInfo] }
}

fn reply(accepted: bool) -> Retained<NSExtensionItem> {
    let flag: Retained<AnyObject> = NSNumber::new_bool(accepted).into();
    let body: Retained<AnyObject> =
        NSDictionary::from_retained_objects(&[&*NSString::from_str("accepted")], &[flag]).into();
    let message_key = message_key();
    let user_info = NSDictionary::from_retained_objects(&[&*message_key], &[body]);
    let item = NSExtensionItem::new();
    let _: () = unsafe { msg_send![&*item, setUserInfo: &*user_info] };
    item
}

fn answer(context: &NSExtensionContext) {
    let user_info = request_user_info(context);
    let stage = user_info.as_deref().and_then(browser_login_stage);
    if let (Some(stage), Some(user_info)) = (&stage, user_info.as_deref()) {
        let line = format!(
            "Received browser login stage {stage} (profile: {})",
            profile_name(user_info)
        );
        unsafe { NSLog(&NSString::from_str("%@"), &*NSString::from_str(&line)) };
    }
    let items = NSArray::from_retained_slice(&[reply(stage.is_some())]);
    let no_completion: *const AnyObject = core::ptr::null();
    let _: () = unsafe {
        msg_send![context, completeRequestReturningItems: &*items, completionHandler: no_completion]
    };
}

#[unsafe(no_mangle)]
extern "C" fn main(argc: c_int, argv: *mut *mut c_char) -> c_int {
    let _ = SafariWebExtensionHandler::class();
    unsafe { NSExtensionMain(argc, argv) }
}
