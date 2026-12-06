use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::bridge::log;
use crate::runtime::java::{self, WeakSlot};
use crate::{interface::screen_geometry, launch::activities};

const MAX_RATIO: f64 = 2.39;
const DEFAULT_RATIO: (i32, i32) = (16, 9);
const MIN_IMAGE_SHARE: f64 = 0.2;
const CONTENT_ID: i32 = 0x0102_0002;
const VISIBLE: i32 = 0;
const ENTER_TIMEOUT: Duration = Duration::from_secs(2);

static OURS: AtomicBool = AtomicBool::new(false);
static ZOOMED: WeakSlot = WeakSlot::new();
static ZOOM_LISTENER: Mutex<Option<GlobalRef>> = Mutex::new(None);

struct Found {
    view: GlobalRef,
    width: i32,
    height: i32,
}

fn int_call(env: &mut JNIEnv, view: &JObject, name: &str) -> Result<i32> {
    env.call_method(view, name, "()I", &[])?.i()
}

fn largest(env: &mut JNIEnv, root: &JObject, kinds: &[&'static str]) -> Result<Option<Found>> {
    let classes = kinds
        .iter()
        .map(|kind| java::framework_class(env, kind))
        .collect::<Result<Vec<_>>>()?;
    let group = java::framework_class(env, "android/view/ViewGroup")?;
    let mut best: Option<Found> = None;
    let mut pending = VecDeque::from([env.new_local_ref(root)?]);
    while let Some(view) = pending.pop_front() {
        if int_call(env, &view, "getVisibility")? == VISIBLE {
            let mut matches = false;
            for class in &classes {
                matches |= env.is_instance_of(&view, class)?;
            }
            let (width, height) = (
                int_call(env, &view, "getWidth")?,
                int_call(env, &view, "getHeight")?,
            );
            if matches
                && width > 0
                && height > 0
                && best
                    .as_ref()
                    .is_none_or(|found| width * height > found.width * found.height)
            {
                best = Some(Found {
                    view: env.new_global_ref(&view)?,
                    width,
                    height,
                });
            }
            if env.is_instance_of(&view, &group)? {
                for index in 0..int_call(env, &view, "getChildCount")? {
                    let child = env
                        .call_method(
                            &view,
                            "getChildAt",
                            "(I)Landroid/view/View;",
                            &[JValue::Int(index)],
                        )?
                        .l()?;
                    if !child.is_null() {
                        pending.push_back(child);
                    }
                }
            }
        }
        env.delete_local_ref(view)?;
    }
    Ok(best)
}

fn largest_video(env: &mut JNIEnv, root: &JObject) -> Result<Option<Found>> {
    largest(
        env,
        root,
        &["android/view/TextureView", "android/view/SurfaceView"],
    )
}

fn largest_image(env: &mut JNIEnv, root: &JObject) -> Result<Option<Found>> {
    let Some(found) = largest(env, root, &["android/widget/ImageView"])? else {
        return Ok(None);
    };
    let area =
        f64::from(int_call(env, root, "getWidth")?) * f64::from(int_call(env, root, "getHeight")?);
    let share = f64::from(found.width) * f64::from(found.height) / area.max(1.0);
    Ok((share >= MIN_IMAGE_SHARE).then_some(found))
}

fn content<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    env.call_method(
        activity,
        "findViewById",
        "(I)Landroid/view/View;",
        &[JValue::Int(CONTENT_ID)],
    )?
    .l()
}

fn set_float(env: &mut JNIEnv, view: &JObject, name: &str, value: f32) -> Result<()> {
    env.call_method(view, name, "(F)V", &[JValue::Float(value)])?;
    Ok(())
}

