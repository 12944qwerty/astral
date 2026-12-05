use std::sync::{Once, OnceLock};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, Imp, Sel};
use objc2::{Message, class, msg_send, sel};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSNumber, NSString, NSURL};

use crate::runtime::shared::Sendable;
use crate::runtime::swizzle::{Kind, replace};

const DISCORD_DOMAIN: &str = "discord.com";
const SAFARI_EXTENSION: &str = "PlugIns/OpenInAstral.appex";

type Perform = unsafe extern "C-unwind" fn(*mut AnyObject, Sel);
type PerformWithOptions = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, usize);

static ORIGINAL_PERFORM: OnceLock<Perform> = OnceLock::new();
static ORIGINAL_PERFORM_WITH_OPTIONS: OnceLock<PerformWithOptions> = OnceLock::new();

struct Capabilities {
    native_module: bool,
    authorization_delegate: bool,
    failure_delegate: bool,
}

impl Capabilities {
    fn native_passkeys(&self) -> bool {
        self.authorization_delegate && self.failure_delegate
    }
}

fn inspect_phoenix_passkeys() -> Capabilities {
    let module = AnyClass::get(c"LibdiscordHost.PasskeysModule");
    let has =
        |selector: Sel| module.is_some_and(|module| module.instance_method(selector).is_some());
    Capabilities {
        native_module: module.is_some(),
        authorization_delegate: has(sel!(authorizationController:didCompleteWithAuthorization:)),
        failure_delegate: has(sel!(authorizationController:didCompleteWithError:)),
    }
}

fn is_discord_party(party: &str) -> bool {
    let party = party.to_lowercase();
    party == DISCORD_DOMAIN || party.ends_with(&format!(".{DISCORD_DOMAIN}"))
}

fn has_discord_passkey_assertion(controller: &AnyObject) -> bool {
    let Some(protocol) = AnyProtocol::get(c"ASAuthorizationPublicKeyCredentialAssertionRequest")
    else {
        return false;
    };
    let requests: Retained<NSArray<AnyObject>> =
        unsafe { msg_send![controller, authorizationRequests] };
    requests.iter().any(|request| {
        let conforms: bool = unsafe { msg_send![&*request, conformsToProtocol: protocol] };
        let party: Option<Retained<NSString>> = if conforms {
            unsafe { msg_send![&*request, relyingPartyIdentifier] }
        } else {
            None
        };
        party.is_some_and(|party| is_discord_party(&party.to_string()))
    })
}

fn safari_extension_identifier() -> Option<String> {
    let path = NSBundle::mainBundle()
        .bundlePath()
        .stringByAppendingPathComponent(&NSString::from_str(SAFARI_EXTENSION));
    let extension = NSBundle::bundleWithPath(&path)?;
    let identifier: Option<Retained<AnyObject>> = unsafe {
        msg_send![&*extension, objectForInfoDictionaryKey: &*NSString::from_str("CFBundleIdentifier")]
    };
    identifier
        .and_then(|identifier| identifier.downcast::<NSString>().ok())
        .map(|identifier| identifier.to_string())
        .filter(|identifier| !identifier.is_empty())
}

#[derive(Clone, Copy)]
enum Request {
    Plain,
    WithOptions(usize),
}

fn perform_original(controller: &AnyObject, selector: Sel, request: Request) {
    let pointer = core::ptr::from_ref(controller).cast_mut();
    match request {
        Request::Plain => {
            if let Some(original) = ORIGINAL_PERFORM.get() {
                unsafe { original(pointer, selector) };
            }
        }
        Request::WithOptions(options) => {
            if let Some(original) = ORIGINAL_PERFORM_WITH_OPTIONS.get() {
                unsafe { original(pointer, selector, options) };
            }
        }
    }
}

fn open_safari_login(controller: Retained<AnyObject>, selector: Sel, request: Request) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(
        &astral_core::app::web_auth::browser_login_url(),
    )) else {
        perform_original(&controller, selector, request);
        return;
    };
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let options = NSDictionary::<NSString, AnyObject>::new();
    let done = RcBlock::new(move |success: Bool| {
        if !success.as_bool() {
            perform_original(&controller, selector, request);
        }
    });
    let _: () = unsafe {
        msg_send![&*application, openURL: &*url, options: &*options, completionHandler: &*done]
    };
}

