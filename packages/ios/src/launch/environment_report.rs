use core::ffi::{CStr, c_void};
use core::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use core::time::Duration;
use std::ffi::CString;
use std::sync::OnceLock;

use block2::{DynBlock, RcBlock};
use dispatch2::{DispatchQoS, DispatchQueue, DispatchTime, GlobalQueueIdentifier};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSData, NSString, NSURL};
use serde_json::{Map, Value, json};

const HTTPS_PROBE: &str = "https://discord.com/api/v9/gateway";
const HTTPS_CHECK_DELAY: Duration = Duration::from_secs(20);
const HTTPS_TIMEOUT: f64 = 15.0;
const OWNER_VARIABLE: &CStr = c"ASTRAL_IMAGE";
const DUPLICATE_VARIABLE: &CStr = c"ASTRAL_DUPLICATE_IMAGE";
const IPAD_FAMILY: i64 = 2;
const PAD_IDIOM: isize = 1;
const RIGHT_TO_LEFT: isize = 2;
const DECIMAL_STYLE: usize = 1;
const DEFAULT_HANDLING: isize = 1;
const MUTABLE_CONTAINERS: usize = 1;
const DOCUMENT_DIRECTORY: usize = 9;
const USER_DOMAIN: usize = 1;

unsafe extern "C" {
    fn SecTrustCopyCertificateChain(trust: *const c_void) -> *mut NSArray<AnyObject>;
    fn SecCertificateCopySubjectSummary(certificate: *const AnyObject) -> *mut NSString;
    fn UIAccessibilityIsBoldTextEnabled() -> bool;
    fn NSSearchPathForDirectoriesInDomains(
        directory: usize,
        domains: usize,
        expand: bool,
    ) -> *mut NSArray<NSString>;
}

extern "C" fn claim_process() {
    let image = crate::launch::facts::image_path();
    let Some(image) = CString::new(image).ok().filter(|image| !image.is_empty()) else {
        return;
    };
    let owner = unsafe { libc::getenv(OWNER_VARIABLE.as_ptr()) };
    if owner.is_null() {
        unsafe { libc::setenv(OWNER_VARIABLE.as_ptr(), image.as_ptr(), 1) };
        return;
    }
    if unsafe { CStr::from_ptr(owner) } != image.as_c_str() {
        unsafe { libc::setenv(DUPLICATE_VARIABLE.as_ptr(), image.as_ptr(), 1) };
    }
}

#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static CLAIM_PROCESS: extern "C" fn() = claim_process;

fn record_https_check(check: &Value) {
    astral_core::app::record_https_check(&check.to_string());
}

#[derive(Default)]
struct Recording {
    completed: AtomicBool,
}

fn issuers(trust: *const c_void) -> Vec<String> {
    let Some(chain) = (unsafe { Retained::from_raw(SecTrustCopyCertificateChain(trust)) }) else {
        return Vec::new();
    };
    chain
        .iter()
        .skip(1)
        .filter_map(|certificate| unsafe {
            Retained::from_raw(SecCertificateCopySubjectSummary(Retained::as_ptr(
                &certificate,
            )))
        })
        .map(|summary| summary.to_string())
        .collect()
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralHttpsChainRecorder"]
    #[ivars = Recording]
    struct HttpsChainRecorder;

    impl HttpsChainRecorder {
        #[unsafe(method(URLSession:didReceiveChallenge:completionHandler:))]
        fn did_receive_challenge(&self, _session: &AnyObject, challenge: &AnyObject, completion: &DynBlock<dyn Fn(isize, *mut AnyObject)>) {
            let space: Retained<AnyObject> = unsafe { msg_send![challenge, protectionSpace] };
            let trust: *const c_void = unsafe { msg_send![&*space, serverTrust] };
            if !trust.is_null() {
                self.ivars().completed.store(true, Ordering::Release);
                record_https_check(&json!({ "completed": true, "issuers": issuers(trust) }));
            }
            completion.call((DEFAULT_HANDLING, core::ptr::null_mut()));
        }
    }
);

