use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use astral_core::app;
use jni::JNIEnv;
use jni::JavaVM;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::java::WeakSlot;
use crate::{launch::activities, launch::exit_diagnostics, runtime::java};

const HEALTHY_LAUNCH_DELAY_MS: i64 = 30_000;
const PREDICTIVE_BACK_LEVEL: i32 = 33;
const PRIORITY_OVERLAY: i32 = 1_000_000;

static REGISTERED: WeakSlot = WeakSlot::new();
static PREDICTIVE_CALLBACK: OnceLock<GlobalRef> = OnceLock::new();
static HEALTHY_GENERATION: AtomicU64 = AtomicU64::new(0);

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
    let desired = match activities::resumed(env)? {
        Some(activity)
            if app::page_open()
                && !env.call_method(&activity, "isFinishing", "()Z", &[])?.z()? =>
        {
            Some(activity)
        }
        _ => None,
    };
    let previous = REGISTERED.get(env)?;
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
    REGISTERED.set(env, desired.as_ref())?;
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
            && activities::resumed(env)?.is_some()
        {
            app::mark_ready();
        }
        Ok(())
    })
}

pub fn resumed(env: &mut JNIEnv, activity: &JObject, is_main: bool) -> Result<()> {
    refresh(env)?;
    if !is_main {
        return Ok(());
    }
    let recorded = exit_diagnostics::record(env, activity);
    java::log_failure(env, "read Discord's exit history", recorded);
    app::mark_visible();
    schedule_healthy_launch(env)
}

pub fn paused(env: &mut JNIEnv, was_resumed: bool, is_main: bool) -> Result<()> {
    if was_resumed {
        refresh(env)?;
    }
    if is_main {
        HEALTHY_GENERATION.fetch_add(1, Ordering::Relaxed);
        app::mark_hidden();
    }
    Ok(())
}

fn hook_back_presses(env: &mut JNIEnv) -> Result<()> {
    let main = java::first_discord_class(env, activities::main_activity_names(), false)?;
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
    hook_back_presses(env)
}
