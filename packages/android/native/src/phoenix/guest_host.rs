use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use astral_core::app::{self, guest_event};
use astral_core::wire::host_calls;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JValue};
use jni::sys::jlong;

use crate::runtime::bridge::log;
use crate::{
    interface::navigation_back, launch::activities, launch::startup, runtime::java,
    runtime::reflection,
};

const BRIDGE_PACKAGES: [&str; 2] = [
    "com.discord.nativeapp.leyline.bridge",
    "com.discord.nativeapp.bridge",
];
const FUNCTION0: &str = "kotlin.jvm.functions.Function0";
const RETRY_INTERVAL_MS: jlong = 1000;
const TWEEN_FRAME_MS: jlong = 16;
const GUEST_EVENT_PASS: i32 = 0;
const GUEST_EVENT_CLOSE_MENU: i32 = 2;
const MINIMUM_HOST_REQUEST: usize = 16;
const HOST_REQUEST_KIND: u8 = 1;

thread_local! {
    static DELIVERING: Cell<bool> = const { Cell::new(false) };
    static RESENDING: Cell<bool> = const { Cell::new(false) };
}

static CAPTURING: AtomicBool = AtomicBool::new(false);
static TWEENING: AtomicBool = AtomicBool::new(false);
static HOST: Mutex<Option<GlobalRef>> = Mutex::new(None);
static APPLY_OPS: OnceLock<GlobalRef> = OnceLock::new();
static HOST_INVOKE: OnceLock<GlobalRef> = OnceLock::new();
static WORKER: OnceLock<GlobalRef> = OnceLock::new();

pub fn set_capturing(capturing: bool) {
    CAPTURING.store(capturing, Ordering::Relaxed);
}

fn capturing() -> bool {
    CAPTURING.load(Ordering::Relaxed)
}

fn host() -> Option<GlobalRef> {
    HOST.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn remember_host(env: &mut JNIEnv, host: &JObject) -> Result<()> {
    let mut held = HOST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(current) = held.as_ref()
        && env.is_same_object(current.as_obj(), host)?
    {
        return Ok(());
    }
    *held = Some(env.new_global_ref(host)?);
    Ok(())
}

fn worker<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(handler) = WORKER.get() {
        return env.new_local_ref(handler.as_obj());
    }
    let name = env.new_string("astral-wire")?;
    let thread = env.new_object(
        "android/os/HandlerThread",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&name)],
    )?;
    env.call_method(&thread, "start", "()V", &[])?;
    let looper = env
        .call_method(&thread, "getLooper", "()Landroid/os/Looper;", &[])?
        .l()?;
    let handler = env.new_object(
        "android/os/Handler",
        "(Landroid/os/Looper;)V",
        &[JValue::Object(&looper)],
    )?;
    let global = env.new_global_ref(&handler)?;
    env.new_local_ref(WORKER.get_or_init(|| global).as_obj())
}

fn post_after<F>(env: &mut JNIEnv, delay_ms: jlong, work: F) -> Result<()>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<()> + Send + 'static,
{
    let handler = worker(env)?;
    let task = java::runnable(env, move |env| {
        let outcome = work(env);
        java::log_failure(env, "run astral's ViewWire work", outcome);
        Ok(())
    })?;
    env.call_method(
        &handler,
        "postDelayed",
        "(Ljava/lang/Runnable;J)Z",
        &[JValue::Object(&task), JValue::Long(delay_ms)],
    )?;
    Ok(())
}

fn post<F>(env: &mut JNIEnv, work: F) -> Result<()>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<()> + Send + 'static,
{
    post_after(env, 0, work)
}

fn refresh_back(env: &JNIEnv) {
    if let Ok(vm) = env.get_java_vm() {
        navigation_back::refresh_from(&vm);
    }
}

fn int_value(env: &mut JNIEnv, boxed: &JObject) -> Result<i32> {
    env.call_method(boxed, "intValue", "()I", &[])?.i()
}

fn byte_argument(env: &mut JNIEnv, chain: &JObject, index: i32) -> Result<Option<Vec<u8>>> {
    let value = java::argument(env, chain, index)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(env.convert_byte_array(JByteArray::from(value))?))
}

fn capture(batch: &[u8]) {
    if capturing() {
        startup::capture_batch(batch);
    }
}

