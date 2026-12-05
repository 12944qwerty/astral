use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::time::Duration;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Instant;

use astral_core::app::{self, pressable::Pressable};
use astral_core::diagnostics::locate::{
    AstralImageView, astral_locate_function_referencing, astral_locate_host_call,
    astral_locate_host_vtable, astral_read_property_names,
};
use astral_core::wire::out::AstralWireBuffer;
use astral_core::wire::{
    host_calls, host_names, host_send, mentions, pages, properties, rewrite, tween,
};
use block2::RcBlock;
use dispatch2::{
    DispatchQoS, DispatchQueue, DispatchRetained, DispatchTime, GlobalQueueIdentifier,
};
use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, Sel};
use objc2::{ClassType, Message, class, define_class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint};
use objc2_foundation::NSString;
use serde_json::{Map, Value, json};

use super::shared::{Sendable, Shared};
use super::swizzle::{self, Kind};

const OPS_ARRIVED_NEEDLE: &CStr = c"ops batch dropped";
const PHOENIX_FRAMEWORK: &str = "/PhoenixFatClient.framework/PhoenixFatClient";
const EDGE_SWIPE_DISTANCE: CGFloat = 60.0;
const EDGE_SWIPE_START: CGFloat = 24.0;
const NO_ANSWER: isize = -1;
const HOST_CALL_SLOT: usize = 3;
const HOST_VTABLE_WORDS: usize = 16;
const MAX_CAPTURED: usize = 400;
const MAX_REWRITE_FAILURES: u32 = 3;
const PROPERTY_CAPACITY: usize = 2048;
const PROPERTY_STORAGE: usize = 65_536;
const VTABLE_ATTEMPTS: usize = 20;
const HOST_CALL_ATTEMPTS: usize = 550;
const FAST_ATTEMPTS: usize = 250;
const TWEEN_FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
const SOON: Duration = Duration::from_millis(100);
const LATER: Duration = Duration::from_secs(1);
const PLUGIN_WAIT: Duration = Duration::from_millis(300);
const VTABLE_RETRY: Duration = Duration::from_millis(100);
const FAST_RETRY: Duration = Duration::from_millis(2);
const SLOW_RETRY: Duration = Duration::from_millis(100);
const OVERLAY_GONE_DELAY: Duration = Duration::from_millis(500);
const GESTURE_ENDED: isize = 3;
const TOUCH_UP_INSIDE_OR_OUTSIDE: usize = (1 << 6) | (1 << 7);
const RETAIN_NONATOMIC: usize = 1;
const COPY_NONATOMIC: usize = 3;
const ROUTE_DEPTH: usize = 5;
const SHEET_INPUT_DEPTH: usize = 4;
const HIERARCHY_DEPTH: usize = 4;
const LOAD_COMMAND_SEGMENT_64: u32 = 0x19;
const MACH_HEADER_64_SIZE: usize = 32;
const TOAST_PREFIX: &str = "astral.toast.";
const OVERLAY_PREFIX: &str = "astral.overlay.";
const SHEET_INPUT_PREFIX: &str = "astral.input.";
const EXPRESSION_PREFIXES: [&str; 3] =
    ["expression.sticker:", "expression.gif:", "message.sticker:"];
const SHOULD_RECEIVE_ENCODING: &CStr = c"B32@0:8@16@24";
const COMMIT: &str = env!("ASTRAL_COMMIT");

type HostCall = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void) -> bool;
type HostVtableCall = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> HostAnswer;
type SetIdentifier = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSString);
type DidMoveToWindow = unsafe extern "C-unwind" fn(*mut AnyObject, Sel);
type ShouldReceive =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) -> Bool;
type HitTest =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, CGPoint, *mut AnyObject) -> *mut AnyObject;

#[repr(C)]
struct HostAnswer {
    capacity: isize,
    bytes: *mut u8,
    length: usize,
}

#[repr(C)]
struct HostCallImage {
    text_start: usize,
    text_end: usize,
    call: usize,
}

unsafe extern "C" {
    static UITextFieldTextDidChangeNotification: &'static NSString;
    static UITextViewTextDidChangeNotification: &'static NSString;
    fn NSLog(format: &NSString, ...);
    fn astral_host_call_last_tag() -> u32;
    fn astral_host_call_swap(
        image: *const HostCallImage,
        replacement: HostCall,
        context: *mut *mut c_void,
        full_scan: bool,
    ) -> usize;
    fn astral_host_vtable_swap(
        vtable: usize,
        replacement: *const c_void,
        callbacks: *mut *mut c_void,
        full_scan: bool,
    ) -> usize;
    fn _dyld_register_func_for_add_image(callback: extern "C" fn(*const c_void, isize));
    fn objc_setAssociatedObject(
        object: *mut AnyObject,
        key: *const c_void,
        value: *mut AnyObject,
        policy: usize,
    );
    fn objc_getAssociatedObject(object: *const AnyObject, key: *const c_void) -> *mut AnyObject;
    fn class_getMethodImplementation(class: *const AnyClass, selector: Sel) -> Option<Imp>;
    fn method_getTypeEncoding(method: *const c_void) -> *const c_char;
    fn class_getInstanceMethod(class: *const AnyClass, selector: Sel) -> *const c_void;
}

struct WireLock(UnsafeCell<libc::pthread_mutex_t>);

unsafe impl Sync for WireLock {}

impl WireLock {
    fn lock(&self) {
        unsafe { libc::pthread_mutex_lock(self.0.get()) };
    }

    fn unlock(&self) {
        unsafe { libc::pthread_mutex_unlock(self.0.get()) };
    }

    fn held<T>(&self, work: impl FnOnce() -> T) -> T {
        self.lock();
        let result = work();
        self.unlock();
        result
    }
}

