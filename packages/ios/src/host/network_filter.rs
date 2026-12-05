use core::ffi::c_void;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, Once, OnceLock};

use astral_core::app::{self, exchange, network};
use astral_core::network::gateway_zstd::GatewayTranscoder;
use block2::{DynBlock, RcBlock};
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{AnyThread, ClassType, Message, class, define_class, msg_send, sel};
use objc2_foundation::{NSData, NSNumber, NSRange, NSString, NSURL, NSURLProtocol};
use serde_json::{Map, Value, json};

use crate::runtime::bridging::json_value;
use crate::runtime::shared::{Sendable, Shared};
use crate::runtime::swizzle;

const HANDLED_KEY: &str = "app.astral.network-filter";
const MAX_MESSAGE_BODY: usize = 1 << 20;
const STREAM_CHUNK: usize = 16_384;
const NO_CONTENT: i64 = 204;
const OK: i64 = 200;
const PARTIAL_CONTENT: i64 = 206;
const API_PREFIX: &str = "/api/v";
const DISCORD_HOST: &str = "discord.com";
const GATEWAY_HOST: &str = "gateway";
const COMPRESS_QUERY: &str = "compress";
const DROPPED_TEMPLATE_HEADERS: [&str; 9] = [
    "content-length",
    "content-type",
    "content-encoding",
    "x-context-properties",
    "x-audit-log-reason",
    "if-none-match",
    "if-modified-since",
    "range",
    "idempotency-key",
];
const INVALID_SESSION: &str = "{\"op\":9,\"d\":false}";
const NEW_SESSION_LOG: &str = "network filter: asked Discord for a new gateway session";
const DATA_MESSAGE: isize = 0;
const STRING_MESSAGE: isize = 1;
const ZSTD_STREAM_QUERY: &str = "compress=zstd-stream";
const GOING_AWAY: isize = 1001;
const CACHE_NOT_ALLOWED: usize = 2;
const MAPPED_IF_SAFE: usize = 1;
const UNKNOWN_ERROR: isize = -1;
const FILE_DOES_NOT_EXIST: isize = -1100;
const NOT_FOUND: usize = isize::MAX as usize;
const RETAIN_NONATOMIC: usize = 1;

type SessionWithConfigurationDelegate = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut AnyObject,
    *mut AnyObject,
    *mut AnyObject,
) -> *mut AnyObject;
type SessionWithConfiguration =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;
type WebSocketWithUrl =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;
type WebSocketWithUrlProtocols = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut AnyObject,
    *mut AnyObject,
) -> *mut AnyObject;
type MessageHandler = DynBlock<dyn Fn(*mut AnyObject, *mut AnyObject)>;
type SendHandler = DynBlock<dyn Fn(*mut AnyObject)>;
type Receive = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Option<&MessageHandler>);
type Send = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Option<&SendHandler>);

unsafe extern "C" {
    static NSURLErrorDomain: &'static NSString;
    fn objc_setAssociatedObject(
        object: *mut AnyObject,
        key: *const c_void,
        value: *mut AnyObject,
        policy: usize,
    );
    fn objc_getAssociatedObject(object: *const AnyObject, key: *const c_void) -> *mut AnyObject;
}

static FORWARDED_KEY: u8 = 0;
static ORIGINAL_SESSION_WITH_CONFIGURATION_DELEGATE: OnceLock<SessionWithConfigurationDelegate> =
    OnceLock::new();
static ORIGINAL_SESSION_WITH_CONFIGURATION: OnceLock<SessionWithConfiguration> = OnceLock::new();
static ORIGINAL_WEB_SOCKET_WITH_URL: OnceLock<WebSocketWithUrl> = OnceLock::new();
static ORIGINAL_WEB_SOCKET_WITH_URL_PROTOCOLS: OnceLock<WebSocketWithUrlProtocols> =
    OnceLock::new();
static ORIGINAL_WEB_SOCKET_WITH_REQUEST: OnceLock<WebSocketWithUrl> = OnceLock::new();
static ORIGINAL_RECEIVE: OnceLock<Receive> = OnceLock::new();
static ORIGINAL_SEND: OnceLock<Send> = OnceLock::new();
static DISCORD_TEMPLATE: Mutex<Option<Shared<AnyObject>>> = Mutex::new(None);
static GATEWAY: Mutex<Gateway> = Mutex::new(Gateway {
    task: None,
    readable: false,
    transcoder: None,
    invalidate_after_hello: false,
    injected: VecDeque::new(),
});

struct Gateway {
    task: Option<Weak<AnyObject>>,
    readable: bool,
    transcoder: Option<GatewayTranscoder>,
    invalidate_after_hello: bool,
    injected: VecDeque<String>,
}

unsafe impl core::marker::Send for Gateway {}

fn gateway<T>(work: impl FnOnce(&mut Gateway) -> T) -> Option<T> {
    GATEWAY.lock().ok().map(|mut gateway| work(&mut gateway))
}

fn retained(pointer: *mut AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { Retained::retain(pointer) }
}

fn as_pointer(object: Option<&AnyObject>) -> *mut AnyObject {
    object.map_or(core::ptr::null_mut(), |object| {
        core::ptr::from_ref(object).cast_mut()
    })
}

fn string_of(object: &AnyObject, selector: Sel) -> Option<String> {
    let value: Option<Retained<NSString>> = unsafe { msg_send![object, performSelector: selector] };
    value.map(|value| value.to_string())
}

fn ns_string(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn url_of(object: &AnyObject) -> Option<Retained<NSURL>> {
    unsafe { msg_send![object, URL] }
}

fn host_of(url: &NSURL) -> String {
    string_of(url, sel!(host)).unwrap_or_default()
}

fn path_of(url: &NSURL) -> String {
    string_of(url, sel!(path))
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| "/".into())
}

