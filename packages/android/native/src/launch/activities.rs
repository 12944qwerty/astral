use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::JObject;

use crate::runtime::java::{self, WeakSlot};
use astral_core::app;

use crate::{
    host::host_events, interface::cutout_overlay, interface::fps_overlay,
    interface::navigation_back,
};

const MAIN_ACTIVITIES: [&str; 2] = [
    "com.discord.nativeapp.MainActivity",
    "com.discord.main.MainActivity",
];

static RESUMED: WeakSlot = WeakSlot::new();
static MAIN: WeakSlot = WeakSlot::new();

pub fn main_activity_names() -> &'static [&'static str] {
    &MAIN_ACTIVITIES
}

pub fn is_main_activity(env: &mut JNIEnv, activity: &JObject) -> Result<bool> {
    if activity.is_null() {
        return Ok(false);
    }
    let name = java::class_name(env, activity)?;
    Ok(MAIN_ACTIVITIES.contains(&name.as_str()))
}

pub fn resumed<'local>(env: &mut JNIEnv<'local>) -> Result<Option<JObject<'local>>> {
    RESUMED.get(env)
}

pub fn main<'local>(env: &mut JNIEnv<'local>) -> Result<Option<JObject<'local>>> {
    MAIN.get(env)
}

pub fn usable_main<'local>(env: &mut JNIEnv<'local>) -> Result<Option<JObject<'local>>> {
    let Some(activity) = main(env)? else {
        return Ok(None);
    };
    let finishing = env.call_method(&activity, "isFinishing", "()Z", &[])?.z()?;
    let destroyed = env.call_method(&activity, "isDestroyed", "()Z", &[])?.z()?;
    Ok((!finishing && !destroyed).then_some(activity))
}

fn on_resume(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    RESUMED.set(env, Some(activity))?;
    let is_main = is_main_activity(env, activity)?;
    if is_main {
        MAIN.set(env, Some(activity))?;
    }
    let back = navigation_back::resumed(env, activity, is_main);
    java::log_failure(env, "follow a resumed activity for system back", back);
    let cutout = cutout_overlay::resumed(env, activity);
    java::log_failure(env, "follow a resumed activity for the cutout", cutout);
    if is_main {
        let events = host_events::attach(env, activity);
        java::log_failure(env, "watch host events", events);
        app::emit_event("app.foreground");
        let fps = fps_overlay::resumed(env, activity);
        java::log_failure(env, "follow a resumed activity for the FPS overlay", fps);
    }
    Ok(())
}

fn on_pause(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let was_resumed = RESUMED.holds(env, activity)?;
    if was_resumed {
        RESUMED.set(env, None)?;
    }
    let is_main = is_main_activity(env, activity)?;
    let back = navigation_back::paused(env, was_resumed, is_main);
    java::log_failure(env, "follow a paused activity for system back", back);
    let cutout = cutout_overlay::paused(env, activity);
    java::log_failure(env, "follow a paused activity for the cutout", cutout);
    if is_main {
        app::emit_event("app.background");
    }
    Ok(())
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let activity = env.find_class("android/app/Activity")?;
    let resume = java::declared_method(env, &activity, "onResume", &[])?;
    java::hook(env, &resume, |env, chain| {
        let result = java::proceed(env, chain)?;
        let activity = java::this_object(env, chain)?;
        let followed = on_resume(env, &activity);
        java::log_failure(env, "follow a resumed activity", followed);
        Ok(result)
    })?;
    let pause = java::declared_method(env, &activity, "onPause", &[])?;
    java::hook(env, &pause, |env, chain| {
        let activity = java::this_object(env, chain)?;
        let followed = on_pause(env, &activity);
        java::log_failure(env, "follow a paused activity", followed);
        java::proceed(env, chain)
    })
}