static LOCK: WireLock = WireLock(UnsafeCell::new(libc::PTHREAD_MUTEX_INITIALIZER));
static HOST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static HOST_CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HOST_VTABLE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static HOST_CALLBACKS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static QUEUE: OnceLock<DispatchRetained<DispatchQueue>> = OnceLock::new();
static NAVIGATOR_QUEUE: OnceLock<DispatchRetained<DispatchQueue>> = OnceLock::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);
static GUEST_TAP: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
static TARGET: OnceLock<Shared<SettingsTarget>> = OnceLock::new();
static SLIDER_TARGET: OnceLock<Shared<SliderTarget>> = OnceLock::new();
static ORIGINAL_SET_IDENTIFIER: OnceLock<SetIdentifier> = OnceLock::new();
static ORIGINAL_SHOULD_RECEIVE: OnceLock<ShouldReceive> = OnceLock::new();
static ORIGINAL_DID_MOVE_TO_WINDOW: OnceLock<DidMoveToWindow> = OnceLock::new();
static ORIGINAL_WINDOW_HIT_TEST: OnceLock<HitTest> = OnceLock::new();
static CAPTURE: OnceLock<(String, DispatchRetained<DispatchQueue>)> = OnceLock::new();
static CAPTURED: AtomicUsize = AtomicUsize::new(0);
static ROUTE: Mutex<String> = Mutex::new(String::new());
static TIMINGS: Mutex<Option<Map<String, Value>>> = Mutex::new(None);
static ROUTE_CHANGED: OnceLock<fn()> = OnceLock::new();
static ROUTE_STARTED: OnceLock<fn()> = OnceLock::new();
static ROUTE_REFUSAL: OnceLock<Option<String>> = OnceLock::new();
static FIRST_FRAME_RECORDED: AtomicBool = AtomicBool::new(false);
static REWRITE_DISABLED: AtomicBool = AtomicBool::new(false);
static RETRY_SCHEDULED: AtomicBool = AtomicBool::new(false);
static TWEEN_SCHEDULED: AtomicBool = AtomicBool::new(false);
static PLUGIN_WAIT_OVER: AtomicBool = AtomicBool::new(false);
static PLUGINS_READY: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static ROUTED_KEY: u8 = 1;
static EXPRESSION_TAP_KEY: u8 = 2;
static FALLBACK_TAP_KEY: u8 = 3;
static SLIDER_KEY: u8 = 4;
static EDGE_SWIPE_KEY: u8 = 5;

fn key(marker: &'static u8) -> *const c_void {
    core::ptr::from_ref(marker).cast()
}

fn associated(object: &AnyObject, marker: &'static u8) -> Option<Retained<AnyObject>> {
    unsafe { Retained::retain(objc_getAssociatedObject(object, key(marker))) }
}

fn associate(object: &AnyObject, marker: &'static u8, value: &AnyObject, policy: usize) {
    unsafe {
        objc_setAssociatedObject(
            core::ptr::from_ref(object).cast_mut(),
            key(marker),
            core::ptr::from_ref(value).cast_mut(),
            policy,
        );
    };
}

fn log(line: &str) {
    unsafe { NSLog(&NSString::from_str("astral %@"), &*NSString::from_str(line)) };
    app::developer_log(line);
}

fn state_path(name: &str) -> String {
    format!("{}/{name}", super::bootstrap::state_directory())
}

fn hooks_path() -> std::path::PathBuf {
    std::path::PathBuf::from(state_path("hooks.toml"))
}

fn phoenix_uuid() -> String {
    let header = super::phoenix_image::AstralPhoenixImage();
    if header.is_null() {
        return String::new();
    }
    super::phoenix_image::image_uuid(header)
}

fn image_view(image: *const c_void) -> AstralImageView {
    AstralImageView {
        image: image.cast(),
        length: 0,
        slide: 0,
        file: 0,
    }
}

fn locate_hook_points(image: *const c_void) -> (u64, u64) {
    let uuid = phoenix_uuid();
    let path = hooks_path();
    if !uuid.is_empty()
        && let Some(points) = app::hook_cache::hook_points(&path, &uuid)
    {
        return points;
    }
    let view = image_view(image);
    let ops_arrived =
        unsafe { astral_locate_function_referencing(&view, OPS_ARRIVED_NEEDLE.as_ptr()) };
    let host_call = unsafe { astral_locate_host_call(&view, ops_arrived) };
    if ops_arrived != 0 && !uuid.is_empty() {
        app::hook_cache::remember_hook_points(&path, &uuid, ops_arrived, host_call);
    }
    (ops_arrived, host_call)
}

fn capture_named(batch: Vec<u8>, sequence: usize, suffix: &'static str) {
    let Some((directory, queue)) = CAPTURE.get() else {
        return;
    };
    let path = format!("{directory}/{sequence:04}{suffix}");
    queue.exec_async(move || {
        let _ = std::fs::write(path, batch);
    });
}

fn capture(batch: &[u8]) -> usize {
    if CAPTURE.get().is_none() || CAPTURED.load(Ordering::Relaxed) >= MAX_CAPTURED {
        return 0;
    }
    let sequence = CAPTURED.fetch_add(1, Ordering::Relaxed) + 1;
    capture_named(batch.to_vec(), sequence, ".bin");
    sequence
}

fn capture_rewrite(bytes: &[u8], sequence: usize) {
    if sequence != 0 {
        capture_named(bytes.to_vec(), sequence, ".bin.out");
    }
}

fn start_capture() {
    if !std::path::Path::new(&state_path("capture-wire")).exists() {
        return;
    }
    let directory = state_path("wire");
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::create_dir_all(&directory);
    let _ = CAPTURE.set((
        directory,
        DispatchQueue::new("app.astral.wire-capture", None),
    ));
}

fn record_timing(name: &str, value: Value) {
    if let Ok(mut timings) = TIMINGS.lock() {
        timings
            .get_or_insert_with(Map::new)
            .insert(name.to_owned(), value);
    }
}

pub fn timings() -> Value {
    TIMINGS
        .lock()
        .ok()
        .and_then(|timings| timings.clone())
        .map_or_else(|| json!({}), Value::Object)
}

fn notify_route_changed() {
    if let Some(changed) = ROUTE_CHANGED.get().copied() {
        DispatchQueue::main().exec_async(changed);
    }
}

fn set_route(route: &str) {
    if let Ok(mut current) = ROUTE.lock() {
        route.clone_into(&mut current);
    }
    notify_route_changed();
}

pub fn on_route_change(changed: fn()) {
    let _ = ROUTE_CHANGED.set(changed);
}

pub fn route() -> String {
    ROUTE
        .lock()
        .ok()
        .map(|route| route.clone())
        .filter(|route| !route.is_empty())
        .unwrap_or_else(|| "none".into())
}

fn process_start() -> Option<Duration> {
    let mut info = [0u8; 1024];
    let mut size = info.len();
    let mut name = [
        libc::CTL_KERN,
        libc::KERN_PROC,
        libc::KERN_PROC_PID,
        unsafe { libc::getpid() },
    ];
    let failed = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            4,
            info.as_mut_ptr().cast(),
            &mut size,
            core::ptr::null_mut(),
            0,
        )
    } != 0;
    if failed {
        return None;
    }
    let start: libc::timeval = unsafe { core::ptr::read_unaligned(info.as_ptr().cast()) };
    let seconds = u64::try_from(start.tv_sec).ok()?;
    let micros = u32::try_from(start.tv_usec).ok()?;
    Some(Duration::new(seconds, micros * 1000))
}