fn absolute_string(url: Option<&NSURL>) -> String {
    url.and_then(|url| string_of(url, sel!(absoluteString)))
        .unwrap_or_default()
}

fn http_method(request: &AnyObject) -> String {
    string_of(request, sel!(HTTPMethod)).unwrap_or_else(|| "GET".into())
}

fn header(request: &AnyObject, name: &str) -> Option<String> {
    let value: Option<Retained<NSString>> =
        unsafe { msg_send![request, valueForHTTPHeaderField: &*ns_string(name)] };
    value.map(|value| value.to_string())
}

fn header_fields(object: &AnyObject, selector: Sel) -> Map<String, Value> {
    let fields: Option<Retained<AnyObject>> =
        unsafe { msg_send![object, performSelector: selector] };
    match fields.map(|fields| json_value(&fields)) {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}

fn body_of_request(request: &AnyObject) -> Option<Retained<NSData>> {
    unsafe { msg_send![request, HTTPBody] }
}

fn body_stream(request: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![request, HTTPBodyStream] }
}

fn is_json_body(request: &AnyObject) -> bool {
    let body = body_of_request(request);
    if body.is_none() && body_stream(request).is_none() {
        return false;
    }
    if body.is_some_and(|body| body.length() > MAX_MESSAGE_BODY) {
        return false;
    }
    header(request, "Content-Type")
        .is_some_and(|kind| kind.to_lowercase().contains("application/json"))
}

fn plan(request: &AnyObject, note: bool) -> network::Plan {
    let url = url_of(request);
    let method = http_method(request);
    let absolute = absolute_string(url.as_deref());
    let host = url.as_deref().map(host_of).unwrap_or_default();
    let path = url.as_deref().map_or_else(|| "/".into(), path_of);
    let headers = Value::Object(header_fields(request, sel!(allHTTPHeaderFields))).to_string();
    let probe = network::Probe {
        method: &method,
        url: &absolute,
        host: &host,
        path: &path,
        headers: &headers,
        json_body: is_json_body(request),
    };
    if note {
        network::note(&probe);
    }
    network::plan(&probe)
}

fn streamed_body(stream: &AnyObject) -> Retained<NSData> {
    let mut body = Vec::new();
    let mut buffer = [0u8; STREAM_CHUNK];
    let _: () = unsafe { msg_send![stream, open] };
    while body.len() <= MAX_MESSAGE_BODY {
        let read: isize =
            unsafe { msg_send![stream, read: buffer.as_mut_ptr(), maxLength: STREAM_CHUNK] };
        let Ok(read) = usize::try_from(read) else {
            break;
        };
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    let _: () = unsafe { msg_send![stream, close] };
    NSData::with_bytes(&body)
}

fn materialize_body(request: &AnyObject) {
    if body_of_request(request).is_some() {
        return;
    }
    let Some(stream) = body_stream(request) else {
        return;
    };
    let body = streamed_body(&stream);
    let _: () = unsafe { msg_send![request, setHTTPBody: &*body] };
}

fn header_pairs(fields: &Map<String, Value>) -> Value {
    fields
        .iter()
        .map(|(name, value)| {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            json!([name.to_lowercase(), value])
        })
        .collect()
}

fn base64(data: Option<&NSData>) -> String {
    data.and_then(|data| {
        string_of_with(data, |data| unsafe {
            msg_send![data, base64EncodedStringWithOptions: 0usize]
        })
    })
    .unwrap_or_default()
}

fn string_of_with(
    object: &NSData,
    read: impl FnOnce(&NSData) -> Option<Retained<NSString>>,
) -> Option<String> {
    read(object).map(|value| value.to_string())
}

fn plain_request(request: &AnyObject) -> Value {
    let url = url_of(request);
    json!({
        "method": http_method(request),
        "url": absolute_string(url.as_deref()),
        "path": url.as_deref().map_or_else(|| "/".into(), path_of),
        "headers": header_pairs(&header_fields(request, sel!(allHTTPHeaderFields))),
        "body_base64": base64(body_of_request(request).as_deref()),
    })
}

fn body_of(plain: &Value) -> Retained<NSData> {
    let encoded = ns_string(plain["body_base64"].as_str().unwrap_or_default());
    let decoded: Option<Retained<NSData>> = unsafe {
        msg_send![NSData::alloc(), initWithBase64EncodedString: &*encoded, options: 0usize]
    };
    decoded.unwrap_or_default()
}

fn headers_of(plain: &Value) -> HashMap<String, String> {
    plain["headers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| match pair.as_array().map(Vec::as_slice) {
            Some([Value::String(name), Value::String(value)]) => {
                Some((name.clone(), value.clone()))
            }
            _ => None,
        })
        .collect()
}

fn dictionary(headers: &HashMap<String, String>) -> Retained<AnyObject> {
    let dictionary: Retained<AnyObject> =
        unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    for (name, value) in headers {
        let _: () = unsafe {
            msg_send![&*dictionary, setObject: &*ns_string(value), forKey: &*ns_string(name)]
        };
    }
    dictionary
}

fn apply_plain_request(request: &AnyObject, plain: &Value) {
    if let Some(url) = plain["url"]
        .as_str()
        .and_then(|url| NSURL::URLWithString(&ns_string(url)))
    {
        let _: () = unsafe { msg_send![request, setURL: &*url] };
    }
    if let Some(method) = plain["method"].as_str() {
        let _: () = unsafe { msg_send![request, setHTTPMethod: &*ns_string(method)] };
    }
    let mut headers = headers_of(plain);
    headers.remove("content-length");
    let nothing: *mut AnyObject = core::ptr::null_mut();
    unsafe {
        let _: () = msg_send![request, setAllHTTPHeaderFields: &*dictionary(&headers)];
        let _: () = msg_send![request, setHTTPBodyStream: nothing];
        let _: () = msg_send![request, setHTTPBody: &*body_of(plain)];
    }
}

