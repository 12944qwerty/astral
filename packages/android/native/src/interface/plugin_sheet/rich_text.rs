use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use super::palette::{CODE_SPAN, QUOTE, SPOILER, TRANSPARENT};
use super::spec::{self, Item};
use super::{images, widgets};

const EXCLUSIVE: i32 = 33;
const BOLD: i32 = 1;
const ITALIC: i32 = 2;
const ALIGN_BASELINE: i32 = 1;
const INLINE_IMAGE_DP: i32 = 18;

fn span(env: &mut JNIEnv, text: &JObject, what: &JObject, start: i32, end: i32) -> Result<()> {
    env.call_method(
        text,
        "setSpan",
        "(Ljava/lang/Object;III)V",
        &[
            JValue::Object(what),
            JValue::Int(start),
            JValue::Int(end),
            JValue::Int(EXCLUSIVE),
        ],
    )?;
    Ok(())
}

fn int_span<'local>(env: &mut JNIEnv<'local>, class: &str, value: i32) -> Result<JObject<'local>> {
    env.new_object(class, "(I)V", &[JValue::Int(value)])
}

fn style_span<'local>(env: &mut JNIEnv<'local>, style: i32) -> Result<JObject<'local>> {
    int_span(env, "android/text/style/StyleSpan", style)
}

fn foreground<'local>(env: &mut JNIEnv<'local>, color: i32) -> Result<JObject<'local>> {
    int_span(env, "android/text/style/ForegroundColorSpan", color)
}

fn background<'local>(env: &mut JNIEnv<'local>, color: i32) -> Result<JObject<'local>> {
    int_span(env, "android/text/style/BackgroundColorSpan", color)
}

fn relative_size<'local>(env: &mut JNIEnv<'local>, scale: f32) -> Result<JObject<'local>> {
    env.new_object(
        "android/text/style/RelativeSizeSpan",
        "(F)V",
        &[JValue::Float(scale)],
    )
}

fn heading_scale(style: &str) -> f32 {
    match style {
        "heading1" => 1.3,
        "heading2" => 1.15,
        _ => 1.05,
    }
}

pub struct Target {
    pub view: GlobalRef,
    pub density: f32,
}

fn inline_image(
    env: &mut JNIEnv,
    text: &JObject,
    run: &Item,
    range: (i32, i32),
    item: &Item,
    target: &Target,
) -> Result<()> {
    let address = spec::text(run, "image");
    let Some(bitmap) = images::cached(&address) else {
        let item = item.clone();
        let view = target.view.clone();
        let density = target.density;
        return images::load(env, &address, move |env, _| {
            let target = Target { view, density };
            let text = rich_text(env, &item, &target)?;
            widgets::set_char_sequence(env, target.view.as_obj(), "setText", &text)
        });
    };
    let resources = widgets::resources(env, target.view.as_obj())?;
    let drawable = crate::runtime::bitmaps::drawable(env, &resources, bitmap.as_obj())?;
    let size = widgets::dp(target.density, INLINE_IMAGE_DP);
    env.call_method(
        &drawable,
        "setBounds",
        "(IIII)V",
        &[
            JValue::Int(0),
            JValue::Int(0),
            JValue::Int(size),
            JValue::Int(size),
        ],
    )?;
    let image = env.new_object(
        "android/text/style/ImageSpan",
        "(Landroid/graphics/drawable/Drawable;I)V",
        &[JValue::Object(&drawable), JValue::Int(ALIGN_BASELINE)],
    )?;
    span(env, text, &image, range.0, range.1)
}

fn style_run(
    env: &mut JNIEnv,
    text: &JObject,
    run: &Item,
    range: (i32, i32),
    item: &Item,
    target: &Target,
) -> Result<()> {
    let (start, end) = range;
    let style = spec::text(run, "style");
    let mut spans = Vec::new();
    match style.as_str() {
        "bold" => spans.push(style_span(env, BOLD)?),
        "italic" => spans.push(style_span(env, ITALIC)?),
        "underline" => {
            spans.push(env.new_object("android/text/style/UnderlineSpan", "()V", &[])?)
        }
        "strike" => {
            spans.push(env.new_object("android/text/style/StrikethroughSpan", "()V", &[])?);
        }
        "code" => {
            let family = env.new_string("monospace")?;
            spans.push(env.new_object(
                "android/text/style/TypefaceSpan",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&family)],
            )?);
            spans.push(background(env, CODE_SPAN)?);
        }
        "spoiler" => {
            spans.push(foreground(env, TRANSPARENT)?);
            spans.push(background(env, SPOILER)?);
        }
        "heading1" | "heading2" | "heading3" => {
            spans.push(style_span(env, BOLD)?);
            spans.push(relative_size(env, heading_scale(&style))?);
        }
        "quote" => spans.push(foreground(env, QUOTE)?),
        "subtext" => {
            spans.push(foreground(env, QUOTE)?);
            spans.push(relative_size(env, 0.85)?);
        }
        "image" => return inline_image(env, text, run, range, item, target),
        _ => {}
    }
    for what in spans {
        span(env, text, &what, start, end)?;
    }
    Ok(())
}

pub fn rich_text<'local>(
    env: &mut JNIEnv<'local>,
    item: &Item,
    target: &Target,
) -> Result<JObject<'local>> {
    let plain = env.new_string(spec::text(item, "text"))?;
    let text = env.new_object(
        "android/text/SpannableStringBuilder",
        "(Ljava/lang/CharSequence;)V",
        &[JValue::Object(&plain)],
    )?;
    let length = env.call_method(&text, "length", "()I", &[])?.i()?;
    for run in spec::items(item.get("runs")) {
        let start = spec::int(run, "from", -1);
        let end = spec::int(run, "to", -1);
        if start < 0 || end <= start || end > length {
            continue;
        }
        style_run(env, &text, run, (start, end), item, target)?;
    }
    Ok(text)
}
