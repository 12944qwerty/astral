use std::hash::{DefaultHasher, Hash, Hasher};
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::ffi::{class_addMethod, class_getInstanceMethod, method_setImplementation};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};

const LINK_KEY: &str = "astral_link";
const REPLY_KEY: &str = "astral_reply";
const REPLY_ACTION: &str = "astral.reply";
const NO_OPTIONS: usize = 0;

type ResponseHandler = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut AnyObject,
    *mut AnyObject,
    *mut DynBlock<dyn Fn()>,
);

static ORIGINAL: OnceLock<ResponseHandler> = OnceLock::new();
static ROUTED: Mutex<Option<usize>> = Mutex::new(None);

fn user_info(response: &AnyObject) -> Option<Retained<NSDictionary<NSString, AnyObject>>> {
    let notification: Retained<AnyObject> = unsafe { msg_send![response, notification] };
    let request: Retained<AnyObject> = unsafe { msg_send![&*notification, request] };
    let content: Retained<AnyObject> = unsafe { msg_send![&*request, content] };
    unsafe { msg_send![&*content, userInfo] }
}

fn string_of(value: &AnyObject) -> Option<String> {
    value.downcast_ref::<NSString>().map(ToString::to_string)
}

fn field(reply: &NSDictionary<NSString, AnyObject>, key: &str) -> String {
    reply
        .objectForKey(&NSString::from_str(key))
        .and_then(|value| string_of(&value))
        .unwrap_or_default()
}

fn open_astral_link(response: &AnyObject) -> bool {
    let Some(link) = user_info(response)
        .and_then(|info| info.objectForKey(&NSString::from_str(LINK_KEY)))
        .and_then(|value| string_of(&value))
    else {
        return false;
    };
    let Some(url) = NSURL::URLWithString(&NSString::from_str(&link)) else {
        return false;
    };
    if astral_core::app::links::open(
        &url.absoluteString()
            .map(|text| text.to_string())
            .unwrap_or(link),
    ) {
        return true;
    }
    let url = crate::runtime::shared::Shared(url);
    DispatchQueue::main().exec_async(move || {
        let application: Retained<AnyObject> = unsafe { msg_send![class!(UIApplication), sharedApplication] };
        let options = NSDictionary::<NSString, AnyObject>::new();
        let nothing: *mut AnyObject = core::ptr::null_mut();
        let _: () = unsafe { msg_send![&*application, openURL: url.get(), options: &*options, completionHandler: nothing] };
    });
    true
}

fn is_reply(response: &AnyObject) -> bool {
    let action: Retained<NSString> = unsafe { msg_send![response, actionIdentifier] };
    action.to_string() == REPLY_ACTION
        && AnyClass::get(c"UNTextInputNotificationResponse").is_some_and(|text_input| {
            let matches: bool = unsafe { msg_send![response, isKindOfClass: text_input] };
            matches
        })
}

fn send_reply(response: &AnyObject) -> bool {
    if !is_reply(response) {
        return false;
    }
    let Some(reply) = user_info(response)
        .and_then(|info| info.objectForKey(&NSString::from_str(REPLY_KEY)))
        .and_then(|value| value.downcast::<NSDictionary>().ok())
    else {
        return false;
    };
    let reply: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { Retained::cast_unchecked(reply) };
    let text: Option<Retained<NSString>> = unsafe { msg_send![response, userText] };
    astral_core::app::notification_reply(
        field(&reply, "plugin"),
        field(&reply, "channel_id"),
        field(&reply, "message_id"),
        text.map(|text| text.to_string()).unwrap_or_default(),
    );
    true
}

unsafe extern "C-unwind" fn did_receive_response(
    this: *mut AnyObject,
    selector: Sel,
    center: *mut AnyObject,
    response: *mut AnyObject,
    completion: *mut DynBlock<dyn Fn()>,
) {
    let handled = unsafe { response.as_ref() }
        .is_some_and(|response| send_reply(response) || open_astral_link(response));
    if !handled && let Some(original) = ORIGINAL.get() {
        unsafe { original(this, selector, center, response, completion) };
        return;
    }
    if let Some(completion) = unsafe { completion.as_ref() } {
        completion.call(());
    }
}