fn http_response(
    url: Option<&NSURL>,
    status: i64,
    headers: &HashMap<String, String>,
) -> Retained<AnyObject> {
    let version = ns_string("HTTP/1.1");
    let status = isize::try_from(status).unwrap_or(0);
    let url = as_pointer(url.map(AsRef::<AnyObject>::as_ref));
    unsafe {
        msg_send![
            msg_send![class!(NSHTTPURLResponse), alloc],
            initWithURL: url,
            statusCode: status,
            HTTPVersion: &*version,
            headerFields: &*dictionary(headers)
        ]
    }
}

fn response_of(url: Option<&NSURL>, plain: &Value, length: usize) -> Retained<AnyObject> {
    let mut headers = headers_of(plain);
    headers.remove("content-encoding");
    headers.insert("Content-Length".into(), length.to_string());
    http_response(url, plain["status"].as_i64().unwrap_or(OK), &headers)
}

fn is_http_response(response: &AnyObject) -> bool {
    let kind: Bool = unsafe { msg_send![response, isKindOfClass: class!(NSHTTPURLResponse)] };
    kind.as_bool()
}

fn status_code(response: &AnyObject) -> i64 {
    let status: isize = unsafe { msg_send![response, statusCode] };
    i64::try_from(status).unwrap_or(0)
}

fn plain_response(response: &AnyObject, body: &NSData) -> Value {
    json!({
        "status": status_code(response),
        "headers": header_pairs(&header_fields(response, sel!(allHeaderFields))),
        "body_base64": base64(Some(body)),
    })
}

fn api_base(url: &NSURL) -> Option<String> {
    let host = host_of(url);
    let path = string_of(url, sel!(path)).unwrap_or_default();
    if host.to_lowercase() != DISCORD_HOST || !path.starts_with(API_PREFIX) {
        return None;
    }
    let prefix = path[API_PREFIX.len()..]
        .find('/')
        .map_or(path.as_str(), |slash| &path[..API_PREFIX.len() + slash]);
    Some(format!("https://{host}{prefix}"))
}

fn remember_discord_template(request: &AnyObject) {
    let is_api = url_of(request).is_some_and(|url| api_base(&url).is_some());
    if !is_api || header(request, "Authorization").is_none_or(|token| token.is_empty()) {
        return;
    }
    let copy: Retained<AnyObject> = unsafe { msg_send![request, copy] };
    if let Ok(mut template) = DISCORD_TEMPLATE.lock() {
        *template = Some(Shared(copy));
    }
}

fn discord_template() -> Option<Retained<AnyObject>> {
    DISCORD_TEMPLATE
        .lock()
        .ok()?
        .as_ref()
        .map(|template| template.get().retain())
}

fn complete_discord_request(identifier: u64, result: &Value) {
    app::complete_network_request(identifier, &result.to_string());
}

fn discord_result(data: Option<&NSData>, response: Option<&AnyObject>, failed: bool) -> Value {
    let http = response.filter(|response| is_http_response(response));
    let status = http.map_or(0, status_code);
    let headers: Map<String, Value> = http
        .map(|http| header_fields(http, sel!(allHeaderFields)))
        .unwrap_or_default();
    let body = data
        .map(|data| String::from_utf8_lossy(&data.to_vec()).into_owned())
        .unwrap_or_default();
    let mut result = json!({
        "status": status,
        "ok": !failed && (200..300).contains(&status),
        "url": absolute_string(http.and_then(url_of).as_deref()),
        "headers": headers,
        "body": body,
    });
    if failed {
        result["error"] = json!("request failed");
    }
    result
}

fn global(quality: DispatchQoS, work: impl FnOnce() + core::marker::Send + 'static) {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(quality)).exec_async(work);
}

fn forwarding_session() -> &'static AnyObject {
    static SESSION: OnceLock<Shared<AnyObject>> = OnceLock::new();
    SESSION
        .get_or_init(|| {
            let configuration: Retained<AnyObject> = unsafe {
                msg_send![
                    class!(NSURLSessionConfiguration),
                    defaultSessionConfiguration
                ]
            };
            let empty: Retained<AnyObject> = unsafe { msg_send![class!(NSArray), array] };
            let _: () = unsafe { msg_send![&*configuration, setProtocolClasses: &*empty] };
            Shared(unsafe {
                msg_send![class!(NSURLSession), sessionWithConfiguration: &*configuration]
            })
        })
        .get()
}

type TaskCompletion = RcBlock<dyn Fn(*mut NSData, *mut AnyObject, *mut AnyObject)>;

fn start_task(request: &AnyObject, completion: &TaskCompletion) -> Retained<AnyObject> {
    let task: Retained<AnyObject> = unsafe {
        msg_send![forwarding_session(), dataTaskWithRequest: request, completionHandler: &**completion]
    };
    let _: () = unsafe { msg_send![&*task, resume] };
    task
}

