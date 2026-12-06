use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use astral_core::app;
use jni::JNIEnv;
use jni::JavaVM;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue, WeakRef};

use crate::bridge::log;
use crate::{exit_diagnostics, java};

const HEALTHY_LAUNCH_DELAY_MS: i64 = 30_000;
const PREDICTIVE_BACK_LEVEL: i32 = 33;
const PRIORITY_OVERLAY: i32 = 1_000_000;
const MAIN_ACTIVITIES: [&str; 2] = [
    "com.discord.nativeapp.MainActivity",
    "com.discord.main.MainActivity",
];

static ACTIVE: Mutex<Option<WeakRef>> = Mutex::new(None);
static REGISTERED: Mutex<Option<WeakRef>> = Mutex::new(None);
static PREDICTIVE_CALLBACK: OnceLock<GlobalRef> = OnceLock::new();
static HEALTHY_GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn is_main_activity(env: &mut JNIEnv, activity: &JObject) -> Result<bool> {
    if activity.is_null() {
        return Ok(false);
    }
    let name = java::class_name(env, activity)?;
    Ok(MAIN_ACTIVITIES.contains(&name.as_str()))
}

fn upgraded<'local>(
    env: &mut JNIEnv<'local>,
    slot: &Mutex<Option<WeakRef>>,
) -> Result<Option<JObject<'local>>> {
    let weak = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    match weak {
        Some(weak) => weak.upgrade_local(env),
        None => Ok(None),
    }
}

fn store(
    env: &mut JNIEnv,
    slot: &Mutex<Option<WeakRef>>,
    activity: Option<&JObject>,
) -> Result<()> {
    let weak = match activity {
        Some(activity) => env.new_weak_ref(activity)?,
        None => None,
    };
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = weak;
    Ok(())
}

fn predictive_callback<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(callback) = PREDICTIVE_CALLBACK.get() {
        return env.new_local_ref(callback.as_obj());
    }
    let interface = env.find_class("android/window/OnBackInvokedCallback")?;
    let callback = java::proxy(
        env,
        &interface,
        Arc::new(|env, _| {
            app::back();
            refresh(env)?;
            Ok(JObject::null())
        }),
    )?;
    let global = env.new_global_ref(&callback)?;
    let _ = PREDICTIVE_CALLBACK.set(global);
    Ok(callback)
}

fn dispatcher<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    env.call_method(
        activity,
        "getOnBackInvokedDispatcher",
        "()Landroid/window/OnBackInvokedDispatcher;",
        &[],
    )?
    .l()
}

fn sync_predictive_back(env: &mut JNIEnv) -> Result<()> {
    let desired = match upgraded(env, &ACTIVE)? {
        Some(activity)
            if app::page_open()
                && !env.call_method(&activity, "isFinishing", "()Z", &[])?.z()? =>
        {
            Some(activity)
        }
        _ => None,
    };
    let previous = upgraded(env, &REGISTERED)?;
    let same = match (&desired, &previous) {
        (Some(desired), Some(previous)) => env.is_same_object(desired, previous)?,
        (None, None) => true,
        _ => false,
    };
    if same {
        return Ok(());
    }
    let callback = predictive_callback(env)?;
    if let Some(previous) = &previous {
        let dispatcher = dispatcher(env, previous)?;
        env.call_method(
            &dispatcher,
            "unregisterOnBackInvokedCallback",
            "(Landroid/window/OnBackInvokedCallback;)V",
            &[JValue::Object(&callback)],
        )?;
    }
    store(env, &REGISTERED, desired.as_ref())?;
    if let Some(desired) = &desired {
        let dispatcher = dispatcher(env, desired)?;
        env.call_method(
            &dispatcher,
            "registerOnBackInvokedCallback",
            "(ILandroid/window/OnBackInvokedCallback;)V",
            &[JValue::Int(PRIORITY_OVERLAY), JValue::Object(&callback)],
        )?;
    }
    Ok(())
}

pub fn refresh(env: &mut JNIEnv) -> Result<()> {
    if java::sdk_level(env)? < PREDICTIVE_BACK_LEVEL {
        return Ok(());
    }
    java::on_main(env, sync_predictive_back)
}

pub fn refresh_from(vm: &JavaVM) {
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let refreshed = refresh(&mut env);
    java::log_failure(&mut env, "refresh predictive back", refreshed);
}

fn schedule_healthy_launch(env: &mut JNIEnv) -> Result<()> {
    let generation = HEALTHY_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    java::on_main_after(env, HEALTHY_LAUNCH_DELAY_MS, move |env| {
        if HEALTHY_GENERATION.load(Ordering::Relaxed) == generation
            && upgraded(env, &ACTIVE)?.is_some()
        {
            app::mark_ready();
        }
        Ok(())
    })
}

fn resumed(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    store(env, &ACTIVE, Some(activity))?;
    refresh(env)?;
    if !is_main_activity(env, activity)? {
        return Ok(());
    }
    let recorded = exit_diagnostics::record(env, activity);
    java::log_failure(env, "read Discord's exit history", recorded);
    app::mark_visible();
    schedule_healthy_launch(env)
}

fn paused(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if let Some(active) = upgraded(env, &ACTIVE)?
        && env.is_same_object(&active, activity)?
    {
        store(env, &ACTIVE, None)?;
        refresh(env)?;
    }
    if is_main_activity(env, activity)? {
        HEALTHY_GENERATION.fetch_add(1, Ordering::Relaxed);
        app::mark_hidden();
    }
    Ok(())
}

fn hook_back_presses(env: &mut JNIEnv) -> Result<()> {
    let main = java::first_discord_class(env, &MAIN_ACTIVITIES, false)?;
    let mut current = JObject::from(main);
    while !current.is_null() {
        let class = jni::objects::JClass::from(current);
        for (_, method) in java::declared_methods_named(env, &class, &["onBackPressed"])? {
            let parameters = env
                .call_method(&method, "getParameterCount", "()I", &[])?
                .i()?;
            if parameters == 0 {
                java::hook(env, &method, |env, chain| {
                    if app::back() {
                        Ok(JObject::null())
                    } else {
                        java::proceed(env, chain)
                    }
                })?;
            }
        }
        current = env
            .call_method(&class, "getSuperclass", "()Ljava/lang/Class;", &[])?
            .l()?;
    }
    Ok(())
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let activity = env.find_class("android/app/Activity")?;
    let resume = java::declared_method(env, &activity, "onResume", &[])?;
    java::hook(env, &resume, |env, chain| {
        let result = java::proceed(env, chain)?;
        let activity = java::this_object(env, chain)?;
        let handled = resumed(env, &activity);
        java::log_failure(env, "follow a resumed activity", handled);
        Ok(result)
    })?;
    let pause = java::declared_method(env, &activity, "onPause", &[])?;
    java::hook(env, &pause, |env, chain| {
        let activity = java::this_object(env, chain)?;
        let handled = paused(env, &activity);
        java::log_failure(env, "follow a paused activity", handled);
        java::proceed(env, chain)
    })?;
    if let Err(error) = hook_back_presses(env) {
        let described = java::describe_failure(env, &error);
        log(&format!(
            "Failed to hook Discord's back presses: {described}"
        ));
    }
    Ok(())
}
