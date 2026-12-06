use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::bridge::log;
use crate::java::{self, WeakSlot};
use crate::{activities, screen_geometry};

const REVEAL_DELAY_MS: i64 = 1000;
const REVEAL_MS: i64 = 200;
const SETTLE_MS: i64 = 800;
const ANDROID_P: i32 = 28;
const ANDROID_S: i32 = 31;
const BLACK: i32 = 0xff00_0000_u32 as i32;
const TYPE_APPLICATION_PANEL: i32 = 1000;
const PANEL_FLAGS: i32 = 8 | 16 | 256 | 512;
const TRANSLUCENT: i32 = -3;
const GRAVITY_TOP_START: i32 = 48 | 8_388_611;
const GRAVITY_CENTER: i32 = 17;
const SHORT_EDGES: i32 = 1;
const IMPORTANT_FOR_ACCESSIBILITY_NO: i32 = 2;
const VISIBLE: i32 = 0;
const GONE: i32 = 8;

type Rect = (i32, i32, i32, i32);

struct Overlay {
    view: GlobalRef,
    manager: GlobalRef,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static OWNER: WeakSlot = WeakSlot::new();
static OVERLAY: Mutex<Option<Overlay>> = Mutex::new(None);
static SHOWN_RECT: Mutex<Option<Rect>> = Mutex::new(None);
static SETTLE_GENERATION: AtomicU64 = AtomicU64::new(0);
static WATCHED_DECORS: OnceLock<GlobalRef> = OnceLock::new();
static LOGO: OnceLock<PathBuf> = OnceLock::new();

pub fn set_logo(resources: &str) {
    let _ = LOGO.set(PathBuf::from(resources).join("assets/logo.svg"));
}

fn shown_rect() -> Option<Rect> {
    *SHOWN_RECT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn set_shown_rect(rect: Option<Rect>) {
    *SHOWN_RECT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = rect;
}

fn edges_rect(env: &mut JNIEnv, rect: &JObject) -> Result<Rect> {
    let edges = screen_geometry::rect_edges(env, rect)?;
    Ok((
        edges.left,
        edges.top,
        edges.right - edges.left,
        edges.bottom - edges.top,
    ))
}

fn cutout_path_rect(env: &mut JNIEnv, cutout: &JObject) -> Result<Option<Rect>> {
    if java::sdk_level(env)? < ANDROID_S {
        return Ok(None);
    }
    let path = env
        .call_method(cutout, "getCutoutPath", "()Landroid/graphics/Path;", &[])?
        .l()?;
    if path.is_null() {
        return Ok(None);
    }
    let bounds = env.new_object("android/graphics/RectF", "()V", &[])?;
    env.call_method(
        &path,
        "computeBounds",
        "(Landroid/graphics/RectF;Z)V",
        &[JValue::Object(&bounds), JValue::Bool(1)],
    )?;
    let shape = env.new_object("android/graphics/Rect", "()V", &[])?;
    env.call_method(
        &bounds,
        "roundOut",
        "(Landroid/graphics/Rect;)V",
        &[JValue::Object(&shape)],
    )?;
    let rect = edges_rect(env, &shape)?;
    Ok((rect.2 > 0 && rect.3 > 0).then_some(rect))
}

fn cutout_rect(env: &mut JNIEnv, decor: &JObject) -> Result<Option<Rect>> {
    if java::sdk_level(env)? < ANDROID_P {
        return Ok(None);
    }
    let insets = env
        .call_method(
            decor,
            "getRootWindowInsets",
            "()Landroid/view/WindowInsets;",
            &[],
        )?
        .l()?;
    if insets.is_null() {
        return Ok(None);
    }
    let cutout = env
        .call_method(
            &insets,
            "getDisplayCutout",
            "()Landroid/view/DisplayCutout;",
            &[],
        )?
        .l()?;
    if cutout.is_null() {
        return Ok(None);
    }
    if let Some(rect) = cutout_path_rect(env, &cutout)? {
        return Ok(Some(rect));
    }
    Ok(screen_geometry::cutout_regions(env, &insets)?
        .into_iter()
        .map(|edges| {
            (
                edges.left,
                edges.top,
                edges.right - edges.left,
                edges.bottom - edges.top,
            )
        })
        .find(|rect| rect.2 > 0 && rect.3 > 0))
}

fn watched_decors<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(decors) = WATCHED_DECORS.get() {
        return env.new_local_ref(decors.as_obj());
    }
    let decors = env.new_object("java/util/WeakHashMap", "()V", &[])?;
    let global = env.new_global_ref(&decors)?;
    let _ = WATCHED_DECORS.set(global);
    Ok(decors)
}

fn watch_cutout(env: &mut JNIEnv, activity: &JObject, decor: &JObject) -> Result<()> {
    let decors = watched_decors(env)?;
    let marker = java::boxed_bool(env, true)?;
    let previous = env
        .call_method(
            &decors,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[JValue::Object(decor), JValue::Object(&marker)],
        )?
        .l()?;
    if !previous.is_null() {
        return Ok(());
    }
    let activity = env.new_weak_ref(activity)?;
    let interface = env.find_class("android/view/View$OnLayoutChangeListener")?;
    let listener = java::proxy(
        env,
        &interface,
        Arc::new(move |env, invocation| {
            let Some(watched) = activity
                .as_ref()
                .map(|weak| weak.upgrade_local(env))
                .transpose()?
                .flatten()
            else {
                return Ok(JObject::null());
            };
            if !activities::resumed(env)?
                .is_some_and(|resumed| env.is_same_object(&resumed, &watched).unwrap_or(false))
            {
                return Ok(JObject::null());
            }
            let decor = java::element(env, &invocation.arguments, 0)?;
            if cutout_rect(env, &decor)? == shown_rect() {
                return Ok(JObject::null());
            }
            let generation = SETTLE_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
            let activity = env.new_global_ref(&watched)?;
            java::on_main_after(env, SETTLE_MS, move |env| {
                if SETTLE_GENERATION.load(Ordering::Relaxed) == generation {
                    show(env, activity.as_obj())?;
                }
                Ok(())
            })?;
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        decor,
        "addOnLayoutChangeListener",
        "(Landroid/view/View$OnLayoutChangeListener;)V",
        &[JValue::Object(&listener)],
    )?;
    Ok(())
}

fn panel_params<'local>(
    env: &mut JNIEnv<'local>,
    rect: Rect,
    token: &JObject,
) -> Result<JObject<'local>> {
    let params = env.new_object(
        "android/view/WindowManager$LayoutParams",
        "(IIIII)V",
        &[
            JValue::Int(rect.2),
            JValue::Int(rect.3),
            JValue::Int(TYPE_APPLICATION_PANEL),
            JValue::Int(PANEL_FLAGS),
            JValue::Int(TRANSLUCENT),
        ],
    )?;
    env.set_field(&params, "gravity", "I", JValue::Int(GRAVITY_TOP_START))?;
    env.set_field(&params, "x", "I", JValue::Int(rect.0))?;
    env.set_field(&params, "y", "I", JValue::Int(rect.1))?;
    env.set_field(
        &params,
        "token",
        "Landroid/os/IBinder;",
        JValue::Object(token),
    )?;
    env.set_field(
        &params,
        "layoutInDisplayCutoutMode",
        "I",
        JValue::Int(SHORT_EDGES),
    )?;
    let title = env.new_string("astral cutout")?;
    env.call_method(
        &params,
        "setTitle",
        "(Ljava/lang/CharSequence;)V",
        &[JValue::Object(&title)],
    )?;
    Ok(params)
}

fn remove_overlay(env: &mut JNIEnv) -> Result<()> {
    let overlay = OVERLAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    OWNER.set(env, None)?;
    if let Some(overlay) = overlay {
        let removed = env.call_method(
            overlay.manager.as_obj(),
            "removeViewImmediate",
            "(Landroid/view/View;)V",
            &[JValue::Object(overlay.view.as_obj())],
        );
        java::log_failure(
            env,
            "remove the display cutout overlay",
            removed.map(|_| ()),
        );
    }
    Ok(())
}

fn logo_bitmap<'local>(
    env: &mut JNIEnv<'local>,
    width: i32,
    height: i32,
) -> Result<Option<JObject<'local>>> {
    let Some(svg) = LOGO.get().and_then(|path| std::fs::read(path).ok()) else {
        return Ok(None);
    };
    let size = |value: i32| u32::try_from(value).unwrap_or(1);
    let Some(png) = astral_core::render::svg::png(&svg, size(width), size(height)) else {
        return Ok(None);
    };
    let bytes = env.byte_array_from_slice(&png)?;
    let length = i32::try_from(png.len()).unwrap_or(i32::MAX);
    let bitmap = env
        .call_static_method(
            "android/graphics/BitmapFactory",
            "decodeByteArray",
            "([BII)Landroid/graphics/Bitmap;",
            &[JValue::Object(&bytes), JValue::Int(0), JValue::Int(length)],
        )?
        .l()?;
    Ok((!bitmap.is_null()).then_some(bitmap))
}