fn send_discord_request(identifier: u64, method: &str, path: &str, body: &str) {
    let template = discord_template();
    let url = template
        .as_deref()
        .and_then(url_of)
        .and_then(|url| api_base(&url))
        .and_then(|base| NSURL::URLWithString(&ns_string(&format!("{base}{path}"))));
    let (Some(template), Some(url)) = (template, url) else {
        global(DispatchQoS::Default, move || {
            complete_discord_request(
                identifier,
                &json!({ "status": 0, "ok": false, "body": "", "error": "Discord has not called its API yet" }),
            );
        });
        return;
    };
    let cache_policy: usize = unsafe { msg_send![&*template, cachePolicy] };
    let timeout: f64 = unsafe { msg_send![&*template, timeoutInterval] };
    let request: Retained<AnyObject> = unsafe {
        msg_send![class!(NSMutableURLRequest), requestWithURL: &*url, cachePolicy: cache_policy, timeoutInterval: timeout]
    };
    for (name, value) in header_fields(&template, sel!(allHTTPHeaderFields)) {
        let Some(value) = value
            .as_str()
            .filter(|_| !DROPPED_TEMPLATE_HEADERS.contains(&name.to_lowercase().as_str()))
        else {
            continue;
        };
        let _: () = unsafe {
            msg_send![&*request, setValue: &*ns_string(value), forHTTPHeaderField: &*ns_string(&name)]
        };
    }
    let _: () = unsafe { msg_send![&*request, setHTTPMethod: &*ns_string(method)] };
    if !body.is_empty() {
        let data = NSData::with_bytes(body.as_bytes());
        let _: () = unsafe { msg_send![&*request, setHTTPBody: &*data] };
        let _: () = unsafe {
            msg_send![&*request, setValue: &*ns_string("application/json"), forHTTPHeaderField: &*ns_string("Content-Type")]
        };
    }
    let completion: TaskCompletion = RcBlock::new(
        move |data: *mut NSData, response: *mut AnyObject, error: *mut AnyObject| {
            let data = unsafe { Retained::retain(data) };
            let response = retained(response);
            complete_discord_request(
                identifier,
                &discord_result(data.as_deref(), response.as_deref(), !error.is_null()),
            );
        },
    );
    start_task(&request, &completion);
}

fn is_picked_video(url: Option<&NSURL>) -> bool {
    crate::interface::picked_media::AstralIsPickedVideoURL(url).as_bool()
}

fn url_error(code: isize) -> Retained<AnyObject> {
    let nothing: *mut AnyObject = core::ptr::null_mut();
    unsafe {
        msg_send![class!(NSError), errorWithDomain: NSURLErrorDomain, code: code, userInfo: nothing]
    }
}

fn forwarded_key() -> *const c_void {
    core::ptr::from_ref(&FORWARDED_KEY).cast()
}

define_class!(
    #[unsafe(super(NSURLProtocol))]
    #[name = "AstralNetworkFilter"]
    struct NetworkFilter;

    impl NetworkFilter {
        #[unsafe(method(canInitWithRequest:))]
        fn can_init_with_request(request: &AnyObject) -> Bool {
            Bool::new(can_handle(request))
        }

        #[unsafe(method(canInitWithTask:))]
        fn can_init_with_task(task: &AnyObject) -> Bool {
            let web_socket = AnyClass::get(c"NSURLSessionWebSocketTask").is_some_and(|class| {
                let kind: Bool = unsafe { msg_send![task, isKindOfClass: class] };
                kind.as_bool()
            });
            if web_socket {
                return Bool::NO;
            }
            let request: Option<Retained<AnyObject>> = unsafe { msg_send![task, currentRequest] };
            Bool::new(request.is_some_and(|request| can_handle(&request)))
        }

        #[unsafe(method_id(canonicalRequestForRequest:))]
        fn canonical_request(request: &AnyObject) -> Retained<AnyObject> {
            request.retain()
        }

        #[unsafe(method(startLoading))]
        fn start_loading(&self) {
            self.start();
        }

        #[unsafe(method(stopLoading))]
        fn stop_loading(&self) {
            if let Some(task) = self.forwarded() {
                let _: () = unsafe { msg_send![&*task, cancel] };
            }
            self.set_forwarded(None);
        }

        #[unsafe(method(deliverPickedFile:))]
        fn deliver_picked_file(&self, file: Option<&NSURL>) {
            self.deliver_file(file);
        }
    }
);

fn can_handle(request: &AnyObject) -> bool {
    let handled: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSURLProtocol), propertyForKey: &*ns_string(HANDLED_KEY), inRequest: request]
    };
    if handled.is_some() {
        return false;
    }
    remember_discord_template(request);
    let Some(url) = url_of(request) else {
        return false;
    };
    is_picked_video(Some(&url)) || plan(request, true).handles()
}

impl NetworkFilter {
    fn request(&self) -> Retained<AnyObject> {
        unsafe { msg_send![self, request] }
    }

    fn client(&self) -> Option<Retained<AnyObject>> {
        unsafe { msg_send![self, client] }
    }

    fn forwarded(&self) -> Option<Retained<AnyObject>> {
        retained(unsafe {
            objc_getAssociatedObject(core::ptr::from_ref(self).cast(), forwarded_key())
        })
    }

    fn set_forwarded(&self, task: Option<&AnyObject>) {
        unsafe {
            objc_setAssociatedObject(
                core::ptr::from_ref(self).cast_mut().cast(),
                forwarded_key(),
                as_pointer(task),
                RETAIN_NONATOMIC,
            );
        };
    }

    fn deliver(&self, response: &AnyObject, body: &NSData) {
        let Some(client) = self.client() else {
            return;
        };
        unsafe {
            let _: () = msg_send![&*client, URLProtocol: self, didReceiveResponse: response, cacheStoragePolicy: CACHE_NOT_ALLOWED];
            let _: () = msg_send![&*client, URLProtocol: self, didLoadData: body];
            let _: () = msg_send![&*client, URLProtocolDidFinishLoading: self];
        }
    }

    fn fail(&self, error: &AnyObject) {
        if let Some(client) = self.client() {
            let _: () = unsafe { msg_send![&*client, URLProtocol: self, didFailWithError: error] };
        }
    }

    fn finish_empty(&self) {
        let url = url_of(&self.request());
        let headers = HashMap::from([("Content-Length".to_owned(), "0".to_owned())]);
        self.deliver(
            &http_response(url.as_deref(), NO_CONTENT, &headers),
            &NSData::new(),
        );
    }

    fn deliver_local_response(&self, plain: &Value) {
        let body = body_of(plain);
        let url = url_of(&self.request());
        self.deliver(&response_of(url.as_deref(), plain, body.length()), &body);
    }