fn mobile_gestalt(key: &str) -> Option<Retained<AnyObject>> {
    type CopyAnswer = unsafe extern "C" fn(*const NSString) -> *mut AnyObject;
    static COPY_ANSWER: OnceLock<Option<CopyAnswer>> = OnceLock::new();
    let copy = COPY_ANSWER.get_or_init(|| {
        let library =
            unsafe { libc::dlopen(c"/usr/lib/libMobileGestalt.dylib".as_ptr(), libc::RTLD_LAZY) };
        let symbol = if library.is_null() {
            core::ptr::null_mut()
        } else {
            unsafe { libc::dlsym(library, c"MGCopyAnswer".as_ptr()) }
        };
        (!symbol.is_null())
            .then(|| unsafe { core::mem::transmute::<*mut c_void, CopyAnswer>(symbol) })
    });
    let key = NSString::from_str(key);
    copy.and_then(|copy| unsafe { Retained::from_raw(copy(Retained::as_ptr(&key))) })
}

fn is_kind(object: &AnyObject, class: &AnyClass) -> bool {
    unsafe { msg_send![object, isKindOfClass: class] }
}

fn device_name() -> String {
    mobile_gestalt("PhysicalHardwareNameString")
        .filter(|answer| is_kind(answer, class!(NSString)))
        .map(|answer| unsafe { Retained::cast_unchecked::<NSString>(answer) }.to_string())
        .unwrap_or_default()
}

fn artwork_subtype() -> i64 {
    mobile_gestalt("ArtworkDeviceSubType")
        .filter(|answer| is_kind(answer, class!(NSNumber)))
        .map_or(0, |answer| unsafe { msg_send![&*answer, longValue] })
}

fn main_screen_rate() -> isize {
    let screen: Retained<AnyObject> = unsafe { msg_send![class!(UIScreen), mainScreen] };
    unsafe { msg_send![&*screen, maximumFramesPerSecond] }
}

fn refresh_rate() -> isize {
    static CACHED: AtomicIsize = AtomicIsize::new(0);
    if MainThreadMarker::new().is_some() {
        CACHED.store(main_screen_rate(), Ordering::Relaxed);
    } else if CACHED.load(Ordering::Relaxed) == 0 {
        DispatchQueue::main().exec_async(|| CACHED.store(main_screen_rate(), Ordering::Relaxed));
    }
    CACHED.load(Ordering::Relaxed)
}

fn process_flag(name: &CStr) -> bool {
    let process: Retained<AnyObject> = unsafe { msg_send![class!(NSProcessInfo), processInfo] };
    let selector = objc2::runtime::Sel::register(name);
    let responds: bool = unsafe { msg_send![&*process, respondsToSelector: selector] };
    responds
        && unsafe {
            objc2::runtime::MessageReceiver::send_message::<(), objc2::runtime::Bool>(
                &*process,
                selector,
                (),
            )
        }
        .as_bool()
}

fn info(bundle: &NSBundle, key: &str) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![bundle, objectForInfoDictionaryKey: &*NSString::from_str(key)] }
}

fn to_json(object: &AnyObject) -> Value {
    let valid: bool = unsafe { msg_send![class!(NSJSONSerialization), isValidJSONObject: object] };
    if !valid {
        return Value::Null;
    }
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let data: Option<Retained<NSData>> = unsafe {
        msg_send![class!(NSJSONSerialization), dataWithJSONObject: object, options: 0usize, error: failure]
    };
    data.and_then(|data| serde_json::from_slice(&data.to_vec()).ok())
        .unwrap_or(Value::Null)
}

