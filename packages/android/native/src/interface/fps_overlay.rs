use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::java::{self, WeakSlot};
use crate::{interface::screen_geometry, launch::activities};

const SAMPLE_NANOS: i64 = 500_000_000;
const NANOS_PER_SECOND: f64 = 1_000_000_000.0;
const WHITE: i32 = -1;
const COMPLEX_UNIT_SP: i32 = 2;
const COMPLEX_UNIT_DIP: i32 = 1;
const BOLD: i32 = 1;
const GRAVITY_CENTER: i32 = 17;
const GRAVITY_TOP_END: i32 = 48 | 8_388_613;
const WRAP_CONTENT: i32 = -2;
const BACKGROUND: i32 = 153 << 24;

static WANTED: AtomicBool = AtomicBool::new(false);
static LABEL: WeakSlot = WeakSlot::new();
static FRAMES: AtomicI64 = AtomicI64::new(0);
static SAMPLE_START: AtomicI64 = AtomicI64::new(0);
static FRAME_CALLBACK: OnceLock<GlobalRef> = OnceLock::new();

fn choreographer<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/view/Choreographer",
        "getInstance",
        "()Landroid/view/Choreographer;",
        &[],
    )?
    .l()
}

fn count_frame(env: &mut JNIEnv, frame_time: i64) -> Result<()> {
    let Some(label) = LABEL.get(env)? else {
        return Ok(());
    };
    if SAMPLE_START.load(Ordering::Relaxed) == 0 {
        SAMPLE_START.store(frame_time, Ordering::Relaxed);
    }
    let frames = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    let elapsed = frame_time - SAMPLE_START.load(Ordering::Relaxed);
    if elapsed >= SAMPLE_NANOS {
        let text = env.new_string(format!(
            "{:.0} FPS",
            frames as f64 * NANOS_PER_SECOND / elapsed as f64
        ))?;
        env.call_method(
            &label,
            "setText",
            "(Ljava/lang/CharSequence;)V",
            &[JValue::Object(&text)],
        )?;
        FRAMES.store(0, Ordering::Relaxed);
        SAMPLE_START.store(frame_time, Ordering::Relaxed);
    }
    post_frame(env)
}

fn frame_callback<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(callback) = FRAME_CALLBACK.get() {
        return env.new_local_ref(callback.as_obj());
    }
    let interface = env.find_class("android/view/Choreographer$FrameCallback")?;
    let callback = java::proxy(
        env,
        &interface,
        Arc::new(|env, invocation| {
            let time = java::element(env, &invocation.arguments, 0)?;
            let time = env.call_method(&time, "longValue", "()J", &[])?.j()?;
            count_frame(env, time)?;
            Ok(JObject::null())
        }),
    )?;
    let global = env.new_global_ref(&callback)?;
    let _ = FRAME_CALLBACK.set(global);
    Ok(callback)
}

fn post_frame(env: &mut JNIEnv) -> Result<()> {
    let choreographer = choreographer(env)?;
    let callback = frame_callback(env)?;
    env.call_method(
        &choreographer,
        "postFrameCallback",
        "(Landroid/view/Choreographer$FrameCallback;)V",
        &[JValue::Object(&callback)],
    )?;
    Ok(())
}

