use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::bridge::log;
use crate::{interface::screen_geometry, runtime::java};

const SCREEN_SETTLE_MS: i64 = 800;
const TRIM_MEMORY_RUNNING_LOW: i32 = 10;
const TRIM_MEMORY_RUNNING_CRITICAL: i32 = 15;
const ANDROID_U: i32 = 34;
const UNKNOWN: i8 = -1;

static INSTALLED: AtomicBool = AtomicBool::new(false);
static ONLINE: AtomicI8 = AtomicI8::new(UNKNOWN);
static SCREEN_GENERATION: AtomicU64 = AtomicU64::new(0);
static WATCHED: OnceLock<GlobalRef> = OnceLock::new();

fn watched<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(watched) = WATCHED.get() {
        return env.new_local_ref(watched.as_obj());
    }
    let map = env.new_object("java/util/WeakHashMap", "()V", &[])?;
    let global = env.new_global_ref(&map)?;
    let _ = WATCHED.set(global);
    Ok(map)
}

fn first_time(env: &mut JNIEnv, object: &JObject) -> Result<bool> {
    let map = watched(env)?;
    let marker = java::boxed_bool(env, true)?;
    let previous = env
        .call_method(
            &map,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[JValue::Object(object), JValue::Object(&marker)],
        )?
        .l()?;
    Ok(previous.is_null())
}

fn watch_memory(env: &mut JNIEnv, context: &JObject) -> Result<()> {
    let interface = env.find_class("android/content/ComponentCallbacks2")?;
    let callbacks = java::proxy(
        env,
        &interface,
        Arc::new(|env, invocation| {
            match invocation.method.as_str() {
                "onLowMemory" => app::emit_event("app.memory_warning"),
                "onTrimMemory" => {
                    let level = java::element(env, &invocation.arguments, 0)?;
                    let level = env.call_method(&level, "intValue", "()I", &[])?.i()?;
                    if level == TRIM_MEMORY_RUNNING_LOW || level == TRIM_MEMORY_RUNNING_CRITICAL {
                        app::emit_event("app.memory_warning");
                    }
                }
                _ => {}
            }
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        context,
        "registerComponentCallbacks",
        "(Landroid/content/ComponentCallbacks;)V",
        &[JValue::Object(&callbacks)],
    )?;
    Ok(())
}

fn network_changed(online: bool) {
    let previous = ONLINE.swap(i8::from(online), Ordering::Relaxed);
    if previous != UNKNOWN && previous != i8::from(online) {
        app::emit_event(if online {
            "network.online"
        } else {
            "network.offline"
        });
    }
}

fn watch_network(env: &mut JNIEnv, context: &JObject) -> Result<()> {
    let class = java::framework_class(env, "android/net/ConnectivityManager")?;
    let manager = env
        .call_method(
            context,
            "getSystemService",
            "(Ljava/lang/Class;)Ljava/lang/Object;",
            &[JValue::Object(&class)],
        )?
        .l()?;
    if manager.is_null() {
        return Ok(());
    }
    let callback = java::shim(
        env,
        "app.astral.android.NativeNetworkCallback",
        Arc::new(|_, invocation| {
            match invocation.method.as_str() {
                "onAvailable" => network_changed(true),
                "onLost" => network_changed(false),
                _ => {}
            }
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        &manager,
        "registerDefaultNetworkCallback",
        "(Landroid/net/ConnectivityManager$NetworkCallback;)V",
        &[JValue::Object(&callback)],
    )?;
    Ok(())
}

fn layout_size(
    env: &mut JNIEnv,
    arguments: &jni::objects::JObjectArray,
    first: i32,
) -> Result<(i32, i32)> {
    let mut edges = [0; 4];
    for (offset, edge) in edges.iter_mut().enumerate() {
        let value = java::element(env, arguments, first + offset as i32)?;
        *edge = env.call_method(&value, "intValue", "()I", &[])?.i()?;
    }
    Ok((edges[2] - edges[0], edges[3] - edges[1]))
}

fn watch_screen(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let decor = screen_geometry::decor_view(env, activity)?;
    if !first_time(env, &decor)? {
        return Ok(());
    }
    let interface = env.find_class("android/view/View$OnLayoutChangeListener")?;
    let listener = java::proxy(
        env,
        &interface,
        Arc::new(|env, invocation| {
            let (width, height) = layout_size(env, &invocation.arguments, 1)?;
            let (old_width, old_height) = layout_size(env, &invocation.arguments, 5)?;
            if old_width == 0 || old_height == 0 || (width == old_width && height == old_height) {
                return Ok(JObject::null());
            }
            let generation = SCREEN_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
            java::on_main_after(env, SCREEN_SETTLE_MS, move |_| {
                if SCREEN_GENERATION.load(Ordering::Relaxed) == generation {
                    app::emit_event("screen.change");
                }
                Ok(())
            })?;
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        &decor,
        "addOnLayoutChangeListener",
        "(Landroid/view/View$OnLayoutChangeListener;)V",
        &[JValue::Object(&listener)],
    )?;
    Ok(())
}

fn watch_screenshots(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if java::sdk_level(env)? < ANDROID_U || !first_time(env, activity)? {
        return Ok(());
    }
    let interface = env.find_class("android/app/Activity$ScreenCaptureCallback")?;
    let callback = java::proxy(
        env,
        &interface,
        Arc::new(|_, _| {
            app::emit_event("app.screenshot");
            Ok(JObject::null())
        }),
    )?;
    let executor = env
        .call_method(
            activity,
            "getMainExecutor",
            "()Ljava/util/concurrent/Executor;",
            &[],
        )?
        .l()?;
    let registered = env.call_method(
        activity,
        "registerScreenCaptureCallback",
        "(Ljava/util/concurrent/Executor;Landroid/app/Activity$ScreenCaptureCallback;)V",
        &[JValue::Object(&executor), JValue::Object(&callback)],
    );
    if let Err(error) = registered {
        let described = java::describe_failure(env, &error);
        log(&format!(
            "Screenshot events need DETECT_SCREEN_CAPTURE: {described}"
        ));
    }
    Ok(())
}

pub fn attach(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let screenshots = watch_screenshots(env, activity);
    java::log_failure(env, "watch screenshots", screenshots);
    let screen = watch_screen(env, activity);
    java::log_failure(env, "watch screen changes", screen);
    if INSTALLED.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let context = env
        .call_method(
            activity,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )?
        .l()?;
    let memory = watch_memory(env, &context);
    java::log_failure(env, "watch memory warnings", memory);
    let network = watch_network(env, &context);
    java::log_failure(env, "watch network changes", network);
    Ok(())
}