fn milliseconds_since_launch() -> f64 {
    let Some(start) = process_start() else {
        return -1.0;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    (now.as_secs_f64() - start.as_secs_f64()) * 1000.0
}

fn rounded(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn record_moment_now(name: &str) {
    record_timing(name, json!(rounded(milliseconds_since_launch())));
}

fn record_first_frame(batch: &[u8]) {
    if FIRST_FRAME_RECORDED.swap(true, Ordering::Relaxed) {
        return;
    }
    let identifier = batch.get(2..6).map_or(0, |bytes| {
        i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    });
    record_moment_now("firstFrameMs");
    record_timing(
        "firstFrameCreatesRoot",
        json!(batch.len() >= 6 && batch[1] == 1 && identifier == 1),
    );
    notify_route_changed();
}

fn disabled_key() -> String {
    format!("rewriteDisabled.{}.{COMMIT}", phoenix_uuid())
}

fn rewrite_disabled_for_build() -> bool {
    app::hook_cache::flag(&hooks_path(), &disabled_key())
}

fn disable_rewriting() {
    if REWRITE_DISABLED.swap(true, Ordering::SeqCst) {
        return;
    }
    app::hook_cache::set_flag(&hooks_path(), &disabled_key());
    record_timing(
        "rewriteFailures",
        json!(rewrite::astral_wire_rewrite_failures()),
    );
    set_route("rewrite-disabled");
    log(
        "phoenix: rewritten batches failed to parse; rewriting is off for this Phoenix build until astral updates",
    );
}

fn queue() -> Option<&'static DispatchQueue> {
    QUEUE.get().map(|queue| &**queue)
}

fn later(delay: Duration) -> DispatchTime {
    DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW)
}

fn monotonic_ms() -> f64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn take_buffer(buffer: &mut AstralWireBuffer) -> Vec<u8> {
    let bytes = if buffer.bytes.is_null() || buffer.length == 0 {
        Vec::new()
    } else {
        unsafe { core::slice::from_raw_parts(buffer.bytes, buffer.length) }.to_vec()
    };
    unsafe { rewrite::astral_wire_buffer_free(buffer) };
    bytes
}

fn empty_buffer() -> AstralWireBuffer {
    AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    }
}

fn schedule_tween() {
    let Some(queue) = queue() else {
        return;
    };
    if tween::astral_wire_tweens_active() == 0 || TWEEN_SCHEDULED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = queue.after(later(TWEEN_FRAME), || {
        LOCK.held(|| {
            let mut buffer = empty_buffer();
            let live = live();
            if unsafe { tween::astral_wire_tween_frame(&mut buffer, monotonic_ms()) } != 0 {
                let frame = take_buffer(&mut buffer);
                if live {
                    send_bytes(&frame);
                }
            }
        });
        TWEEN_SCHEDULED.store(false, Ordering::SeqCst);
        schedule_tween();
    });
}

fn schedule_retry() {
    schedule_tween();
    let Some(queue) = queue() else {
        return;
    };
    let soon = app::decorations_pending();
    let pending = mentions::astral_wire_pending_mentions() != 0;
    if (!soon && !pending) || RETRY_SCHEDULED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = queue.after(later(if soon { SOON } else { LATER }), || {
        RETRY_SCHEDULED.store(false, Ordering::SeqCst);
        flush();
    });
}

fn is_main_thread() -> bool {
    unsafe { libc::pthread_main_np() != 0 }
}

fn wait_for_plugins() {
    if PLUGIN_WAIT_OVER.load(Ordering::SeqCst) || is_main_thread() {
        return;
    }
    let (ready, signal) = &PLUGINS_READY;
    if let Ok(guard) = ready.lock() {
        let _ = signal.wait_timeout_while(guard, PLUGIN_WAIT, |ready| !*ready);
    }
    PLUGIN_WAIT_OVER.store(true, Ordering::SeqCst);
}

pub fn plugins_ready() {
    let (ready, signal) = &PLUGINS_READY;
    if let Ok(mut ready) = ready.lock() {
        *ready = true;
    }
    signal.notify_all();
}

fn is_batch(frame: &[u8]) -> bool {
    frame.len() >= 4 && frame[..4] == [0, 0, 0, 0]
}

fn rewrite_batch<T>(frame: &[u8], forward: impl FnOnce(&[u8]) -> T) -> T {
    let handled = LOCK.held(|| {
        let batch = &frame[4..];
        record_first_frame(batch);
        autoreleasepool(|_| {
            let captured = capture(batch);
            let unsupported_before = rewrite::astral_wire_unsupported_version();
            let mut rewritten = empty_buffer();
            let handled = if unsafe {
                rewrite::astral_settings_rewrite(batch.as_ptr(), batch.len(), &mut rewritten)
            } != 0
            {
                let bytes = take_buffer(&mut rewritten);
                capture_rewrite(&bytes, captured);
                let mut replacement = vec![0u8; 4];
                replacement.extend_from_slice(&bytes);
                forward(&replacement)
            } else {
                forward(frame)
            };
            if rewrite::astral_wire_rewrite_failures() >= MAX_REWRITE_FAILURES {
                disable_rewriting();
            }
            let unsupported = rewrite::astral_wire_unsupported_version();
            if unsupported != 0 && unsupported_before == 0 {
                set_route(&format!("unsupported-wire-v{unsupported}"));
            }
            handled
        })
    });
    schedule_retry();
    handled
}

fn host_original() -> Option<HostCall> {
    let address = HOST_ORIGINAL.load(Ordering::Acquire);
    (address != 0).then(|| unsafe { core::mem::transmute::<usize, HostCall>(address) })
}

fn host_vtable_original() -> Option<HostVtableCall> {
    let address = HOST_VTABLE_ORIGINAL.load(Ordering::Acquire);
    (address != 0).then(|| unsafe { core::mem::transmute::<usize, HostVtableCall>(address) })
}

fn frame_of<'a>(frame: *const u8, length: usize) -> &'a [u8] {
    if frame.is_null() || length == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(frame, length) }
    }
}

unsafe extern "C" fn intercept_host_call(
    context: *mut c_void,
    frame: *const u8,
    length: usize,
    result: *mut c_void,
) -> bool {
    wait_for_plugins();
    let Some(original) = host_original() else {
        return false;
    };
    let bytes = frame_of(frame, length);
    if host_vtable_original().is_some()
        || !is_batch(bytes)
        || REWRITE_DISABLED.load(Ordering::SeqCst)
    {
        return unsafe { original(context, frame, length, result) };
    }
    LOCK.held(|| HOST_CONTEXT.store(context, Ordering::Release));
    rewrite_batch(bytes, |forwarded| unsafe {
        original(context, forwarded.as_ptr(), forwarded.len(), result)
    })
}