    fn start(&self) {
        let request = self.request();
        let url = url_of(&request);
        if is_picked_video(url.as_deref()) {
            let thread: Retained<AnyObject> = unsafe { msg_send![class!(NSThread), currentThread] };
            let job = Sendable((self.retain(), thread, url));
            global(DispatchQoS::UserInitiated, move || {
                let (this, thread, url) = job.into_inner();
                let file = url.and_then(|url| unsafe {
                    Retained::retain_autoreleased(
                        crate::interface::picked_media::AstralPickedVideoFile(&url),
                    )
                });
                let file = as_pointer(file.as_deref().map(AsRef::<AnyObject>::as_ref));
                let _: () = unsafe {
                    msg_send![&*this, performSelector: sel!(deliverPickedFile:), onThread: &*thread, withObject: file, waitUntilDone: false]
                };
            });
            return;
        }
        if plan(&request, false).block {
            app::note_blocked_request();
            self.finish_empty();
            return;
        }
        let job = Sendable(self.retain());
        global(DispatchQoS::UserInitiated, move || {
            job.into_inner().forward()
        });
    }

    fn forward(&self) {
        let request: Retained<AnyObject> = unsafe { msg_send![&*self.request(), mutableCopy] };
        materialize_body(&request);
        let decision = exchange::begin(&plain_request(&request).to_string(), exchange::EVERY_STAGE);
        if decision["block"].as_bool().unwrap_or(false) {
            self.finish_empty();
            return;
        }
        if decision["respond"].is_object() {
            self.deliver_local_response(&decision["respond"]);
            return;
        }
        if decision["request"].is_object() {
            apply_plain_request(&request, &decision["request"]);
        }
        let exchange_id = decision["exchange"].as_u64().unwrap_or(0);
        let handled = NSNumber::new_bool(true);
        let _: () = unsafe {
            msg_send![class!(NSURLProtocol), setProperty: &*handled, forKey: &*ns_string(HANDLED_KEY), inRequest: &*request]
        };
        let weak = Weak::from_retained(&self.retain());
        let completion: TaskCompletion = RcBlock::new(
            move |data: *mut NSData, response: *mut AnyObject, error: *mut AnyObject| {
                let this = weak.load();
                let response = retained(response);
                let error = retained(error);
                let (Some(this), Some(response), None) =
                    (this.as_deref(), response.as_deref(), error.as_deref())
                else {
                    if exchange_id != 0 {
                        exchange::abandon(exchange_id);
                    }
                    if let Some(this) = this.as_deref() {
                        this.fail(&error.unwrap_or_else(|| url_error(UNKNOWN_ERROR)));
                    }
                    return;
                };
                let data = unsafe { Retained::retain(data) };
                let body = data.unwrap_or_else(NSData::new);
                let http = is_http_response(response);
                if exchange_id != 0 && http {
                    let changed =
                        exchange::finish(exchange_id, &plain_response(response, &body).to_string());
                    if let Some(changed) = changed.filter(Value::is_object) {
                        let body = body_of(&changed);
                        let url = url_of(response);
                        this.deliver(&response_of(url.as_deref(), &changed, body.length()), &body);
                        return;
                    }
                } else if exchange_id != 0 {
                    exchange::abandon(exchange_id);
                }
                this.deliver(response, &body);
            },
        );
        let task = start_task(&request, &completion);
        self.set_forwarded(Some(&task));
    }

    fn deliver_file(&self, file: Option<&NSURL>) {
        let nothing: *mut AnyObject = core::ptr::null_mut();
        let data: Option<Retained<NSData>> = file.and_then(|file| unsafe {
            msg_send![class!(NSData), dataWithContentsOfURL: file, options: MAPPED_IF_SAFE, error: nothing]
        });
        let Some(data) = data else {
            self.fail(&url_error(FILE_DOES_NOT_EXIST));
            return;
        };
        let length = data.length();
        let range_header = header(&self.request(), "Range").map(|range| ns_string(&range));
        let mut range =
            crate::interface::picked_media::AstralByteRange(range_header.as_deref(), length);
        let partial = range.location != NOT_FOUND;
        if !partial {
            range = NSRange::new(0, length);
        }
        let mut headers = HashMap::from([
            ("Content-Type".to_owned(), "video/mp4".to_owned()),
            ("Accept-Ranges".to_owned(), "bytes".to_owned()),
            ("Content-Length".to_owned(), range.length.to_string()),
        ]);
        if partial {
            headers.insert(
                "Content-Range".into(),
                format!(
                    "bytes {}-{}/{length}",
                    range.location,
                    range.location + range.length - 1
                ),
            );
        }
        let url = url_of(&self.request());
        let status = if partial { PARTIAL_CONTENT } else { OK };
        let slice: Retained<NSData> = unsafe { msg_send![&*data, subdataWithRange: range] };
        self.deliver(&http_response(url.as_deref(), status, &headers), &slice);
    }
}

fn filter_class() -> *mut AnyObject {
    core::ptr::from_ref(NetworkFilter::class())
        .cast_mut()
        .cast()
}

fn filtered(configuration: *mut AnyObject) -> Option<Retained<AnyObject>> {
    let configuration = retained(configuration)?;
    let classes: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*configuration, protocolClasses] };
    let classes = classes.unwrap_or_else(|| unsafe { msg_send![class!(NSArray), array] });
    let contains: Bool = unsafe { msg_send![&*classes, containsObject: filter_class()] };
    if contains.as_bool() {
        return Some(configuration);
    }
    let copy: Retained<AnyObject> = unsafe { msg_send![&*configuration, copy] };
    let first: Retained<AnyObject> =
        unsafe { msg_send![class!(NSArray), arrayWithObject: filter_class()] };
    let joined: Retained<AnyObject> =
        unsafe { msg_send![&*first, arrayByAddingObjectsFromArray: &*classes] };
    let _: () = unsafe { msg_send![&*copy, setProtocolClasses: &*joined] };
    Some(copy)
}

fn pointer_of(object: Option<&Retained<AnyObject>>) -> *mut AnyObject {
    as_pointer(object.map(|object| &**object))
}

