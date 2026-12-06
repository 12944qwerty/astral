use std::time::Duration;

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use serde_json::{Value, json};

use crate::{launch::activities, runtime::java};

const READ_TIMEOUT: Duration = Duration::from_secs(2);
const ANDROID_R: i32 = 30;
const ORIENTATION_PORTRAIT: i32 = 1;
const ORIENTATION_LANDSCAPE: i32 = 2;
const FREE_ORIENTATIONS: [i32; 5] = [-1, 2, 4, 10, 13];

pub struct Edges {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

fn int_field(env: &mut JNIEnv, object: &JObject, name: &str) -> Result<i32> {
    env.get_field(object, name, "I")?.i()
}

pub fn rect_edges(env: &mut JNIEnv, rect: &JObject) -> Result<Edges> {
    Ok(Edges {
        left: int_field(env, rect, "left")?,
        top: int_field(env, rect, "top")?,
        right: int_field(env, rect, "right")?,
        bottom: int_field(env, rect, "bottom")?,
    })
}

fn insets(env: &mut JNIEnv, window_insets: &JObject) -> Result<Edges> {
    if java::sdk_level(env)? >= ANDROID_R {
        let bars = env
            .call_static_method("android/view/WindowInsets$Type", "systemBars", "()I", &[])?
            .i()?;
        let cutout = env
            .call_static_method(
                "android/view/WindowInsets$Type",
                "displayCutout",
                "()I",
                &[],
            )?
            .i()?;
        let edges = env
            .call_method(
                window_insets,
                "getInsets",
                "(I)Landroid/graphics/Insets;",
                &[JValue::Int(bars | cutout)],
            )?
            .l()?;
        return rect_edges(env, &edges);
    }
    Ok(Edges {
        left: env
            .call_method(window_insets, "getSystemWindowInsetLeft", "()I", &[])?
            .i()?,
        top: env
            .call_method(window_insets, "getSystemWindowInsetTop", "()I", &[])?
            .i()?,
        right: env
            .call_method(window_insets, "getSystemWindowInsetRight", "()I", &[])?
            .i()?,
        bottom: env
            .call_method(window_insets, "getSystemWindowInsetBottom", "()I", &[])?
            .i()?,
    })
}

pub fn cutout_regions(env: &mut JNIEnv, window_insets: &JObject) -> Result<Vec<Edges>> {
    let cutout = env
        .call_method(
            window_insets,
            "getDisplayCutout",
            "()Landroid/view/DisplayCutout;",
            &[],
        )?
        .l()?;
    if cutout.is_null() {
        return Ok(Vec::new());
    }
    let rects = env
        .call_method(&cutout, "getBoundingRects", "()Ljava/util/List;", &[])?
        .l()?;
    let count = env.call_method(&rects, "size", "()I", &[])?.i()?;
    let mut regions = Vec::new();
    for index in 0..count {
        let rect = env
            .call_method(
                &rects,
                "get",
                "(I)Ljava/lang/Object;",
                &[JValue::Int(index)],
            )?
            .l()?;
        regions.push(rect_edges(env, &rect)?);
    }
    Ok(regions)
}

pub fn density(env: &mut JNIEnv, context: &JObject) -> Result<f32> {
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
    env.get_field(&metrics, "density", "F")?.f()
}

pub fn decor_view<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    let window = env
        .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()
}

fn orientation(env: &mut JNIEnv, activity: &JObject) -> Result<Value> {
    let resources = env
        .call_method(
            activity,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let configuration = env
        .call_method(
            &resources,
            "getConfiguration",
            "()Landroid/content/res/Configuration;",
            &[],
        )?
        .l()?;
    Ok(
        match env.get_field(&configuration, "orientation", "I")?.i()? {
            ORIENTATION_PORTRAIT => json!("portrait"),
            ORIENTATION_LANDSCAPE => json!("landscape"),
            _ => Value::Null,
        },
    )
}

fn orientation_locked(env: &mut JNIEnv, activity: &JObject) -> Result<bool> {
    let resolver = env
        .call_method(
            activity,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )?
        .l()?;
    let key = env.new_string("accelerometer_rotation")?;
    let rotation = env
        .call_static_method(
            "android/provider/Settings$System",
            "getInt",
            "(Landroid/content/ContentResolver;Ljava/lang/String;I)I",
            &[
                JValue::Object(&resolver),
                JValue::Object(&key),
                JValue::Int(1),
            ],
        )?
        .i()?;
    let requested = env
        .call_method(activity, "getRequestedOrientation", "()I", &[])?
        .i()?;
    Ok(rotation == 0 || !FREE_ORIENTATIONS.contains(&requested))
}

fn frame(edges: &Edges, density: f32) -> Value {
    json!({
        "x": edges.left as f32 / density,
        "y": edges.top as f32 / density,
        "width": (edges.right - edges.left) as f32 / density,
        "height": (edges.bottom - edges.top) as f32 / density,
    })
}

fn screen_of(env: &mut JNIEnv, activity: &JObject) -> Result<String> {
    let decor = decor_view(env, activity)?;
    let density = density(env, activity)?;
    let window_insets = env
        .call_method(
            &decor,
            "getRootWindowInsets",
            "()Landroid/view/WindowInsets;",
            &[],
        )?
        .l()?;
    let (edges, regions) = if window_insets.is_null() {
        (
            Edges {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            Vec::new(),
        )
    } else {
        (
            insets(env, &window_insets)?,
            cutout_regions(env, &window_insets)?,
        )
    };
    let width = env.call_method(&decor, "getWidth", "()I", &[])?.i()?;
    let height = env.call_method(&decor, "getHeight", "()I", &[])?.i()?;
    let screen = json!({
        "width": width as f32 / density,
        "height": height as f32 / density,
        "insets": {
            "top": edges.top as f32 / density,
            "left": edges.left as f32 / density,
            "bottom": edges.bottom as f32 / density,
            "right": edges.right as f32 / density,
        },
        "regions": regions.iter().map(|region| frame(region, density)).collect::<Vec<_>>(),
        "orientation": orientation(env, activity)?,
        "orientation_locked": orientation_locked(env, activity)?,
    });
    Ok(screen.to_string())
}

pub fn screen(env: &mut JNIEnv) -> Option<String> {
    let activity = java::attempt(env, |env| activities::main(env)).flatten()?;
    let activity = java::attempt(env, |env| env.new_global_ref(&activity))?;
    java::attempt(env, |env| {
        java::on_main_sync(env, READ_TIMEOUT, move |env| {
            screen_of(env, activity.as_obj())
        })
    })
    .flatten()
}