fn resolve_properties(image: *const c_void) -> Option<String> {
    let names: &'static mut [*const c_char] =
        Box::leak(vec![core::ptr::null(); PROPERTY_CAPACITY].into_boxed_slice());
    let storage: &'static mut [c_char] = Box::leak(vec![0; PROPERTY_STORAGE].into_boxed_slice());
    let view = image_view(image);
    let started = Instant::now();
    let count = unsafe {
        astral_read_property_names(
            &view,
            names.as_mut_ptr(),
            PROPERTY_CAPACITY,
            storage.as_mut_ptr(),
            PROPERTY_STORAGE,
        )
    };
    if count == 0 {
        return Some("property-table-not-found".into());
    }
    let mut missing: *const c_char = core::ptr::null();
    unsafe { properties::astral_wire_resolve_properties(names.as_ptr(), count, &mut missing) };
    if !missing.is_null() {
        let name = unsafe { CStr::from_ptr(missing) }.to_string_lossy();
        return Some(format!("property-missing:{name}"));
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    record_timing("propertiesMs", json!(rounded(elapsed)));
    log(&format!(
        "phoenix: {count} view properties resolved in {elapsed:.1} ms"
    ));
    None
}

unsafe extern "C" fn intercept_host_vtable_call(
    callbacks: *mut c_void,
    frame: *const u8,
    length: usize,
) -> HostAnswer {
    HOST_CALLBACKS.store(callbacks, Ordering::Release);
    let Some(original) = host_vtable_original() else {
        return HostAnswer {
            capacity: NO_ANSWER,
            bytes: core::ptr::null_mut(),
            length: 0,
        };
    };
    let forward = |bytes: &[u8]| unsafe { original(callbacks, bytes.as_ptr(), bytes.len()) };
    let bytes = frame_of(frame, length);
    if is_batch(bytes) && !REWRITE_DISABLED.load(Ordering::SeqCst) {
        wait_for_plugins();
        return rewrite_batch(bytes, forward);
    }
    if bytes.len() >= 16 && bytes[0] == 1 {
        if unsafe { host_calls::astral_host_call_claimed(frame, length) } != 0 {
            return HostAnswer {
                capacity: NO_ANSWER,
                bytes: core::ptr::null_mut(),
                length: 0,
            };
        }
        let mut call = empty_buffer();
        if !REWRITE_DISABLED.load(Ordering::SeqCst)
            && unsafe { host_calls::astral_host_call_rewrite(frame, length, &mut call) } != 0
        {
            let rewritten = take_buffer(&mut call);
            return forward(&rewritten);
        }
    }
    unsafe { original(callbacks, frame, length) }
}

fn install_host_vtable(image: *const c_void) {
    let view = image_view(image);
    let offset = unsafe { astral_locate_host_vtable(&view) };
    if offset == 0 {
        log("phoenix: host callbacks vtable not found; astral cannot send host calls");
        return;
    }
    let vtable = image as usize + usize::try_from(offset).unwrap_or(0);
    let copy: &'static mut [usize; HOST_VTABLE_WORDS] = Box::leak(Box::new([0; HOST_VTABLE_WORDS]));
    unsafe {
        core::ptr::copy_nonoverlapping(vtable as *const usize, copy.as_mut_ptr(), HOST_VTABLE_WORDS)
    };
    HOST_VTABLE_ORIGINAL.store(copy[HOST_CALL_SLOT], Ordering::Release);
    copy[HOST_CALL_SLOT] = intercept_host_vtable_call as *const () as usize;
    for attempt in 0..VTABLE_ATTEMPTS {
        let mut callbacks: *mut c_void = core::ptr::null_mut();
        let swapped = unsafe {
            astral_host_vtable_swap(
                vtable,
                copy.as_ptr().cast(),
                &mut callbacks,
                attempt % 5 == 4,
            )
        };
        if swapped != 0 {
            HOST_CALLBACKS.store(callbacks, Ordering::Release);
            log(&format!(
                "phoenix: host callbacks rerouted ({swapped} reference(s), attempt {})",
                attempt + 1
            ));
            return;
        }
        std::thread::sleep(VTABLE_RETRY);
    }
    log("phoenix: host callbacks reference not found; astral cannot send host calls");
}

unsafe extern "C" fn invoke_host_call(frame: *const u8, length: usize) -> c_int {
    let callbacks = HOST_CALLBACKS.load(Ordering::Acquire);
    if host_vtable_original().is_none() || callbacks.is_null() || frame.is_null() || length == 0 {
        return 0;
    }
    let call = frame_of(frame, length).to_vec();
    DispatchQueue::main().exec_async(move || {
        let callbacks = HOST_CALLBACKS.load(Ordering::Acquire);
        if let (false, Some(original)) = (callbacks.is_null(), host_vtable_original()) {
            unsafe { original(callbacks, call.as_ptr(), call.len()) };
        }
    });
    1
}

fn resolve_host_names(image: *const c_void) {
    let started = Instant::now();
    let view = image_view(image);
    let count = unsafe { host_names::astral_host_names_resolve_image(&view) };
    record_timing("hostNames", json!(count));
    install_host_vtable(image);
    if count != 0 {
        host_send::astral_host_calls_set_invoker(Some(invoke_host_call));
    }
    log(&format!(
        "phoenix: {count} host names resolved in {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    ));
}

fn read_u32(address: usize) -> u32 {
    unsafe { core::ptr::read_unaligned(address as *const u32) }
}

fn text_segment_size(image: *const c_void) -> usize {
    let base = image as usize;
    let commands = read_u32(base + 16);
    let mut cursor = base + MACH_HEADER_64_SIZE;
    let mut size = 0;
    for _ in 0..commands {
        let command = read_u32(cursor);
        let command_size = read_u32(cursor + 4) as usize;
        let name = unsafe { core::slice::from_raw_parts((cursor + 8) as *const u8, 16) };
        if command == LOAD_COMMAND_SEGMENT_64 && name.starts_with(b"__TEXT\0") {
            size = unsafe { core::ptr::read_unaligned((cursor + 32) as *const u64) } as usize;
        }
        cursor += command_size;
    }
    size
}

fn install_host_call(image: *const c_void, host_call: u64) {
    let base = image as usize;
    let call = base + usize::try_from(host_call).unwrap_or(0);
    let target = HostCallImage {
        text_start: base,
        text_end: base + text_segment_size(image),
        call,
    };
    HOST_ORIGINAL.store(call, Ordering::Release);
    if let Ok(mut route) = ROUTE.lock() {
        "host-call-pending".clone_into(&mut route);
    }
    record_moment_now("routeStartMs");
    let job = Sendable((target, image));
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::UserInitiated,
    ))
    .exec_async(move || {
        let (target, image) = job.into_inner();
        for attempt in 0..HOST_CALL_ATTEMPTS {
            let mut context: *mut c_void = core::ptr::null_mut();
            let scan_started = Instant::now();
            let swapped = unsafe {
                astral_host_call_swap(
                    &target,
                    intercept_host_call,
                    &mut context,
                    attempt % 10 == 9,
                )
            };
            record_timing(
                "lastScanMs",
                json!(rounded(scan_started.elapsed().as_secs_f64() * 1000.0)),
            );
            if swapped != 0 {
                record_moment_now("swapMs");
                record_timing("swapAttempt", json!(attempt + 1));
                record_timing(
                    "recordRegionTag",
                    json!(unsafe { astral_host_call_last_tag() }),
                );
                LOCK.held(|| {
                    if HOST_CONTEXT.load(Ordering::Acquire).is_null() {
                        HOST_CONTEXT.store(context, Ordering::Release);
                    }
                });
                set_route("host-call");
                log(&format!(
                    "phoenix: host call route installed ({swapped} record(s), attempt {})",
                    attempt + 1
                ));
                resolve_host_names(image);
                return;
            }
            std::thread::sleep(if attempt < FAST_ATTEMPTS {
                FAST_RETRY
            } else {
                SLOW_RETRY
            });
        }
        set_route("host-call-missing");
        log("phoenix: host call record not found");
    });
}

fn host_reachable() -> bool {
    (host_vtable_original().is_some() && !HOST_CALLBACKS.load(Ordering::Acquire).is_null())
        || (host_original().is_some() && !HOST_CONTEXT.load(Ordering::Acquire).is_null())
}

fn live() -> bool {
    host_reachable()
        && rewrite::astral_wire_unsupported_version() == 0
        && !REWRITE_DISABLED.load(Ordering::SeqCst)
}

fn send_bytes(bytes: &[u8]) {
    let mut frame = vec![0u8; 4];
    frame.extend_from_slice(bytes);
    let callbacks = HOST_CALLBACKS.load(Ordering::Acquire);
    match (host_vtable_original(), host_original()) {
        (Some(original), _) if !callbacks.is_null() => {
            unsafe { original(callbacks, frame.as_ptr(), frame.len()) };
        }
        (_, Some(original)) => {
            unsafe {
                original(
                    HOST_CONTEXT.load(Ordering::Acquire),
                    frame.as_ptr(),
                    frame.len(),
                    core::ptr::null_mut(),
                )
            };
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixDeliver(bytes: *const u8, length: usize) {
    let Some(queue) = queue() else {
        return;
    };
    if bytes.is_null() || length == 0 {
        return;
    }
    let batch = frame_of(bytes, length).to_vec();
    queue.exec_async(move || {
        LOCK.held(|| {
            if live() {
                send_bytes(&batch);
            }
        });
        notify_route_changed();
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixLockWire() {
    LOCK.lock();
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixUnlockWire() {
    LOCK.unlock();
}

fn flush() {
    let Some(queue) = queue() else {
        return;
    };
    queue.exec_async(|| {
        if live() {
            let updates = app::pending_updates();
            LOCK.held(|| {
                if !updates.is_empty() && live() {
                    send_bytes(&updates);
                }
            });
        }
        schedule_retry();
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPhoenixRefreshDecorations() {
    app::refresh_decorations();
    flush();
}

fn navigate(work: impl FnOnce() + Send + 'static) {
    if let Some(queue) = NAVIGATOR_QUEUE.get() {
        queue.exec_async(work);
    }
}

fn page_depth() -> i32 {
    pages::astral_page_depth()
}

fn identifier_of(view: &AnyObject) -> String {
    let identifier: Option<Retained<NSString>> =
        unsafe { msg_send![view, accessibilityIdentifier] };
    identifier
        .map(|identifier| identifier.to_string())
        .unwrap_or_default()
}

fn view_of(recognizer: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![recognizer, view] }
}

fn superview(view: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![view, superview] }
}

fn is_kind(object: &AnyObject, class: Option<&AnyClass>) -> bool {
    let Some(class) = class else {
        return false;
    };
    let kind: Bool = unsafe { msg_send![object, isKindOfClass: class] };
    kind.as_bool()
}

fn guest_tap() -> Option<&'static AnyClass> {
    GUEST_TAP.get().copied().flatten()
}

fn location(recognizer: &AnyObject) -> CGPoint {
    let view = view_of(recognizer);
    unsafe { msg_send![recognizer, locationInView: view.as_deref()] }
}

fn translation(recognizer: &AnyObject) -> CGPoint {
    let view = view_of(recognizer);
    unsafe { msg_send![recognizer, translationInView: view.as_deref()] }
}

fn press_later(identifier: String) {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::UserInitiated,
    ))
    .exec_async(move || {
        app::pressable::press(&identifier);
    });
}

fn pressed_identifier(recognizer: &AnyObject) -> Option<String> {
    let boundary = view_of(recognizer)?;
    let point = location(recognizer);
    let nothing: *const AnyObject = core::ptr::null();
    let hit: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*boundary, hitTest: point, withEvent: nothing] };
    let mut candidate = Some(hit.unwrap_or_else(|| boundary.clone()));
    while let Some(view) = candidate {
        let identifier = identifier_of(&view);
        if !identifier.is_empty()
            && !matches!(app::pressable::pressable(&identifier), Pressable::Ignored)
        {
            return Some(identifier);
        }
        if core::ptr::eq(&*view, &*boundary) {
            return None;
        }
        candidate = superview(&view);
    }
    None
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralSettingsTarget"]
    struct SettingsTarget;

    impl SettingsTarget {
        #[unsafe(method(edgeSwiped:))]
        fn edge_swiped(&self, recognizer: &AnyObject) {
            let state: isize = unsafe { msg_send![recognizer, state] };
            if state != GESTURE_ENDED || page_depth() == 0 || translation(recognizer).x < EDGE_SWIPE_DISTANCE {
                return;
            }
            navigate(|| {
                astral_core::settings::navigator::back();
            });
        }

        #[unsafe(method(gestureRecognizerShouldBegin:))]
        fn should_begin(&self, recognizer: &AnyObject) -> bool {
            should_begin(recognizer)
        }

        #[unsafe(method(gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:))]
        fn simultaneous(&self, _recognizer: &AnyObject, _other: &AnyObject) -> bool {
            true
        }

        #[unsafe(method(gestureRecognizer:shouldBeRequiredToFailByGestureRecognizer:))]
        fn required_to_fail(&self, recognizer: &AnyObject, other: &AnyObject) -> bool {
            required_to_fail(recognizer, other)
        }

        #[unsafe(method(tapped:))]
        fn tapped(&self, recognizer: &AnyObject) {
            let state: isize = unsafe { msg_send![recognizer, state] };
            if state != GESTURE_ENDED {
                return;
            }
            let Some(identifier) = pressed_identifier(recognizer) else {
                return;
            };
            match app::pressable::pressable(&identifier) {
                Pressable::Navigator => navigate(move || {
                    app::pressable::press(&identifier);
                    schedule_tween();
                }),
                Pressable::MessageAction => {
                    let pending = RcBlock::new(move || press_later(identifier.clone()));
                    super::message_menu::AstralDismissMessageMenu(&pending);
                }
                Pressable::Inserted => press_later(identifier),
                _ => {}
            }
        }
    }
);

fn should_begin(recognizer: &AnyObject) -> bool {
    if is_kind(recognizer, Some(class!(UITapGestureRecognizer))) {
        let identifier = view_of(recognizer)
            .map(|view| identifier_of(&view))
            .unwrap_or_default();
        return astral_core::lua::host::events::pick_expression(&identifier);
    }
    if page_depth() == 0 || !is_kind(recognizer, Some(class!(UIPanGestureRecognizer))) {
        return false;
    }
    let touch = location(recognizer);
    let moved = translation(recognizer);
    touch.x - moved.x <= EDGE_SWIPE_START && moved.x > moved.y.abs()
}

fn is_expression_tap(view: &AnyObject, recognizer: &AnyObject) -> bool {
    associated(view, &EXPRESSION_TAP_KEY).is_some_and(|tap| core::ptr::eq(&*tap, recognizer))
}

fn is_descendant(view: &AnyObject, ancestor: &AnyObject) -> bool {
    let descendant: Bool = unsafe { msg_send![view, isDescendantOfView: ancestor] };
    descendant.as_bool()
}

fn required_to_fail(recognizer: &AnyObject, other: &AnyObject) -> bool {
    let Some(view) = view_of(recognizer) else {
        return false;
    };
    if !is_expression_tap(&view, recognizer) {
        return false;
    }
    let Some(other_view) = view_of(other) else {
        return false;
    };
    if is_expression_tap(&other_view, other) {
        return false;
    }
    let tap = is_kind(other, guest_tap()) || is_kind(other, Some(class!(UITapGestureRecognizer)));
    tap && (is_descendant(&view, &other_view) || is_descendant(&other_view, &view))
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralSliderTarget"]
    struct SliderTarget;

    impl SliderTarget {
        #[unsafe(method(changed:))]
        fn changed(&self, slider: &AnyObject) {
            let Some(identifier) = associated(slider, &SLIDER_KEY) else {
                return;
            };
            let identifier: Retained<NSString> = unsafe { msg_send![&*identifier, description] };
            let identifier = identifier.to_string();
            let minimum: f32 = unsafe { msg_send![slider, minimumValue] };
            let maximum: f32 = unsafe { msg_send![slider, maximumValue] };
            let value: f32 = unsafe { msg_send![slider, value] };
            let span = maximum - minimum;
            let fraction = if span > 0.0 { f64::from((value - minimum) / span) } else { 0.0 };
            navigate(move || {
                astral_core::settings::navigator::slide(&identifier, fraction);
            });
        }
    }
);

fn target() -> &'static SettingsTarget {
    TARGET
        .get_or_init(|| Shared(unsafe { msg_send![SettingsTarget::class(), new] }))
        .get()
}

fn slider_target() -> &'static SliderTarget {
    SLIDER_TARGET
        .get_or_init(|| Shared(unsafe { msg_send![SliderTarget::class(), new] }))
        .get()
}

fn subviews(view: &AnyObject) -> Vec<Retained<AnyObject>> {
    let children: Retained<objc2_foundation::NSArray<AnyObject>> =
        unsafe { msg_send![view, subviews] };
    children.to_vec()
}

fn find_slider(view: &AnyObject) -> Option<Retained<AnyObject>> {
    if is_kind(view, Some(class!(UISlider))) {
        return Some(view.retain());
    }
    subviews(view).iter().find_map(|child| find_slider(child))
}

fn class_name(object: &AnyObject) -> String {
    object.class().name().to_string_lossy().into_owned()
}

fn hierarchy(view: &AnyObject, depth: usize) -> String {
    let mut text = format!("{}{}", " ".repeat(depth * 2), class_name(view));
    if depth < HIERARCHY_DEPTH {
        for child in subviews(view) {
            text.push('\n');
            text.push_str(&hierarchy(&child, depth + 1));
        }
    }
    text
}

fn route_slider(view: &AnyObject, identifier: &str) {
    let Some(slider) = find_slider(view) else {
        log(&format!(
            "phoenix: no UISlider under {identifier}:\n{}",
            hierarchy(view, 0)
        ));
        return;
    };
    if associated(&slider, &SLIDER_KEY).is_some() {
        return;
    }
    let minimum: f32 = unsafe { msg_send![&*slider, minimumValue] };
    let maximum: f32 = unsafe { msg_send![&*slider, maximumValue] };
    log(&format!(
        "phoenix: routed {identifier} ({} in {}, {minimum:.0} to {maximum:.0})",
        class_name(&slider),
        class_name(view)
    ));
    associate(
        &slider,
        &SLIDER_KEY,
        &NSString::from_str(identifier),
        COPY_NONATOMIC,
    );
    let _: () = unsafe {
        msg_send![&*slider, addTarget: slider_target(), action: sel!(changed:), forControlEvents: TOUCH_UP_INSIDE_OR_OUTSIDE]
    };
}

fn tap_recognizer(action: Sel) -> Retained<AnyObject> {
    unsafe {
        msg_send![msg_send![class!(UITapGestureRecognizer), alloc], initWithTarget: target(), action: action]
    }
}

fn recognizers(view: &AnyObject) -> Vec<Retained<AnyObject>> {
    let list: Option<Retained<objc2_foundation::NSArray<AnyObject>>> =
        unsafe { msg_send![view, gestureRecognizers] };
    list.map(|list| list.to_vec()).unwrap_or_default()
}

fn route_expression_tap(view: &AnyObject) {
    if associated(view, &EXPRESSION_TAP_KEY).is_some() {
        return;
    }
    let tap = tap_recognizer(sel!(tapped:));
    let _: () = unsafe { msg_send![&*tap, setDelegate: target()] };
    let _: () = unsafe { msg_send![view, addGestureRecognizer: &*tap] };
    for stock in recognizers(view) {
        if is_kind(&stock, guest_tap()) {
            let _: () = unsafe { msg_send![&*stock, requireGestureRecognizerToFail: &*tap] };
        }
    }
    associate(view, &EXPRESSION_TAP_KEY, &tap, RETAIN_NONATOMIC);
}

fn route_view(view: &AnyObject) {
    super::message_menu::AstralTrackOverflowAction(view);
    let mut routed_guest_tap = false;
    let mut candidate = Some(view.retain());
    let mut depth = 0;
    while let (Some(current), true) = (candidate, depth < ROUTE_DEPTH) {
        for recognizer in recognizers(&current) {
            if !is_kind(&recognizer, guest_tap()) {
                continue;
            }
            routed_guest_tap = true;
            if associated(&recognizer, &ROUTED_KEY).is_some() {
                continue;
            }
            let nothing: *const AnyObject = core::ptr::null();
            let no_action: Option<Sel> = None;
            let _: () =
                unsafe { msg_send![&*recognizer, removeTarget: nothing, action: no_action] };
            let _: () =
                unsafe { msg_send![&*recognizer, addTarget: target(), action: sel!(tapped:)] };
            associate(
                &recognizer,
                &ROUTED_KEY,
                &objc2_foundation::NSNumber::new_bool(true),
                RETAIN_NONATOMIC,
            );
        }
        candidate = superview(&current);
        depth += 1;
    }
    let identifier = identifier_of(view);
    let pressable = !matches!(app::pressable::pressable(&identifier), Pressable::Ignored);
    if routed_guest_tap || !pressable || associated(view, &FALLBACK_TAP_KEY).is_some() {
        return;
    }
    let tap = tap_recognizer(sel!(tapped:));
    let _: () = unsafe { msg_send![&*tap, setCancelsTouchesInView: false] };
    let _: () = unsafe { msg_send![view, addGestureRecognizer: &*tap] };
    associate(view, &FALLBACK_TAP_KEY, &tap, RETAIN_NONATOMIC);
}

fn toast_target(view: Option<Retained<AnyObject>>) -> Option<Retained<AnyObject>> {
    let mut current = view;
    while let Some(view) = current {
        if identifier_of(&view).starts_with(TOAST_PREFIX) {
            return Some(view);
        }
        current = superview(&view);
    }
    None
}

unsafe extern "C-unwind" fn toast_window_hit_test(
    this: *mut AnyObject,
    selector: Sel,
    point: CGPoint,
    event: *mut AnyObject,
) -> *mut AnyObject {
    static VIEW_HIT_TEST: OnceLock<Option<HitTest>> = OnceLock::new();
    let view_hit_test = VIEW_HIT_TEST.get_or_init(|| {
        unsafe { class_getMethodImplementation(class!(UIView), selector) }
            .map(|implementation| unsafe { core::mem::transmute::<Imp, HitTest>(implementation) })
    });
    if let Some(view_hit_test) = view_hit_test {
        let hit = unsafe { Retained::retain(view_hit_test(this, selector, point, event)) };
        if let Some(toast) = toast_target(hit) {
            return Retained::autorelease_return(toast);
        }
    }
    match ORIGINAL_WINDOW_HIT_TEST.get() {
        Some(original) => unsafe { original(this, selector, point, event) },
        None => core::ptr::null_mut(),
    }
}

fn route_toast_touches(window_class: &AnyClass) {
    static ROUTED: std::sync::Once = std::sync::Once::new();
    ROUTED.call_once(|| {
        let replacement = unsafe { core::mem::transmute::<HitTest, Imp>(toast_window_hit_test) };
        if let Some(original) =
            unsafe { swizzle::install(window_class, sel!(hitTest:withEvent:), replacement) }
        {
            let _ = ORIGINAL_WINDOW_HIT_TEST
                .set(unsafe { core::mem::transmute::<Imp, HitTest>(original) });
        }
    });
}

fn window_of(view: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![view, window] }
}

unsafe extern "C-unwind" fn overlay_did_move_to_window(view: *mut AnyObject, selector: Sel) {
    if let Some(original) = ORIGINAL_DID_MOVE_TO_WINDOW.get() {
        unsafe { original(view, selector) };
    }
    let Some(view) = (unsafe { view.as_ref() }) else {
        return;
    };
    if window_of(view).is_some() {
        return;
    }
    let identifier = identifier_of(view);
    if !identifier.starts_with(OVERLAY_PREFIX) {
        return;
    }
    let weak = Sendable(Weak::from_retained(&view.retain()));
    let _ = DispatchQueue::main().after(later(OVERLAY_GONE_DELAY), move || {
        let view = weak.into_inner().load();
        if view.as_deref().and_then(window_of).is_some() {
            return;
        }
        app::overlay_view_gone(&identifier);
    });
}

fn sheet_input_identifier(view: &AnyObject) -> Option<String> {
    let mut candidate = Some(view.retain());
    for _ in 0..SHEET_INPUT_DEPTH {
        let current = candidate?;
        let identifier = identifier_of(&current);
        if identifier.starts_with(SHEET_INPUT_PREFIX) {
            return Some(identifier);
        }
        candidate = superview(&current);
    }
    None
}

fn report_sheet_input(notification: &AnyObject) {
    let object: Option<Retained<AnyObject>> = unsafe { msg_send![notification, object] };
    let Some(view) = object.filter(|object| is_kind(object, Some(class!(UIView)))) else {
        return;
    };
    let Some(identifier) = sheet_input_identifier(&view) else {
        return;
    };
    let responds: Bool = unsafe { msg_send![&*view, respondsToSelector: sel!(text)] };
    let text: Option<Retained<NSString>> = if responds.as_bool() {
        unsafe { msg_send![&*view, text] }
    } else {
        None
    };
    app::sheet_input_changed(
        &identifier,
        &text.map(|text| text.to_string()).unwrap_or_default(),
    );
}

fn observe_sheet_inputs() {
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
    for name in [unsafe { UITextFieldTextDidChangeNotification }, unsafe {
        UITextViewTextDidChangeNotification
    }] {
        let handler = RcBlock::new(|notification: core::ptr::NonNull<AnyObject>| {
            report_sheet_input(unsafe { notification.as_ref() })
        });
        let nothing: *const AnyObject = core::ptr::null();
        let _: Retained<AnyObject> = unsafe {
            msg_send![&*center, addObserverForName: name, object: nothing, queue: &*main, usingBlock: &*handler]
        };
    }
}

fn is_expression(identifier: &str) -> bool {
    EXPRESSION_PREFIXES
        .iter()
        .any(|prefix| identifier.starts_with(prefix))
}

fn still_identified(view: &Weak<AnyObject>, identifier: &str) -> Option<Retained<AnyObject>> {
    view.load().filter(|view| identifier_of(view) == identifier)
}

unsafe extern "C-unwind" fn set_identifier(
    view: *mut AnyObject,
    selector: Sel,
    identifier: *mut NSString,
) {
    if let Some(original) = ORIGINAL_SET_IDENTIFIER.get() {
        unsafe { original(view, selector, identifier) };
    }
    let (Some(view), Some(identifier)) = (unsafe { view.as_ref() }, unsafe { identifier.as_ref() })
    else {
        return;
    };
    let identifier = identifier.to_string();
    let weak = Sendable(Weak::from_retained(&view.retain()));
    if identifier.starts_with(TOAST_PREFIX) {
        let toast = Sendable(Weak::from_retained(&view.retain()));
        DispatchQueue::main().exec_async(move || {
            if let Some(window) = toast.into_inner().load().as_deref().and_then(window_of) {
                route_toast_touches(window.class());
            }
        });
    }
    let pressable = app::pressable::pressable(&identifier);
    if matches!(pressable, Pressable::Slider) {
        DispatchQueue::main().exec_async(move || {
            if let Some(view) = still_identified(&weak.into_inner(), &identifier) {
                route_slider(&view, &identifier);
            }
        });
        return;
    }
    let expression = is_expression(&identifier);
    if matches!(pressable, Pressable::Ignored) && !expression {
        return;
    }
    DispatchQueue::main().exec_async(move || {
        let Some(view) = still_identified(&weak.into_inner(), &identifier) else {
            return;
        };
        if expression {
            route_expression_tap(&view);
        } else {
            route_view(&view);
        }
    });
}

fn attach_edge_swipe(host: &AnyObject) {
    if associated(host, &EDGE_SWIPE_KEY).is_some() {
        return;
    }
    let swipe: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(UIPanGestureRecognizer), alloc], initWithTarget: target(), action: sel!(edgeSwiped:)]
    };
    let _: () = unsafe { msg_send![&*swipe, setDelegate: target()] };
    let _: () = unsafe { msg_send![host, addGestureRecognizer: &*swipe] };
    associate(host, &EDGE_SWIPE_KEY, &swipe, RETAIN_NONATOMIC);
}