fn applied_ops<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject<'local>,
) -> Result<JObject<'local>> {
    let host = java::this_object(env, chain)?;
    remember_host(env, &host)?;
    let ops = byte_argument(env, chain, 0)?.unwrap_or_default();
    let length = java::argument(env, chain, 1)?;
    let length = usize::try_from(int_value(env, &length)?)
        .unwrap_or(0)
        .min(ops.len());
    let batch = &ops[..length];
    if DELIVERING.with(Cell::get) {
        capture(batch);
        return java::proceed(env, chain);
    }
    capture(batch);
    let rewritten = (!batch.is_empty()).then(|| app::rewrite(batch)).flatten();
    refresh_back(env);
    let result = match &rewritten {
        Some(rewritten) => {
            capture(rewritten);
            let array = JObject::from(env.byte_array_from_slice(rewritten)?);
            let size = java::boxed_int(env, i32::try_from(rewritten.len()).unwrap_or(i32::MAX))?;
            reflection::proceed_with(env, chain, &[&array, &size])?
        }
        None => java::proceed(env, chain)?,
    };
    schedule_tween(env);
    Ok(result)
}

fn apply(env: &mut JNIEnv, ops: &[u8]) -> Result<()> {
    let (Some(host), Some(method)) = (host(), APPLY_OPS.get()) else {
        return Ok(());
    };
    let array = JObject::from(env.byte_array_from_slice(ops)?);
    let size = java::boxed_int(env, i32::try_from(ops.len()).unwrap_or(i32::MAX))?;
    DELIVERING.with(|delivering| delivering.set(true));
    let delivered = reflection::invoke(env, method.as_obj(), host.as_obj(), &[&array, &size]);
    DELIVERING.with(|delivering| delivering.set(false));
    match delivered {
        Ok(_) => {
            refresh_back(env);
            schedule_tween(env);
        }
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!(
                "Failed to deliver astral's ViewWire update: {described}"
            ));
        }
    }
    Ok(())
}

fn apply_if_any(env: &mut JNIEnv, ops: &[u8]) -> Result<()> {
    if ops.is_empty() || host().is_none() {
        return Ok(());
    }
    apply(env, ops)
}

pub fn deliver(env: &mut JNIEnv, ops: Vec<u8>) -> Result<()> {
    post(env, move |env| apply(env, &ops))
}

pub fn post_pending_updates(env: &mut JNIEnv) -> Result<()> {
    post(env, |env| apply_if_any(env, &app::pending_updates()))
}

fn uptime_ms(env: &mut JNIEnv) -> Result<f64> {
    let uptime = env
        .call_static_method("android/os/SystemClock", "uptimeMillis", "()J", &[])?
        .j()?;
    Ok(uptime as f64)
}

fn tween_frame(env: &mut JNIEnv) -> Result<()> {
    let applied = uptime_ms(env).and_then(|now| apply_if_any(env, &app::tween_frame(now)));
    TWEENING.store(false, Ordering::Release);
    if app::tweens_active() {
        schedule_tween(env);
    }
    applied
}

fn schedule_tween(env: &mut JNIEnv) {
    if TWEENING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let scheduled = post_after(env, TWEEN_FRAME_MS, tween_frame);
    if scheduled.is_err() {
        TWEENING.store(false, Ordering::Release);
    }
    java::log_failure(env, "schedule a ViewWire tween frame", scheduled);
}

fn retry(env: &mut JNIEnv) -> Result<()> {
    let applied = apply_if_any(env, &app::pending_updates());
    schedule_tween(env);
    post_after(env, RETRY_INTERVAL_MS, retry)?;
    applied
}

fn resend_request(vm: &jni::JavaVM, host: &GlobalRef, frame: &[u8]) {
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let outgoing = app::intercept_host_request(frame).unwrap_or_else(|| frame.to_vec());
    let Some(invoke) = HOST_INVOKE.get() else {
        return;
    };
    RESENDING.with(|resending| resending.set(true));
    let sent = env
        .byte_array_from_slice(&outgoing)
        .map(JObject::from)
        .and_then(|array| reflection::invoke(&mut env, invoke.as_obj(), host.as_obj(), &[&array]));
    RESENDING.with(|resending| resending.set(false));
    if let Err(error) = sent {
        let described = java::describe_failure(&mut env, &error);
        log(&format!(
            "Failed to send a Discord request after plugins ran: {described}"
        ));
    }
}