fn strings_at(entries: Option<Retained<AnyObject>>, key: &str) -> Vec<String> {
    let Some(Value::Array(entries)) = entries.map(|entries| to_json(&entries)) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| entry.get(key))
        .flat_map(|value| match value {
            Value::Array(items) => items.clone(),
            other => vec![other.clone()],
        })
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn supports_ipad(bundle: &NSBundle) -> bool {
    info(bundle, "UIDeviceFamily")
        .map(|families| to_json(&families))
        .and_then(|families| families.as_array().cloned())
        .is_some_and(|families| {
            families
                .iter()
                .any(|family| family.as_i64() == Some(IPAD_FAMILY))
        })
}

fn defaults() -> Retained<AnyObject> {
    unsafe { msg_send![class!(NSUserDefaults), standardUserDefaults] }
}

fn is_managed_app() -> bool {
    let configuration: Option<Retained<AnyObject>> = unsafe {
        msg_send![&*defaults(), objectForKey: &*NSString::from_str("com.apple.configuration.managed")]
    };
    configuration.is_some_and(|configuration| {
        let count: usize = if is_kind(&configuration, class!(NSDictionary)) {
            unsafe { msg_send![&*configuration, count] }
        } else {
            0
        };
        count > 0
    })
}

fn locale_facts() -> Value {
    let zero: Retained<AnyObject> = unsafe { msg_send![class!(NSNumber), numberWithInt: 0i32] };
    let formatted: Retained<NSString> = unsafe {
        msg_send![class!(NSNumberFormatter), localizedStringFromNumber: &*zero, numberStyle: DECIMAL_STYLE]
    };
    let formatted = formatted.to_string();
    let languages: Retained<NSArray<NSString>> =
        unsafe { msg_send![class!(NSLocale), preferredLanguages] };
    let right_to_left = languages.firstObject().is_some_and(|language| {
        let direction: isize =
            unsafe { msg_send![class!(NSLocale), characterDirectionForLanguage: &*language] };
        direction == RIGHT_TO_LEFT
    });
    let locale: Retained<AnyObject> = unsafe { msg_send![class!(NSLocale), currentLocale] };
    let calendar: Option<Retained<NSString>> = unsafe { msg_send![&*locale, calendarIdentifier] };
    json!({
        "calendar": calendar.map(|calendar| calendar.to_string()).unwrap_or_default(),
        "nonLatinDigits": !formatted.is_empty() && formatted != "0",
        "rightToLeft": right_to_left,
    })
}

fn documents_path() -> String {
    let paths = unsafe {
        Retained::retain_autoreleased(NSSearchPathForDirectoriesInDomains(
            DOCUMENT_DIRECTORY,
            USER_DOMAIN,
            true,
        ))
    };
    paths
        .and_then(|paths| paths.firstObject())
        .map(|path| path.to_string())
        .unwrap_or_default()
}