fn build_overlay<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    rect: Rect,
    corner: f32,
    logo: (i32, i32),
) -> Result<Option<JObject<'local>>> {
    let Some(bitmap) = logo_bitmap(env, logo.0, logo.1)? else {
        return Ok(None);
    };
    let root = env.new_object(
        "android/widget/FrameLayout",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    env.call_method(&root, "setClickable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(&root, "setFocusable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(
        &root,
        "setImportantForAccessibility",
        "(I)V",
        &[JValue::Int(IMPORTANT_FOR_ACCESSIBILITY_NO)],
    )?;
    let background = env.new_object("android/graphics/drawable/GradientDrawable", "()V", &[])?;
    env.call_method(&background, "setColor", "(I)V", &[JValue::Int(BLACK)])?;
    let top = if rect.1 <= 0 { 0.0 } else { corner };
    let radii = env.new_float_array(8)?;
    env.set_float_array_region(
        &radii,
        0,
        &[top, top, top, top, corner, corner, corner, corner],
    )?;
    env.call_method(
        &background,
        "setCornerRadii",
        "([F)V",
        &[JValue::Object(&radii)],
    )?;
    env.call_method(
        &root,
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&background)],
    )?;
    let image = env.new_object(
        "android/widget/ImageView",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let fit = env
        .get_static_field(
            "android/widget/ImageView$ScaleType",
            "FIT_CENTER",
            "Landroid/widget/ImageView$ScaleType;",
        )?
        .l()?;
    env.call_method(
        &image,
        "setScaleType",
        "(Landroid/widget/ImageView$ScaleType;)V",
        &[JValue::Object(&fit)],
    )?;
    env.call_method(&image, "setClickable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(&image, "setFocusable", "(Z)V", &[JValue::Bool(0)])?;
    env.call_method(
        &image,
        "setImageBitmap",
        "(Landroid/graphics/Bitmap;)V",
        &[JValue::Object(&bitmap)],
    )?;
    let frame = env.new_object(
        "android/widget/FrameLayout$LayoutParams",
        "(III)V",
        &[
            JValue::Int(logo.0),
            JValue::Int(logo.1),
            JValue::Int(GRAVITY_CENTER),
        ],
    )?;
    env.call_method(
        &root,
        "addView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(&image), JValue::Object(&frame)],
    )?;
    env.call_method(&root, "setAlpha", "(F)V", &[JValue::Float(0.0)])?;
    Ok(Some(root))
}

fn place_overlay(
    env: &mut JNIEnv,
    activity: &JObject,
    rect: Rect,
    reshaped: bool,
    params: &JObject,
    shape: (f32, (i32, i32)),
) -> Result<bool> {
    let manager = env
        .call_method(
            activity,
            "getWindowManager",
            "()Landroid/view/WindowManager;",
            &[],
        )?
        .l()?;
    let current = OVERLAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|overlay| overlay.view.clone());
    let owned = OWNER.holds(env, activity)?;
    if let (Some(view), true, false) = (&current, owned, reshaped) {
        let updated = env.call_method(
            &manager,
            "updateViewLayout",
            "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
            &[JValue::Object(view.as_obj()), JValue::Object(params)],
        );
        java::log_failure(env, "move the display cutout overlay", updated.map(|_| ()));
        return Ok(true);
    }
    remove_overlay(env)?;
    let Some(root) = build_overlay(env, activity, rect, shape.0, shape.1)? else {
        return Ok(false);
    };
    let added = env.call_method(
        &manager,
        "addView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(&root), JValue::Object(params)],
    );
    if let Err(error) = added {
        let described = java::describe_failure(env, &error);
        log(&format!(
            "Failed to add the display cutout overlay: {described}"
        ));
        return Ok(false);
    }
    OWNER.set(env, Some(activity))?;
    *OVERLAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Overlay {
        view: env.new_global_ref(&root)?,
        manager: env.new_global_ref(&manager)?,
    });
    Ok(true)
}