fn dp(env: &mut JNIEnv, context: &JObject, value: f32) -> Result<i32> {
    let resources = env
        .call_method(
            context,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let metrics = env
        .call_method(
            &resources,
            "getDisplayMetrics",
            "()Landroid/util/DisplayMetrics;",
            &[],
        )?
        .l()?;
    let pixels = env
        .call_static_method(
            "android/util/TypedValue",
            "applyDimension",
            "(IFLandroid/util/DisplayMetrics;)F",
            &[
                JValue::Int(COMPLEX_UNIT_DIP),
                JValue::Float(value),
                JValue::Object(&metrics),
            ],
        )?
        .f()?;
    Ok(pixels as i32)
}

fn status_bar_height(env: &mut JNIEnv, activity: &JObject, decor: &JObject) -> Result<i32> {
    let insets = env
        .call_method(
            decor,
            "getRootWindowInsets",
            "()Landroid/view/WindowInsets;",
            &[],
        )?
        .l()?;
    if insets.is_null() {
        return dp(env, activity, 24.0);
    }
    let bars = env
        .call_static_method("android/view/WindowInsets$Type", "statusBars", "()I", &[])?
        .i()?;
    let edges = env
        .call_method(
            &insets,
            "getInsets",
            "(I)Landroid/graphics/Insets;",
            &[JValue::Int(bars)],
        )?
        .l()?;
    env.get_field(&edges, "top", "I")?.i()
}

fn label<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    let view = env.new_object(
        "android/widget/TextView",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let text = env.new_string("-- FPS")?;
    env.call_method(
        &view,
        "setText",
        "(Ljava/lang/CharSequence;)V",
        &[JValue::Object(&text)],
    )?;
    env.call_method(&view, "setTextColor", "(I)V", &[JValue::Int(WHITE)])?;
    env.call_method(
        &view,
        "setTextSize",
        "(IF)V",
        &[JValue::Int(COMPLEX_UNIT_SP), JValue::Float(12.0)],
    )?;
    let monospace = env
        .get_static_field(
            "android/graphics/Typeface",
            "MONOSPACE",
            "Landroid/graphics/Typeface;",
        )?
        .l()?;
    let typeface = env
        .call_static_method(
            "android/graphics/Typeface",
            "create",
            "(Landroid/graphics/Typeface;I)Landroid/graphics/Typeface;",
            &[JValue::Object(&monospace), JValue::Int(BOLD)],
        )?
        .l()?;
    env.call_method(
        &view,
        "setTypeface",
        "(Landroid/graphics/Typeface;)V",
        &[JValue::Object(&typeface)],
    )?;
    env.call_method(&view, "setGravity", "(I)V", &[JValue::Int(GRAVITY_CENTER)])?;
    let (horizontal, vertical) = (dp(env, activity, 6.0)?, dp(env, activity, 2.0)?);
    env.call_method(
        &view,
        "setPadding",
        "(IIII)V",
        &[
            JValue::Int(horizontal),
            JValue::Int(vertical),
            JValue::Int(horizontal),
            JValue::Int(vertical),
        ],
    )?;
    let background = env.new_object("android/graphics/drawable/GradientDrawable", "()V", &[])?;
    env.call_method(&background, "setColor", "(I)V", &[JValue::Int(BACKGROUND)])?;
    env.call_method(
        &background,
        "setCornerRadius",
        "(F)V",
        &[JValue::Float(horizontal as f32)],
    )?;
    env.call_method(
        &view,
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&background)],
    )?;
    env.call_method(&view, "setClickable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(&view, "setFocusable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(&view, "setElevation", "(F)V", &[JValue::Float(f32::MAX)])?;
    Ok(view)
}

fn detach(env: &mut JNIEnv) -> Result<()> {
    let choreographer = choreographer(env)?;
    let callback = frame_callback(env)?;
    env.call_method(
        &choreographer,
        "removeFrameCallback",
        "(Landroid/view/Choreographer$FrameCallback;)V",
        &[JValue::Object(&callback)],
    )?;
    if let Some(view) = LABEL.get(env)? {
        let parent = env
            .call_method(&view, "getParent", "()Landroid/view/ViewParent;", &[])?
            .l()?;
        if !parent.is_null() {
            env.call_method(
                &parent,
                "removeView",
                "(Landroid/view/View;)V",
                &[JValue::Object(&view)],
            )?;
        }
    }
    LABEL.set(env, None)
}

fn attach(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if !WANTED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let decor = screen_geometry::decor_view(env, activity)?;
    if let Some(existing) = LABEL.get(env)? {
        let parent = env
            .call_method(&existing, "getParent", "()Landroid/view/ViewParent;", &[])?
            .l()?;
        if env.is_same_object(&parent, &decor)? {
            return Ok(());
        }
    }
    detach(env)?;
    let view = label(env, activity)?;
    let params = env.new_object(
        "android/widget/FrameLayout$LayoutParams",
        "(III)V",
        &[
            JValue::Int(WRAP_CONTENT),
            JValue::Int(WRAP_CONTENT),
            JValue::Int(GRAVITY_TOP_END),
        ],
    )?;
    let top = status_bar_height(env, activity, &decor)? + dp(env, activity, 4.0)?;
    env.set_field(&params, "topMargin", "I", JValue::Int(top))?;
    let right = dp(env, activity, 8.0)?;
    env.set_field(&params, "rightMargin", "I", JValue::Int(right))?;
    env.call_method(
        &decor,
        "addView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(&view), JValue::Object(&params)],
    )?;
    LABEL.set(env, Some(&view))?;
    FRAMES.store(0, Ordering::Relaxed);
    SAMPLE_START.store(0, Ordering::Relaxed);
    post_frame(env)
}

pub fn resumed(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if !WANTED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let activity = env.new_global_ref(activity)?;
    java::on_main(env, move |env| attach(env, activity.as_obj()))
}

pub fn show(env: &mut JNIEnv, on: bool) -> Result<bool> {
    WANTED.store(on, Ordering::Relaxed);
    let activity = activities::main(env)?
        .map(|activity| env.new_global_ref(activity))
        .transpose()?;
    java::on_main(env, move |env| match (on, activity) {
        (true, Some(activity)) => attach(env, activity.as_obj()),
        _ => detach(env),
    })?;
    Ok(true)
}