fn check_extension_then_open(
    manager: &AnyClass,
    identifier: &str,
    controller: Retained<AnyObject>,
    selector: Sel,
    request: Request,
) {
    let pending = Sendable(controller);
    let handler = RcBlock::new(move |state: *mut AnyObject, error: *mut AnyObject| {
        let enabled = error.is_null()
            && unsafe { state.as_ref() }
                .is_some_and(|state| unsafe { msg_send![state, isEnabled] });
        let controller = Sendable(pending.0.clone());
        DispatchQueue::main().exec_async(move || {
            let controller = controller.into_inner();
            if enabled {
                open_safari_login(controller, selector, request);
            } else {
                perform_original(&controller, selector, request);
            }
        });
    });
    let _: () = unsafe {
        msg_send![manager, getStateOfExtensionWithIdentifier: &*NSString::from_str(identifier), completionHandler: &*handler]
    };
}

fn begin_browser_login(controller: &AnyObject, selector: Sel, request: Request) {
    let identifier = safari_extension_identifier();
    let wanted =
        !inspect_phoenix_passkeys().native_passkeys() && has_discord_passkey_assertion(controller);
    let (true, Some(identifier)) = (wanted, identifier) else {
        perform_original(controller, selector, request);
        return;
    };
    let retained = controller.retain();
    let manager = AnyClass::get(c"SFSafariExtensionManager").filter(|manager| {
        let responds: bool =
            unsafe { msg_send![*manager, respondsToSelector: sel!(getStateOfExtensionWithIdentifier:completionHandler:)] };
        responds
    });
    match manager {
        Some(manager) => {
            check_extension_then_open(manager, &identifier, retained, selector, request)
        }
        None => open_safari_login(retained, selector, request),
    }
}

unsafe extern "C-unwind" fn perform_requests(controller: *mut AnyObject, selector: Sel) {
    if let Some(controller) = unsafe { controller.as_ref() } {
        begin_browser_login(controller, selector, Request::Plain);
    }
}

unsafe extern "C-unwind" fn perform_requests_with_options(
    controller: *mut AnyObject,
    selector: Sel,
    options: usize,
) {
    if let Some(controller) = unsafe { controller.as_ref() } {
        begin_browser_login(controller, selector, Request::WithOptions(options));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallBrowserLogin() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let Some(controller) = AnyClass::get(c"ASAuthorizationController") else {
            return;
        };
        let plain: Perform = perform_requests;
        if let Some(original) = unsafe {
            replace(
                controller,
                &Kind::Instance,
                sel!(performRequests),
                core::mem::transmute::<Perform, Imp>(plain),
            )
        } {
            let _ = ORIGINAL_PERFORM.set(unsafe { core::mem::transmute::<Imp, Perform>(original) });
        }
        let with_options: PerformWithOptions = perform_requests_with_options;
        let replacement = unsafe { core::mem::transmute::<PerformWithOptions, Imp>(with_options) };
        if let Some(original) = unsafe {
            replace(
                controller,
                &Kind::Instance,
                sel!(performRequestsWithOptions:),
                replacement,
            )
        } {
            let _ = ORIGINAL_PERFORM_WITH_OPTIONS
                .set(unsafe { core::mem::transmute::<Imp, PerformWithOptions>(original) });
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralBrowserLoginStatus() -> *mut NSDictionary<NSString, NSNumber> {
    let capabilities = inspect_phoenix_passkeys();
    let keys = [
        NSString::from_str("nativeModule"),
        NSString::from_str("authorizationDelegate"),
        NSString::from_str("failureDelegate"),
        NSString::from_str("nativePasskeys"),
    ];
    let values = [
        NSNumber::new_bool(capabilities.native_module),
        NSNumber::new_bool(capabilities.authorization_delegate),
        NSNumber::new_bool(capabilities.failure_delegate),
        NSNumber::new_bool(capabilities.native_passkeys()),
    ];
    let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
    Retained::autorelease_return(NSDictionary::from_retained_objects(&keys, &values))
}