fn reveal(env: &mut JNIEnv) -> Result<()> {
    let view = OVERLAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|overlay| overlay.view.clone());
    let Some(view) = view else { return Ok(()) };
    env.call_method(
        view.as_obj(),
        "setVisibility",
        "(I)V",
        &[JValue::Int(VISIBLE)],
    )?;
    let animator = env
        .call_method(
            view.as_obj(),
            "animate",
            "()Landroid/view/ViewPropertyAnimator;",
            &[],
        )?
        .l()?;
    env.call_method(&animator, "cancel", "()V", &[])?;
    let animator = env
        .call_method(
            view.as_obj(),
            "animate",
            "()Landroid/view/ViewPropertyAnimator;",
            &[],
        )?
        .l()?;
    let animator = env
        .call_method(
            &animator,
            "alpha",
            "(F)Landroid/view/ViewPropertyAnimator;",
            &[JValue::Float(1.0)],
        )?
        .l()?;
    let animator = env
        .call_method(
            &animator,
            "setDuration",
            "(J)Landroid/view/ViewPropertyAnimator;",
            &[JValue::Long(REVEAL_MS)],
        )?
        .l()?;
    env.call_method(&animator, "start", "()V", &[])?;
    Ok(())
}

fn hide(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if !OWNER.holds(env, activity)? {
        return Ok(());
    }
    let view = OVERLAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|overlay| overlay.view.clone());
    let Some(view) = view else { return Ok(()) };
    let animator = env
        .call_method(
            view.as_obj(),
            "animate",
            "()Landroid/view/ViewPropertyAnimator;",
            &[],
        )?
        .l()?;
    env.call_method(&animator, "cancel", "()V", &[])?;
    env.call_method(view.as_obj(), "setAlpha", "(F)V", &[JValue::Float(0.0)])?;
    env.call_method(view.as_obj(), "setVisibility", "(I)V", &[JValue::Int(GONE)])?;
    Ok(())
}