unsafe extern "C-unwind" fn session_with_configuration_delegate(
    this: *mut AnyObject,
    selector: Sel,
    configuration: *mut AnyObject,
    delegate: *mut AnyObject,
    queue: *mut AnyObject,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL_SESSION_WITH_CONFIGURATION_DELEGATE.get() else {
        return core::ptr::null_mut();
    };
    let configuration = filtered(configuration);
    unsafe {
        original(
            this,
            selector,
            pointer_of(configuration.as_ref()),
            delegate,
            queue,
        )
    }
}

unsafe extern "C-unwind" fn session_with_configuration(
    this: *mut AnyObject,
    selector: Sel,
    configuration: *mut AnyObject,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL_SESSION_WITH_CONFIGURATION.get() else {
        return core::ptr::null_mut();
    };
    let configuration = filtered(configuration);
    unsafe { original(this, selector, pointer_of(configuration.as_ref())) }
}

fn web_socket_message(text: &str) -> Retained<AnyObject> {
    unsafe {
        msg_send![msg_send![class!(NSURLSessionWebSocketMessage), alloc], initWithString: &*ns_string(text)]
    }
}

fn data_message(bytes: &[u8]) -> Retained<AnyObject> {
    let data = NSData::with_bytes(bytes);
    unsafe {
        msg_send![msg_send![class!(NSURLSessionWebSocketMessage), alloc], initWithData: &*data]
    }
}

fn binary_message(message: &AnyObject) -> Option<Vec<u8>> {
    let kind: isize = unsafe { msg_send![message, type] };
    if kind != DATA_MESSAGE {
        return None;
    }
    let data: Option<Retained<NSData>> = unsafe { msg_send![message, data] };
    data.map(|data| data.to_vec())
}

fn transcoding() -> bool {
    gateway(|gateway| gateway.transcoder.is_some()).unwrap_or(false)
}

fn with_transcoder<T>(
    work: impl FnOnce(&mut GatewayTranscoder) -> std::io::Result<T>,
) -> Option<std::io::Result<T>> {
    gateway(|gateway| gateway.transcoder.as_mut().map(work)).flatten()
}

fn processed_gateway_text(text: String) -> String {
    let processed = app::process_gateway_message(&text).unwrap_or(text);
    if !app::staff_dev_tools_enabled() {
        return processed;
    }
    network::mark_staff_ready(&processed).unwrap_or(processed)
}

fn gateway_message(text: &str) -> Retained<AnyObject> {
    match with_transcoder(|transcoder| transcoder.encode(text.as_bytes())) {
        Some(Ok(bytes)) => data_message(&bytes),
        Some(Err(error)) => {
            app::developer_log(&format!(
                "network filter: failed to encode a gateway frame: {error}"
            ));
            web_socket_message(text)
        }
        None => web_socket_message(text),
    }
}

fn drop_gateway_stream(task: Option<&AnyObject>, error: &std::io::Error) {
    app::developer_log(&format!(
        "network filter: failed to decode a gateway frame, reconnecting: {error}"
    ));
    gateway(|gateway| gateway.transcoder = None);
    let nothing: *mut AnyObject = core::ptr::null_mut();
    if let Some(task) = task {
        let _: () = unsafe { msg_send![task, cancelWithCloseCode: GOING_AWAY, reason: nothing] };
    }
}

fn transcoded(task: Option<&AnyObject>, message: &AnyObject) -> Option<Retained<AnyObject>> {
    let frame = binary_message(message)?;
    let decoded = with_transcoder(|transcoder| transcoder.decode(&frame))?
        .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other));
    match decoded {
        Ok(text) => Some(gateway_message(&processed_gateway_text(text))),
        Err(error) => {
            drop_gateway_stream(task, &error);
            None
        }
    }
}

fn text_message(message: &AnyObject) -> Option<String> {
    let kind: isize = unsafe { msg_send![message, type] };
    if kind != STRING_MESSAGE {
        return None;
    }
    string_of(message, sel!(string))
}

fn with_staff_ready(message: Option<Retained<AnyObject>>) -> Option<Retained<AnyObject>> {
    let message = message?;
    if !app::staff_dev_tools_enabled() {
        return Some(message);
    }
    let Some(text) = text_message(&message) else {
        network::note_compressed_frame();
        return Some(message);
    };
    Some(network::mark_staff_ready(&text).map_or(message, |marked| web_socket_message(&marked)))
}

fn next_injected() -> Option<String> {
    gateway(|gateway| gateway.injected.pop_front()).flatten()
}

fn queue_injected(message: String) {
    gateway(|gateway| gateway.injected.push_back(message));
}

fn current_task() -> Option<Retained<AnyObject>> {
    gateway(|gateway| gateway.task.as_ref().and_then(Weak::load)).flatten()
}

fn is_gateway_task(task: *mut AnyObject) -> bool {
    !task.is_null()
        && current_task().is_some_and(|current| Retained::as_ptr(&current).cast_mut() == task)
}

fn invalidate_after_hello(task: *mut AnyObject) {
    let current = is_gateway_task(task);
    let invalidate = gateway(|gateway| {
        let due = gateway.invalidate_after_hello && current && gateway.readable;
        if due {
            gateway.invalidate_after_hello = false;
        }
        due
    });
    if invalidate == Some(true) {
        queue_injected(INVALID_SESSION.into());
        app::developer_log(NEW_SESSION_LOG);
    }
}