unsafe extern "C-unwind" fn should_receive(
    navigator: *mut AnyObject,
    selector: Sel,
    recognizer: *mut AnyObject,
    touch: *mut AnyObject,
) -> Bool {
    if let Some(recognizer) = unsafe { recognizer.as_ref() } {
        if let Some(host) = view_of(recognizer) {
            attach_edge_swipe(&host);
        }
        if page_depth() > 0 && is_kind(recognizer, Some(class!(UIPanGestureRecognizer))) {
            return Bool::NO;
        }
    }
    match ORIGINAL_SHOULD_RECEIVE.get() {
        Some(original) => unsafe { original(navigator, selector, recognizer, touch) },
        None => Bool::YES,
    }
}

fn start_route() -> Option<String> {
    let image = super::phoenix_image::AstralPhoenixImage();
    if image.is_null() {
        return Some("unsupported-image".into());
    }
    if let Some(stopped) = app::stop_list_reason(&phoenix_uuid()) {
        set_route("stopped-by-catalog");
        return Some(format!("stopped-by-catalog: {stopped}"));
    }
    let (ops_arrived, host_call) = locate_hook_points(image);
    if ops_arrived == 0 {
        return Some("ops-entry-not-found".into());
    }
    if host_call == 0 {
        return Some("host-call-not-found".into());
    }
    if rewrite_disabled_for_build() {
        set_route("rewrite-disabled");
        return Some("rewrite-disabled".into());
    }
    if let Some(refusal) = resolve_properties(image) {
        return Some(refusal);
    }
    app::prepare_wire_tracking();
    start_capture();
    install_host_call(image, host_call);
    None
}