fn route(delegate: &AnyObject) {
    let class = delegate.class();
    let Ok(mut routed) = ROUTED.lock() else {
        return;
    };
    let identity = core::ptr::from_ref(class) as usize;
    if *routed == Some(identity) {
        return;
    }
    *routed = Some(identity);
    let selector =
        sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:);
    let replacement: ResponseHandler = did_receive_response;
    let replacement: Imp = unsafe { core::mem::transmute::<ResponseHandler, Imp>(replacement) };
    let method = unsafe { class_getInstanceMethod(class, selector) };
    if method.is_null() {
        unsafe {
            class_addMethod(
                core::ptr::from_ref(class).cast_mut(),
                selector,
                replacement,
                c"v@:@@@?".as_ptr(),
            )
        };
        return;
    }
    if let Some(original) = unsafe { method_setImplementation(method.cast_mut(), replacement) } {
        let _ = ORIGINAL.set(unsafe { core::mem::transmute::<Imp, ResponseHandler>(original) });
    }
}

fn notification_center() -> Retained<AnyObject> {
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRouteNotificationTaps() {
    DispatchQueue::main().exec_async(|| {
        let delegate: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*notification_center(), delegate] };
        if let Some(delegate) = delegate {
            route(&delegate);
        }
    });
}

fn category_name(title: &str, send: &str, placeholder: &str) -> String {
    let mut hasher = DefaultHasher::new();
    (title, send, placeholder).hash(&mut hasher);
    format!("astral.reply.{}", hasher.finish())
}

fn reply_category(
    category: &NSString,
    title: &str,
    send: &str,
    placeholder: &str,
) -> Retained<AnyObject> {
    let button = if send.is_empty() { title } else { send };
    let action: Retained<AnyObject> = unsafe {
        msg_send![class!(UNTextInputNotificationAction),
            actionWithIdentifier: &*NSString::from_str(REPLY_ACTION),
            title: &*NSString::from_str(title),
            options: NO_OPTIONS,
            textInputButtonTitle: &*NSString::from_str(button),
            textInputPlaceholder: &*NSString::from_str(placeholder)]
    };
    let actions = NSArray::from_retained_slice(&[action]);
    let intents = NSArray::<NSString>::new();
    unsafe {
        msg_send![class!(UNNotificationCategory),
            categoryWithIdentifier: category,
            actions: &*actions,
            intentIdentifiers: &*intents,
            options: NO_OPTIONS]
    }
}

fn knows(existing: &AnyObject, category: &NSString) -> bool {
    let known: Retained<NSArray<AnyObject>> = unsafe { msg_send![existing, allObjects] };
    known.iter().any(|entry| {
        let identifier: Retained<NSString> = unsafe { msg_send![&*entry, identifier] };
        identifier.isEqualToString(category)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralWithReplyCategory(
    reply: &NSDictionary<NSString, AnyObject>,
    ready: &DynBlock<dyn Fn(NonNull<NSString>)>,
) {
    let title = field(reply, "title");
    let send = field(reply, "send");
    let placeholder = field(reply, "placeholder");
    let category = NSString::from_str(&category_name(&title, &send, &placeholder));
    let ready = ready.copy();
    let center = notification_center();
    let registrar = center.clone();
    let handler = RcBlock::new(move |existing: NonNull<AnyObject>| {
        let existing = unsafe { existing.as_ref() };
        if !knows(existing, &category) {
            let added = reply_category(&category, &title, &send, &placeholder);
            let categories: Retained<AnyObject> =
                unsafe { msg_send![existing, setByAddingObject: &*added] };
            let _: () = unsafe { msg_send![&*registrar, setNotificationCategories: &*categories] };
        }
        ready.call((NonNull::from(&*category),));
    });
    let _: () =
        unsafe { msg_send![&*center, getNotificationCategoriesWithCompletionHandler: &*handler] };
}