fn fit(env: &mut JNIEnv, root: &JObject) -> Result<()> {
    let target = match largest_video(env, root)? {
        Some(found) => found,
        None => match largest_image(env, root)? {
            Some(found) => found,
            None => return Ok(()),
        },
    };
    let (root_width, root_height) = (
        int_call(env, root, "getWidth")?,
        int_call(env, root, "getHeight")?,
    );
    if target.width <= 0 || root_width <= 0 {
        return Ok(());
    }
    let (mut left, mut top) = (0.0f32, 0.0f32);
    let mut view = env.new_local_ref(target.view.as_obj())?;
    let view_class = java::framework_class(env, "android/view/View")?;
    while !env.is_same_object(&view, root)? {
        left += (int_call(env, &view, "getLeft")? - int_call(env, &view, "getScrollX")?) as f32
            + env.call_method(&view, "getTranslationX", "()F", &[])?.f()?;
        top += (int_call(env, &view, "getTop")? - int_call(env, &view, "getScrollY")?) as f32
            + env.call_method(&view, "getTranslationY", "()F", &[])?.f()?;
        let parent = env
            .call_method(&view, "getParent", "()Landroid/view/ViewParent;", &[])?
            .l()?;
        if parent.is_null() || !env.is_instance_of(&parent, &view_class)? {
            return Ok(());
        }
        view = parent;
    }
    let scale =
        (root_width as f32 / target.width as f32).min(root_height as f32 / target.height as f32);
    set_float(env, root, "setPivotX", 0.0)?;
    set_float(env, root, "setPivotY", 0.0)?;
    set_float(env, root, "setScaleX", scale)?;
    set_float(env, root, "setScaleY", scale)?;
    set_float(
        env,
        root,
        "setTranslationX",
        -left * scale + (root_width as f32 - target.width as f32 * scale) / 2.0,
    )?;
    set_float(
        env,
        root,
        "setTranslationY",
        -top * scale + (root_height as f32 - target.height as f32 * scale) / 2.0,
    )
}

fn clear_zoom(env: &mut JNIEnv) -> Result<()> {
    let listener = ZOOM_LISTENER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(activity) = ZOOMED.get(env)? {
        let root = content(env, &activity)?;
        if !root.is_null() {
            if let Some(listener) = listener {
                let observer = env
                    .call_method(
                        &root,
                        "getViewTreeObserver",
                        "()Landroid/view/ViewTreeObserver;",
                        &[],
                    )?
                    .l()?;
                env.call_method(
                    &observer,
                    "removeOnGlobalLayoutListener",
                    "(Landroid/view/ViewTreeObserver$OnGlobalLayoutListener;)V",
                    &[JValue::Object(listener.as_obj())],
                )?;
            }
            set_float(env, &root, "setScaleX", 1.0)?;
            set_float(env, &root, "setScaleY", 1.0)?;
            set_float(env, &root, "setTranslationX", 0.0)?;
            set_float(env, &root, "setTranslationY", 0.0)?;
        }
    }
    ZOOMED.set(env, None)
}

fn zoom_to_video(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    clear_zoom(env)?;
    let root = content(env, activity)?;
    if root.is_null() {
        return Ok(());
    }
    let watched = env.new_global_ref(&root)?;
    let interface = env.find_class("android/view/ViewTreeObserver$OnGlobalLayoutListener")?;
    let listener = java::proxy(
        env,
        &interface,
        Arc::new(move |env, _| {
            fit(env, watched.as_obj())?;
            Ok(JObject::null())
        }),
    )?;
    let observer = env
        .call_method(
            &root,
            "getViewTreeObserver",
            "()Landroid/view/ViewTreeObserver;",
            &[],
        )?
        .l()?;
    env.call_method(
        &observer,
        "addOnGlobalLayoutListener",
        "(Landroid/view/ViewTreeObserver$OnGlobalLayoutListener;)V",
        &[JValue::Object(&listener)],
    )?;
    ZOOMED.set(env, Some(activity))?;
    *ZOOM_LISTENER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(env.new_global_ref(&listener)?);
    fit(env, &root)
}