fn show(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let is_resumed = activities::resumed(env)?
        .is_some_and(|resumed| env.is_same_object(&resumed, activity).unwrap_or(false));
    if !ENABLED.load(Ordering::Relaxed)
        || !is_resumed
        || env.call_method(activity, "isFinishing", "()Z", &[])?.z()?
        || java::sdk_level(env)? < ANDROID_P
    {
        return Ok(());
    }
    let decor = screen_geometry::decor_view(env, activity)?;
    watch_cutout(env, activity, &decor)?;
    let Some(rect) = cutout_rect(env, &decor)? else {
        set_shown_rect(None);
        return hide(env, activity);
    };
    let reshaped = shown_rect() != Some(rect);
    set_shown_rect(Some(rect));
    let frame = astral_core::render::cutout::AstralCutoutFrame {
        x: f64::from(rect.0),
        y: f64::from(rect.1),
        width: f64::from(rect.2),
        height: f64::from(rect.3),
    };
    let Some(kind) = astral_core::render::cutout::kind(frame) else {
        set_shown_rect(None);
        return hide(env, activity);
    };
    let corner = astral_core::render::cutout::corner_radius(kind, frame) as f32;
    let logo = astral_core::render::cutout::logo_frame(kind, frame);
    let logo = ((logo.width as i32).max(1), (logo.height as i32).max(1));
    let token = env
        .call_method(&decor, "getWindowToken", "()Landroid/os/IBinder;", &[])?
        .l()?;
    if token.is_null() {
        return Ok(());
    }
    let params = panel_params(env, rect, &token)?;
    if place_overlay(env, activity, rect, reshaped, &params, (corner, logo))? {
        reveal(env)?;
    }
    Ok(())
}

pub fn resumed(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let activity = env.new_global_ref(activity)?;
    java::on_main_after(env, REVEAL_DELAY_MS, move |env| {
        show(env, activity.as_obj())
    })
}

pub fn paused(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let activity = env.new_global_ref(activity)?;
    java::on_main(env, move |env| hide(env, activity.as_obj()))
}

pub fn set_enabled(env: &mut JNIEnv, visible: bool) -> Result<bool> {
    java::on_main(env, move |env| {
        ENABLED.store(visible, Ordering::Relaxed);
        if visible {
            if let Some(activity) = activities::resumed(env)? {
                show(env, &activity)?;
            }
        } else if let Some(owner) = OWNER.get(env)? {
            hide(env, &owner)?;
        }
        Ok(())
    })?;
    Ok(true)
}