fn host_call<'local>(env: &mut JNIEnv<'local>, chain: &JObject<'local>) -> Result<JObject<'local>> {
    let Some(frame) = byte_argument(env, chain, 0)? else {
        return java::proceed(env, chain);
    };
    if frame.len() < MINIMUM_HOST_REQUEST
        || frame[0] != HOST_REQUEST_KIND
        || RESENDING.with(Cell::get)
    {
        return java::proceed(env, chain);
    }
    if app::host_request_wanted(&frame) {
        let host = java::this_object(env, chain)?;
        let host = env.new_global_ref(host)?;
        let vm = env.get_java_vm()?;
        std::thread::spawn(move || resend_request(&vm, &host, &frame));
        return Ok(JObject::null());
    }
    if host_calls::claimed(&frame) {
        return Ok(JObject::null());
    }
    match app::rewrite_host_call(&frame) {
        Some(rewritten) => {
            let array = JObject::from(env.byte_array_from_slice(&rewritten)?);
            reflection::proceed_with(env, chain, &[&array])
        }
        None => java::proceed(env, chain),
    }
}

pub fn invoke_host(env: &mut JNIEnv, frame: &[u8]) -> bool {
    let (Some(host), Some(invoke)) = (host(), HOST_INVOKE.get()) else {
        return false;
    };
    RESENDING.with(|resending| resending.set(true));
    let sent = env
        .byte_array_from_slice(frame)
        .map(JObject::from)
        .and_then(|array| reflection::invoke(env, invoke.as_obj(), host.as_obj(), &[&array]));
    RESENDING.with(|resending| resending.set(false));
    match sent {
        Ok(_) => true,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!(
                "Failed to send a host call to Phoenix: {described}"
            ));
            false
        }
    }
}

fn hook_host_calls(env: &mut JNIEnv, class: &JClass) -> Result<()> {
    let bytes = env.find_class("[B")?;
    let invoke = match java::declared_method(env, class, "invoke", &[&bytes]) {
        Ok(invoke) => invoke,
        Err(jni::errors::Error::JavaException) => {
            env.exception_clear()?;
            log("GuestHost has no invoke method; host calls are not rewritten");
            return Ok(());
        }
        Err(other) => return Err(other),
    };
    env.call_method(&invoke, "setAccessible", "(Z)V", &[JValue::Bool(1)])?;
    let _ = HOST_INVOKE.set(env.new_global_ref(&invoke)?);
    java::hook(env, &invoke, host_call)?;
    log("Hooked GuestHost.invoke for host calls");
    Ok(())
}

fn dismiss_message_menu(env: &mut JNIEnv) -> Result<()> {
    let Some(activity) = activities::main(env)? else {
        return Ok(());
    };
    env.call_method(&activity, "onBackPressed", "()V", &[])?;
    Ok(())
}

fn handled(env: &mut JNIEnv, event: &[u8]) -> Result<bool> {
    let outcome = guest_event::handle(event);
    if outcome == GUEST_EVENT_CLOSE_MENU {
        java::on_main(env, dismiss_message_menu)?;
    }
    Ok(outcome != GUEST_EVENT_PASS)
}

struct EventMethod {
    enqueue: GlobalRef,
    function0: GlobalRef,
    unit: GlobalRef,
    static_dispatch: bool,
}

fn completion<'local>(env: &mut JNIEnv<'local>, method: &EventMethod) -> Result<JObject<'local>> {
    let function0 = JClass::from(env.new_local_ref(method.function0.as_obj())?);
    let unit = method.unit.clone();
    java::proxy(
        env,
        &function0,
        Arc::new(move |env, _| env.new_local_ref(unit.as_obj())),
    )
}

fn deliver_event(
    env: &mut JNIEnv,
    method: &EventMethod,
    host: &JObject,
    event: &[u8],
) -> Result<()> {
    let done = completion(env, method)?;
    let event = JObject::from(env.byte_array_from_slice(event)?);
    if method.static_dispatch {
        let zero = java::boxed_int(env, 0)?;
        reflection::invoke(
            env,
            method.enqueue.as_obj(),
            &JObject::null(),
            &[host, &event, &done, &JObject::null(), &zero],
        )?;
    } else {
        reflection::invoke(env, method.enqueue.as_obj(), host, &[&event, &done])?;
    }
    Ok(())
}

fn run_completion(env: &mut JNIEnv, done: &JObject) -> Result<()> {
    if done.is_null() {
        return Ok(());
    }
    let done = env.new_global_ref(done)?;
    post(env, move |env| {
        let class = reflection::class_of(env, done.as_obj())?;
        let invoke = reflection::method_named(env, &class, "invoke", &[])?;
        reflection::invoke(env, &invoke, done.as_obj(), &[])?;
        Ok(())
    })
}