fn mode_changed<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObject<'local>> {
    if !OURS.load(Ordering::Relaxed) {
        return java::proceed(env, chain);
    }
    let activity = java::this_object(env, chain)?;
    let entering = java::argument(env, chain, 0)?;
    let entering = !entering.is_null()
        && env
            .call_method(&entering, "booleanValue", "()Z", &[])?
            .z()?;
    if entering {
        zoom_to_video(env, &activity)?;
        app::emit_event("picture_in_picture.start");
    } else {
        OURS.store(false, Ordering::Relaxed);
        clear_zoom(env)?;
        app::emit_event("picture_in_picture.stop");
    }
    Ok(JObject::null())
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let activity = java::first_discord_class(env, activities::main_activity_names(), false)?;
    for (_, method) in
        java::declared_methods_named(env, &activity, &["onPictureInPictureModeChanged"])?
    {
        java::hook(env, &method, mode_changed)?;
    }
    Ok(())
}

fn clamped<'local>(env: &mut JNIEnv<'local>, width: i32, height: i32) -> Result<JObject<'local>> {
    let ratio = (f64::from(width) / f64::from(height.max(1))).clamp(1.0 / MAX_RATIO, MAX_RATIO);
    env.new_object(
        "android/util/Rational",
        "(II)V",
        &[JValue::Int((ratio * 1000.0) as i32), JValue::Int(1000)],
    )
}

fn enter_now(env: &mut JNIEnv, activity: &JObject, width: i64, height: i64) -> Result<bool> {
    let decor = screen_geometry::decor_view(env, activity)?;
    let video = largest_video(env, &decor)?;
    let ratio = match (&video, width > 0 && height > 0) {
        (_, true) => (
            i32::try_from(width).unwrap_or(i32::MAX),
            i32::try_from(height).unwrap_or(i32::MAX),
        ),
        (Some(found), false) => (found.width, found.height),
        (None, false) => DEFAULT_RATIO,
    };
    let builder = env.new_object("android/app/PictureInPictureParams$Builder", "()V", &[])?;
    let rational = clamped(env, ratio.0, ratio.1)?;
    env.call_method(
        &builder,
        "setAspectRatio",
        "(Landroid/util/Rational;)Landroid/app/PictureInPictureParams$Builder;",
        &[JValue::Object(&rational)],
    )?;
    if let Some(found) = &video {
        let bounds = env.new_object("android/graphics/Rect", "()V", &[])?;
        if env
            .call_method(
                found.view.as_obj(),
                "getGlobalVisibleRect",
                "(Landroid/graphics/Rect;)Z",
                &[JValue::Object(&bounds)],
            )?
            .z()?
        {
            env.call_method(
                &builder,
                "setSourceRectHint",
                "(Landroid/graphics/Rect;)Landroid/app/PictureInPictureParams$Builder;",
                &[JValue::Object(&bounds)],
            )?;
        }
    }
    let params = env
        .call_method(
            &builder,
            "build",
            "()Landroid/app/PictureInPictureParams;",
            &[],
        )?
        .l()?;
    OURS.store(true, Ordering::Relaxed);
    let entered = env.call_method(
        activity,
        "enterPictureInPictureMode",
        "(Landroid/app/PictureInPictureParams;)Z",
        &[JValue::Object(&params)],
    );
    match entered.and_then(|value| value.z()) {
        Ok(entered) => {
            if !entered {
                OURS.store(false, Ordering::Relaxed);
            }
            Ok(entered)
        }
        Err(error) => {
            OURS.store(false, Ordering::Relaxed);
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to enter picture in picture: {described}"));
            Ok(false)
        }
    }
}

pub fn enter(env: &mut JNIEnv, width: i64, height: i64) -> Result<bool> {
    let Some(activity) = activities::main(env)? else {
        return Ok(false);
    };
    let activity = env.new_global_ref(activity)?;
    Ok(java::on_main_sync(env, ENTER_TIMEOUT, move |env| {
        enter_now(env, activity.as_obj(), width, height)
    })?
    .unwrap_or(false))
}