unsafe extern "C-unwind" fn receive(
    this: *mut AnyObject,
    selector: Sel,
    handler: Option<&MessageHandler>,
) {
    let Some(original) = ORIGINAL_RECEIVE.get().copied() else {
        return;
    };
    let Some(handler) = handler else {
        unsafe { original(this, selector, None) };
        return;
    };
    if let Some(injected) = is_gateway_task(this).then(next_injected).flatten() {
        let processed = app::process_gateway_message(&injected).unwrap_or(injected);
        let job = Sendable((handler.copy(), gateway_message(&processed)));
        global(DispatchQoS::UserInitiated, move || {
            let (handler, message) = job.into_inner();
            handler.call((Retained::as_ptr(&message).cast_mut(), core::ptr::null_mut()));
        });
        return;
    }
    let handler = handler.copy();
    let task = retained(this);
    let forward = RcBlock::new(move |message: *mut AnyObject, error: *mut AnyObject| {
        let message = retained(message);
        let forwarded = if transcoding() && is_gateway_task(pointer_of(task.as_ref())) {
            message
                .as_deref()
                .and_then(|frame| transcoded(task.as_deref(), frame))
                .or(message)
        } else {
            let rewritten = message
                .as_deref()
                .and_then(text_message)
                .and_then(|text| app::process_gateway_message(&text))
                .map(|text| web_socket_message(&text));
            with_staff_ready(rewritten.or(message))
        };
        handler.call((pointer_of(forwarded.as_ref()), error));
        if error.is_null() {
            invalidate_after_hello(pointer_of(task.as_ref()));
        }
    });
    unsafe { original(this, selector, Some(&forward)) };
}

unsafe extern "C-unwind" fn send(
    this: *mut AnyObject,
    selector: Sel,
    message: *mut AnyObject,
    handler: Option<&SendHandler>,
) {
    let Some(original) = ORIGINAL_SEND.get().copied() else {
        return;
    };
    let text = retained(message)
        .filter(|_| is_gateway_task(this))
        .and_then(|message| text_message(&message));
    let Some(text) = text else {
        unsafe { original(this, selector, message, handler) };
        return;
    };
    match app::process_outgoing_gateway(&text) {
        Some(outgoing) if outgoing.is_empty() => {
            if let Some(handler) = handler {
                handler.call((core::ptr::null_mut(),));
            }
        }
        Some(outgoing) => {
            let forwarded = web_socket_message(&outgoing);
            unsafe {
                original(
                    this,
                    selector,
                    Retained::as_ptr(&forwarded).cast_mut(),
                    handler,
                )
            };
        }
        None => unsafe { original(this, selector, message, handler) },
    }
}

fn query_of(url: &AnyObject) -> String {
    string_of(url, sel!(query)).unwrap_or_default()
}

fn without_gateway_compression(url: &NSURL) -> Option<Retained<NSURL>> {
    if !network::wants_uncompressed_gateway()
        || !host_of(url).starts_with(GATEWAY_HOST)
        || query_of(url).contains(ZSTD_STREAM_QUERY)
    {
        return None;
    }
    let components: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSURLComponents), componentsWithURL: url, resolvingAgainstBaseURL: false]
    };
    let components = components?;
    let items: Option<Retained<objc2_foundation::NSArray<AnyObject>>> =
        unsafe { msg_send![&*components, queryItems] };
    let kept: Vec<Retained<AnyObject>> = items
        .iter()
        .flat_map(|items| items.iter())
        .filter(|item| string_of(item, sel!(name)).is_none_or(|name| name != COMPRESS_QUERY))
        .collect();
    let kept = objc2_foundation::NSArray::from_retained_slice(&kept);
    let _: () = unsafe { msg_send![&*components, setQueryItems: &*kept] };
    app::developer_log(&format!(
        "network filter: gateway {} -> {}",
        query_of(url),
        query_of(&components)
    ));
    let changed: Option<Retained<NSURL>> = unsafe { msg_send![&*components, URL] };
    changed
}

fn remember_gateway(task: *mut AnyObject, requested: &NSURL, opened: &NSURL) -> *mut AnyObject {
    let Some(retained_task) = retained(task) else {
        return task;
    };
    if !host_of(requested).starts_with(GATEWAY_HOST) {
        return task;
    }
    let query = query_of(opened);
    let transcoder = (network::wants_uncompressed_gateway() && query.contains(ZSTD_STREAM_QUERY))
        .then(GatewayTranscoder::new)
        .and_then(Result::ok);
    let readable = !query.contains("compress=") || transcoder.is_some();
    gateway(|gateway| {
        gateway.task = Some(Weak::from_retained(&retained_task));
        gateway.readable = readable;
        gateway.transcoder = transcoder;
    });
    task
}

unsafe extern "C-unwind" fn web_socket_with_url(
    this: *mut AnyObject,
    selector: Sel,
    url: *mut AnyObject,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL_WEB_SOCKET_WITH_URL.get() else {
        return core::ptr::null_mut();
    };
    let Some(requested) = (unsafe { Retained::retain(url.cast::<NSURL>()) }) else {
        return unsafe { original(this, selector, url) };
    };
    let opened = without_gateway_compression(&requested).unwrap_or_else(|| requested.clone());
    let task = unsafe { original(this, selector, Retained::as_ptr(&opened).cast_mut().cast()) };
    remember_gateway(task, &requested, &opened)
}

unsafe extern "C-unwind" fn web_socket_with_url_protocols(
    this: *mut AnyObject,
    selector: Sel,
    url: *mut AnyObject,
    protocols: *mut AnyObject,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL_WEB_SOCKET_WITH_URL_PROTOCOLS.get() else {
        return core::ptr::null_mut();
    };
    let Some(requested) = (unsafe { Retained::retain(url.cast::<NSURL>()) }) else {
        return unsafe { original(this, selector, url, protocols) };
    };
    let opened = without_gateway_compression(&requested).unwrap_or_else(|| requested.clone());
    let task = unsafe {
        original(
            this,
            selector,
            Retained::as_ptr(&opened).cast_mut().cast(),
            protocols,
        )
    };
    remember_gateway(task, &requested, &opened)
}