fn guest_event_call<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject<'local>,
    method: &EventMethod,
) -> Result<JObject<'local>> {
    let event_index = i32::from(method.static_dispatch);
    let Some(event) = byte_argument(env, chain, event_index)? else {
        return java::proceed(env, chain);
    };
    let host = if method.static_dispatch {
        java::argument(env, chain, 0)?
    } else {
        java::this_object(env, chain)?
    };
    if let Some(before) = app::composer_event(&event) {
        let delivered = deliver_event(env, method, &host, &before);
        java::log_failure(env, "deliver the rewritten message text", delivered);
    }
    if !handled(env, &event)? {
        return java::proceed(env, chain);
    }
    let done = java::argument(env, chain, event_index + 1)?;
    run_completion(env, &done)?;
    Ok(JObject::null())
}

fn single<'local>(mut found: Vec<JObject<'local>>) -> Option<JObject<'local>> {
    (found.len() == 1).then(|| found.remove(0))
}

fn event_methods<'local>(
    env: &mut JNIEnv<'local>,
    class: &JClass,
    function0: &JClass,
) -> Result<(Option<JObject<'local>>, Option<JObject<'local>>)> {
    let void = reflection::primitive(env, "java/lang/Void")?;
    let int = reflection::primitive(env, "java/lang/Integer")?;
    let bytes = env.find_class("[B")?;
    let (mut legacy, mut dispatch) = (Vec::new(), Vec::new());
    for method in reflection::declared_methods(env, class)? {
        let returned = reflection::return_type(env, &method)?;
        if !reflection::same(env, &returned, &void)? {
            continue;
        }
        let parameters = reflection::parameter_types(env, &method)?;
        if parameters.len() == 2
            && reflection::same(env, &parameters[0], &bytes)?
            && reflection::same(env, &parameters[1], function0)?
        {
            legacy.push(method);
        } else if parameters.len() == 5
            && reflection::is_static(env, &method)?
            && reflection::same(env, &parameters[0], class)?
            && reflection::same(env, &parameters[1], &bytes)?
            && reflection::same(env, &parameters[2], function0)?
            && reflection::assignable(env, function0, &parameters[3])?
            && reflection::same(env, &parameters[4], &int)?
        {
            dispatch.push(method);
        }
    }
    Ok((single(legacy), single(dispatch)))
}

fn completion_result(env: &mut JNIEnv) -> Result<GlobalRef> {
    let result = env.new_object("java/lang/Object", "()V", &[])?;
    env.new_global_ref(result)
}

fn hook_events(env: &mut JNIEnv, class: &JClass) -> Result<()> {
    let function0 = java::discord_class(env, FUNCTION0, false)?
        .ok_or_else(|| reflection::missing(FUNCTION0))?;
    let (legacy, dispatch) = event_methods(env, class, &function0)?;
    let static_dispatch = legacy.is_none();
    let Some(enqueue) = legacy.or(dispatch) else {
        log("GuestHost has no event method; astral's settings rows stay inert");
        return Ok(());
    };
    let name = reflection::member_name(env, &enqueue)?;
    let method = EventMethod {
        enqueue: env.new_global_ref(&enqueue)?,
        function0: env.new_global_ref(&function0)?,
        unit: completion_result(env)?,
        static_dispatch,
    };
    java::hook(env, &enqueue, move |env, chain| {
        guest_event_call(env, chain, &method)
    })?;
    log(&format!("Hooked GuestHost.{name} for events"));
    Ok(())
}

fn guest_host_class<'local>(env: &mut JNIEnv<'local>) -> Result<JClass<'local>> {
    let names: Vec<String> = BRIDGE_PACKAGES
        .iter()
        .map(|package| format!("{package}.GuestHost"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    java::first_discord_class(env, &names, false)
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let class = guest_host_class(env)?;
    let bytes = env.find_class("[B")?;
    let int = reflection::primitive(env, "java/lang/Integer")?;
    let apply_ops = java::declared_method(env, &class, "applyOps", &[&bytes, &int])?;
    env.call_method(&apply_ops, "setAccessible", "(Z)V", &[JValue::Bool(1)])?;
    let _ = APPLY_OPS.set(env.new_global_ref(&apply_ops)?);
    java::hook(env, &apply_ops, applied_ops)?;
    let calls = hook_host_calls(env, &class);
    java::log_failure(env, "hook GuestHost host calls", calls);
    let events = hook_events(env, &class);
    java::log_failure(env, "hook GuestHost events", events);
    post_after(env, RETRY_INTERVAL_MS, retry)?;
    log("Hooked GuestHost.applyOps");
    Ok(())
}