fn start_phoenix_route() -> Option<String> {
    ROUTE_REFUSAL.get_or_init(start_route).clone()
}

extern "C" fn phoenix_image_added(header: *const c_void, _slide: isize) {
    let mut info: libc::Dl_info = unsafe { core::mem::zeroed() };
    if unsafe { libc::dladdr(header, &mut info) } == 0 || info.dli_fname.is_null() {
        return;
    }
    let path = unsafe { CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    if !path.contains(PHOENIX_FRAMEWORK) {
        return;
    }
    record_moment_now("phoenixLoadedMs");
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::UserInteractive,
    ))
    .exec_async(|| {
        start_phoenix_route();
        if let Some(started) = ROUTE_STARTED.get().copied() {
            DispatchQueue::main().exec_async(started);
        }
    });
}

pub fn start_route_when_loaded(started: fn()) {
    let _ = ROUTE_STARTED.set(started);
    unsafe { _dyld_register_func_for_add_image(phoenix_image_added) };
}

fn hook_should_receive() {
    let Some(navigator) = AnyClass::get(c"LibdiscordHost.NavigatorBox") else {
        return;
    };
    let selector = sel!(gestureRecognizer:shouldReceiveTouch:);
    let method = unsafe { class_getInstanceMethod(navigator, selector) };
    if method.is_null() {
        return;
    }
    let encoding = unsafe { method_getTypeEncoding(method) };
    if encoding.is_null() || unsafe { CStr::from_ptr(encoding) } != SHOULD_RECEIVE_ENCODING {
        return;
    }
    let replacement = unsafe { core::mem::transmute::<ShouldReceive, Imp>(should_receive) };
    if let Some(original) =
        unsafe { swizzle::replace(navigator, &Kind::Instance, selector, replacement) }
    {
        let _ = ORIGINAL_SHOULD_RECEIVE
            .set(unsafe { core::mem::transmute::<Imp, ShouldReceive>(original) });
    }
}