unsafe extern "C-unwind" fn web_socket_with_request(
    this: *mut AnyObject,
    selector: Sel,
    request: *mut AnyObject,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL_WEB_SOCKET_WITH_REQUEST.get() else {
        return core::ptr::null_mut();
    };
    let Some(requested) = retained(request).and_then(|request| url_of(&request)) else {
        return unsafe { original(this, selector, request) };
    };
    let Some(opened) = without_gateway_compression(&requested) else {
        let task = unsafe { original(this, selector, request) };
        return remember_gateway(task, &requested, &requested);
    };
    let changed: Retained<AnyObject> = unsafe { msg_send![request, mutableCopy] };
    let _: () = unsafe { msg_send![&*changed, setURL: &*opened] };
    let task = unsafe { original(this, selector, Retained::as_ptr(&changed).cast_mut()) };
    remember_gateway(task, &requested, &opened)
}

fn hook<F: Copy>(
    class: Option<&AnyClass>,
    selector: Sel,
    replacement: Imp,
    slot: &OnceLock<F>,
    cast: fn(Imp) -> F,
) {
    let Some(class) = class else {
        return;
    };
    if let Some(original) = unsafe { swizzle::install(class, selector, replacement) } {
        let _ = slot.set(cast(original));
    }
}

macro_rules! imp {
    ($function:expr, $kind:ty) => {
        unsafe { core::mem::transmute::<$kind, Imp>($function) }
    };
}

macro_rules! original {
    ($kind:ty) => {
        |original: Imp| unsafe { core::mem::transmute::<Imp, $kind>(original) }
    };
}

pub fn install() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let _: Bool =
            unsafe { msg_send![class!(NSURLProtocol), registerClass: NetworkFilter::class()] };
        let session_meta = Some(class!(NSURLSession).metaclass());
        hook(
            session_meta,
            sel!(sessionWithConfiguration:delegate:delegateQueue:),
            imp!(
                session_with_configuration_delegate,
                SessionWithConfigurationDelegate
            ),
            &ORIGINAL_SESSION_WITH_CONFIGURATION_DELEGATE,
            original!(SessionWithConfigurationDelegate),
        );
        hook(
            session_meta,
            sel!(sessionWithConfiguration:),
            imp!(session_with_configuration, SessionWithConfiguration),
            &ORIGINAL_SESSION_WITH_CONFIGURATION,
            original!(SessionWithConfiguration),
        );
        let session = AnyClass::get(c"__NSURLSessionLocal").or(Some(class!(NSURLSession)));
        hook(
            session,
            sel!(webSocketTaskWithURL:),
            imp!(web_socket_with_url, WebSocketWithUrl),
            &ORIGINAL_WEB_SOCKET_WITH_URL,
            original!(WebSocketWithUrl),
        );
        hook(
            session,
            sel!(webSocketTaskWithURL:protocols:),
            imp!(web_socket_with_url_protocols, WebSocketWithUrlProtocols),
            &ORIGINAL_WEB_SOCKET_WITH_URL_PROTOCOLS,
            original!(WebSocketWithUrlProtocols),
        );
        hook(
            session,
            sel!(webSocketTaskWithRequest:),
            imp!(web_socket_with_request, WebSocketWithUrl),
            &ORIGINAL_WEB_SOCKET_WITH_REQUEST,
            original!(WebSocketWithUrl),
        );
        let web_socket = AnyClass::get(c"__NSURLSessionWebSocketTask")
            .or_else(|| AnyClass::get(c"NSURLSessionWebSocketTask"));
        hook(
            web_socket,
            sel!(receiveMessageWithCompletionHandler:),
            imp!(receive, Receive),
            &ORIGINAL_RECEIVE,
            original!(Receive),
        );
        hook(
            web_socket,
            sel!(sendMessage:completionHandler:),
            imp!(send, Send),
            &ORIGINAL_SEND,
            original!(Send),
        );
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralDispatchLocalGatewayEvent(message: &NSString) -> Bool {
    let message = message.to_string();
    let readable =
        gateway(|gateway| gateway.task.as_ref().and_then(Weak::load).is_some() && gateway.readable);
    if readable != Some(true) || message.is_empty() {
        return Bool::NO;
    }
    queue_injected(message);
    Bool::YES
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSendGatewayFrame(message: &NSString) -> Bool {
    let Some(task) = current_task().filter(|_| message.length() > 0) else {
        return Bool::NO;
    };
    let job = Sendable((task, web_socket_message(&message.to_string())));
    global(DispatchQoS::Utility, move || {
        let (task, frame) = job.into_inner();
        let completion = RcBlock::new(|error: *mut AnyObject| {
            if let Some(error) = retained(error) {
                let description = string_of(&error, sel!(description)).unwrap_or_default();
                app::developer_log(&format!(
                    "network filter: failed to send a gateway frame: {description}"
                ));
            }
        });
        let _: () =
            unsafe { msg_send![&*task, sendMessage: &*frame, completionHandler: &*completion] };
    });
    Bool::YES
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInjectGatewayMessage(message: &NSString) -> Bool {
    if !app::staff_dev_tools_enabled() || message.length() == 0 {
        return Bool::NO;
    }
    queue_injected(message.to_string());
    Bool::YES
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRestartGatewaySession() {
    let Some(task) = current_task() else {
        return;
    };
    let readable = gateway(|gateway| gateway.readable).unwrap_or(false);
    if readable && !app::staff_dev_tools_enabled() {
        queue_injected(INVALID_SESSION.into());
        app::developer_log(NEW_SESSION_LOG);
        return;
    }
    gateway(|gateway| gateway.invalidate_after_hello = true);
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let _: () = unsafe { msg_send![&*task, cancelWithCloseCode: GOING_AWAY, reason: nothing] };
    app::developer_log("network filter: closed the gateway so it reconnects with the new settings");
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSendDiscordRequest(
    identifier: u64,
    method: &NSString,
    path: &NSString,
    body: &NSString,
) {
    send_discord_request(
        identifier,
        &method.to_string(),
        &path.to_string(),
        &body.to_string(),
    );
}
