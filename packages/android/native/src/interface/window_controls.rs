use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::JValue;

use crate::{launch::activities, runtime::java};

const FLAG_KEEP_SCREEN_ON: i32 = 128;
const ANTI_ALIAS_FLAG: i32 = 1;
const PERMILLE: f32 = 1000.0;

pub fn keep_awake(env: &mut JNIEnv, on: bool) -> Result<bool> {
    let Some(activity) = activities::main(env)? else {
        return Ok(false);
    };
    let activity = env.new_global_ref(activity)?;
    java::on_main(env, move |env| {
        let window = env
            .call_method(
                activity.as_obj(),
                "getWindow",
                "()Landroid/view/Window;",
                &[],
            )?
            .l()?;
        let change = if on { "addFlags" } else { "clearFlags" };
        env.call_method(&window, change, "(I)V", &[JValue::Int(FLAG_KEEP_SCREEN_ON)])?;
        Ok(())
    })?;
    Ok(true)
}

fn scaled_density(env: &mut JNIEnv) -> Result<f32> {
    let Some(activity) = activities::main(env)? else {
        return Ok(1.0);
    };
    let resources = env
        .call_method(
            &activity,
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
    env.get_field(&metrics, "scaledDensity", "F")?.f()
}

pub fn measure_text(
    env: &mut JNIEnv,
    text: &str,
    size_permille: i64,
    weight: i64,
) -> Result<String> {
    let density = scaled_density(env)?;
    let paint = env.new_object(
        "android/graphics/Paint",
        "(I)V",
        &[JValue::Int(ANTI_ALIAS_FLAG)],
    )?;
    env.call_method(
        &paint,
        "setTextSize",
        "(F)V",
        &[JValue::Float(size_permille as f32 / PERMILLE * density)],
    )?;
    let default = env
        .get_static_field(
            "android/graphics/Typeface",
            "DEFAULT",
            "Landroid/graphics/Typeface;",
        )?
        .l()?;
    let weight = i32::try_from(weight.clamp(1, 1000)).unwrap_or(400);
    let typeface = env
        .call_static_method(
            "android/graphics/Typeface",
            "create",
            "(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;",
            &[
                JValue::Object(&default),
                JValue::Int(weight),
                JValue::Bool(0),
            ],
        )?
        .l()?;
    env.call_method(
        &paint,
        "setTypeface",
        "(Landroid/graphics/Typeface;)Landroid/graphics/Typeface;",
        &[JValue::Object(&typeface)],
    )?;
    let text = env.new_string(text)?;
    let width = env
        .call_method(
            &paint,
            "measureText",
            "(Ljava/lang/String;)F",
            &[JValue::Object(&text)],
        )?
        .f()?;
    Ok(format!("{:.2}", (width / density).ceil()))
}