fn text(value: Option<Retained<NSString>>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

pub fn environment_facts() -> Map<String, Value> {
    let bundle = NSBundle::mainBundle();
    let receipt: Option<Retained<NSURL>> = unsafe { msg_send![&*bundle, appStoreReceiptURL] };
    let device: Retained<AnyObject> = unsafe { msg_send![class!(UIDevice), currentDevice] };
    let idiom: isize = unsafe { msg_send![&*device, userInterfaceIdiom] };
    let channel = info(&bundle, "RELEASE_CHANNEL")
        .filter(|channel| is_kind(channel, class!(NSString)))
        .map_or(Value::Null, |channel| {
            Value::String(unsafe { Retained::cast_unchecked::<NSString>(channel) }.to_string())
        });
    let lockdown: bool =
        unsafe { msg_send![&*defaults(), boolForKey: &*NSString::from_str("LDMGlobalEnabled")] };
    let live_container =
        AnyClass::get(c"LCSharedUtils").is_some() || AnyClass::get(c"LCAppInfo").is_some();
    let facts = json!({
        "bundlePath": bundle.bundlePath().to_string(),
        "executablePath": text(bundle.executablePath()),
        "documentsPath": documents_path(),
        "deviceName": device_name(),
        "artworkSubtype": artwork_subtype(),
        "receiptName": receipt.as_ref().and_then(|receipt| receipt.lastPathComponent()).map_or(Value::Null, |name| Value::String(name.to_string())),
        "receiptPath": text(receipt.as_ref().and_then(|receipt| receipt.path())),
        "liveContainerClasses": live_container,
        "urlSchemes": strings_at(info(&bundle, "CFBundleURLTypes"), "CFBundleURLSchemes"),
        "exportedTypes": strings_at(info(&bundle, "UTExportedTypeDeclarations"), "UTTypeIdentifier"),
        "altBundleIdentifier": info(&bundle, "ALTBundleIdentifier").is_some(),
        "altDeviceIdentifier": info(&bundle, "ALTDeviceID").is_some(),
        "releaseChannel": channel,
        "lockdownMode": lockdown,
        "iPhoneAppOnIPad": idiom == PAD_IDIOM && !supports_ipad(&bundle),
        "iOSAppOnMac": process_flag(c"isiOSAppOnMac"),
        "iOSAppOnVision": process_flag(c"isiOSAppOnVision"),
        "managedApp": is_managed_app(),
        "refreshRate": refresh_rate(),
        "boldText": unsafe { UIAccessibilityIsBoldTextEnabled() },
        "locale": locale_facts(),
    });
    facts.as_object().cloned().unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralEnvironmentFacts() -> *mut AnyObject {
    let json = Value::Object(environment_facts()).to_string();
    let data = NSData::with_bytes(json.as_bytes());
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let facts: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSJSONSerialization), JSONObjectWithData: &*data, options: MUTABLE_CONTAINERS, error: failure]
    };
    let facts =
        facts.unwrap_or_else(|| unsafe { msg_send![class!(NSMutableDictionary), dictionary] });
    Retained::autorelease_return(facts)
}

fn probe() {
    let configuration: Retained<AnyObject> = unsafe {
        msg_send![
            class!(NSURLSessionConfiguration),
            ephemeralSessionConfiguration
        ]
    };
    let _: () = unsafe { msg_send![&*configuration, setTimeoutIntervalForRequest: HTTPS_TIMEOUT] };
    let recorder: Retained<HttpsChainRecorder> = unsafe {
        msg_send![
            super(HttpsChainRecorder::alloc().set_ivars(Recording::default())),
            init
        ]
    };
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let session: Retained<AnyObject> = unsafe {
        msg_send![class!(NSURLSession), sessionWithConfiguration: &*configuration, delegate: &*recorder, delegateQueue: nothing]
    };
    let Some(url) = NSURL::URLWithString(&NSString::from_str(HTTPS_PROBE)) else {
        return;
    };
    let request: Retained<AnyObject> =
        unsafe { msg_send![class!(NSMutableURLRequest), requestWithURL: &*url] };
    let _: () = unsafe { msg_send![&*request, setHTTPMethod: &*NSString::from_str("HEAD")] };
    let finishing = session.clone();
    let handler = RcBlock::new(
        move |_: *mut AnyObject, _: *mut AnyObject, error: *mut AnyObject| {
            if let Some(error) = unsafe { error.as_ref() }
                && !recorder.ivars().completed.load(Ordering::Acquire)
            {
                let domain: Retained<NSString> = unsafe { msg_send![error, domain] };
                let code: isize = unsafe { msg_send![error, code] };
                record_https_check(&json!({ "failure": format!("{domain} {code}") }));
            }
            let _: () = unsafe { msg_send![&*finishing, finishTasksAndInvalidate] };
        },
    );
    let task: Retained<AnyObject> = unsafe {
        msg_send![&*session, dataTaskWithRequest: &*request, completionHandler: &*handler]
    };
    let _: () = unsafe { msg_send![&*task, resume] };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralStartHttpsCheck() {
    let later = DispatchTime::try_from(HTTPS_CHECK_DELAY).unwrap_or(DispatchTime::NOW);
    let utility = DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::Utility,
    ));
    let _ = utility.after(later, probe);
}