fn hook_view(selector: Sel, replacement: Imp) -> Option<Imp> {
    unsafe { swizzle::replace(class!(UIView), &Kind::Instance, selector, replacement) }
}

pub fn install() -> Option<String> {
    if INSTALLED.load(Ordering::SeqCst) {
        return None;
    }
    if let Some(refusal) = start_phoenix_route() {
        return Some(refusal);
    }
    let _ = GUEST_TAP.set(AnyClass::get(c"LibdiscordHost.GuestTapRecognizer"));
    INSTALLED.store(true, Ordering::SeqCst);
    let _ = NAVIGATOR_QUEUE.set(DispatchQueue::new("app.astral.settings-navigator", None));
    target();
    let _ = QUEUE.set(DispatchQueue::new("app.astral.phoenix-settings", None));
    hook_should_receive();
    let identifier = unsafe { core::mem::transmute::<SetIdentifier, Imp>(set_identifier) };
    if let Some(original) = hook_view(sel!(setAccessibilityIdentifier:), identifier) {
        let _ = ORIGINAL_SET_IDENTIFIER
            .set(unsafe { core::mem::transmute::<Imp, SetIdentifier>(original) });
    }
    let moved = unsafe { core::mem::transmute::<DidMoveToWindow, Imp>(overlay_did_move_to_window) };
    if let Some(original) = hook_view(sel!(didMoveToWindow), moved) {
        let _ = ORIGINAL_DID_MOVE_TO_WINDOW
            .set(unsafe { core::mem::transmute::<Imp, DidMoveToWindow>(original) });
    }
    observe_sheet_inputs();
    None
}

pub fn record_moment(name: &str) {
    record_moment_now(name);
}
