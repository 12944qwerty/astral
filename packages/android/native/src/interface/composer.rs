use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

use astral_core::app;
use astral_core::network::http::fetch_https;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue, WeakRef};
use jni::{JNIEnv, JavaVM};
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::runtime::bridge::log;
use crate::runtime::java;

const PHOENIX_PACKAGE: &str = "com.discord.nativeapp.";
const MAXIMUM_EMOJI: usize = 64;
const MAXIMUM_RUNS: usize = 128;
const MAXIMUM_DOWNLOAD: u64 = 1 << 20;
const MAXIMUM_DIMENSION: i32 = 384;
const IMAGE_BUDGET: usize = 8 * 1024 * 1024;
const FIRST_EMOJI_CODEPOINT: u32 = 0x2000;
const IMAGE_RUN_SCALE: f32 = 1.375;
const EXCLUSIVE: i32 = 33;
const BOLD: i32 = 1;
const ITALIC: i32 = 2;
const ALIGN_BOTTOM: i32 = 0;
const ALIGN_BASELINE: i32 = 1;
const ALIGN_CENTER: i32 = 2;
const SDK_Q: i32 = 29;

struct Composer {
    view: WeakRef,
    spans: Vec<GlobalRef>,
}

struct Images {
    used: usize,
    entries: VecDeque<(String, GlobalRef, usize)>,
}

impl Images {
    const fn new() -> Self {
        Self {
            used: 0,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, url: &str) -> Option<GlobalRef> {
        let index = self.entries.iter().position(|(held, _, _)| held == url)?;
        let entry = self.entries.remove(index)?;
        let bitmap = entry.1.clone();
        self.entries.push_back(entry);
        Some(bitmap)
    }

    fn put(&mut self, url: String, bitmap: GlobalRef, size: usize) {
        self.used += size;
        self.entries.push_back((url, bitmap, size));
        while self.used > IMAGE_BUDGET && self.entries.len() > 1 {
            if let Some((_, _, freed)) = self.entries.pop_front() {
                self.used -= freed;
            }
        }
    }
}

static COMPOSERS: Mutex<Vec<Composer>> = Mutex::new(Vec::new());
static IMAGES: Mutex<Images> = Mutex::new(Images::new());
static DOWNLOADING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn cached(url: &str) -> Option<GlobalRef> {
    locked(&IMAGES).get(url)
}

fn remember(env: &mut JNIEnv, view: &JObject) -> Result<()> {
    let mut composers = locked(&COMPOSERS);
    let mut known = false;
    let mut alive = Vec::with_capacity(composers.len());
    for composer in composers.drain(..) {
        if composer.view.is_garbage_collected(env)? {
            continue;
        }
        known |= composer.view.is_same_object(env, view)?;
        alive.push(composer);
    }
    if !known && let Some(weak) = env.new_weak_ref(view)? {
        alive.push(Composer {
            view: weak,
            spans: Vec::new(),
        });
    }
    *composers = alive;
    Ok(())
}

fn take_spans(env: &mut JNIEnv, view: &JObject) -> Result<Vec<GlobalRef>> {
    let mut composers = locked(&COMPOSERS);
    for composer in composers.iter_mut() {
        if composer.view.is_same_object(env, view)? {
            return Ok(std::mem::take(&mut composer.spans));
        }
    }
    Ok(Vec::new())
}

fn keep_spans(env: &mut JNIEnv, view: &JObject, spans: Vec<GlobalRef>) -> Result<()> {
    let mut composers = locked(&COMPOSERS);
    for composer in composers.iter_mut() {
        if composer.view.is_same_object(env, view)? {
            composer.spans = spans;
            break;
        }
    }
    Ok(())
}

fn live_views(env: &mut JNIEnv) -> Result<Vec<GlobalRef>> {
    let weak: Vec<WeakRef> = locked(&COMPOSERS)
        .iter()
        .map(|composer| composer.view.clone())
        .collect();
    let mut views = Vec::new();
    for reference in weak {
        if let Some(view) = reference.upgrade_global(env)? {
            views.push(view);
        }
    }
    Ok(views)
}

fn codepoints(sequence: &str) -> String {
    sequence
        .chars()
        .map(|character| format!("{:x}", u32::from(character)))
        .collect::<Vec<_>>()
        .join("-")
}

struct Emoji {
    start: i32,
    end: i32,
    url: String,
}

fn emoji_in(text: &str) -> Vec<Emoji> {
    let mut found = Vec::new();
    let mut offset = 0usize;
    for grapheme in text.graphemes(true) {
        let length = grapheme.encode_utf16().count();
        let first = grapheme.chars().next().map_or(0, u32::from);
        if first >= FIRST_EMOJI_CODEPOINT && found.len() < MAXIMUM_EMOJI {
            let url = app::emoji_url(&codepoints(grapheme));
            if !url.is_empty() {
                found.push(Emoji {
                    start: offset as i32,
                    end: (offset + length) as i32,
                    url,
                });
            }
        }
        offset += length;
    }
    found
}

fn set_span(env: &mut JNIEnv, content: &JObject, span: &JObject, range: (i32, i32)) -> Result<()> {
    env.call_method(
        content,
        "setSpan",
        "(Ljava/lang/Object;III)V",
        &[
            JValue::Object(span),
            JValue::Int(range.0),
            JValue::Int(range.1),
            JValue::Int(EXCLUSIVE),
        ],
    )?;
    Ok(())
}

fn image_span<'local>(
    env: &mut JNIEnv<'local>,
    view: &JObject,
    bitmap: Option<&JObject>,
    side: i32,
    alignment: i32,
) -> Result<JObject<'local>> {
    let drawable = match bitmap {
        Some(bitmap) => {
            let resources = env
                .call_method(
                    view,
                    "getResources",
                    "()Landroid/content/res/Resources;",
                    &[],
                )?
                .l()?;
            crate::runtime::bitmaps::drawable(env, &resources, bitmap)?
        }
        None => env.new_object(
            "android/graphics/drawable/ColorDrawable",
            "(I)V",
            &[JValue::Int(0)],
        )?,
    };
    env.call_method(
        &drawable,
        "setBounds",
        "(IIII)V",
        &[
            JValue::Int(0),
            JValue::Int(0),
            JValue::Int(side),
            JValue::Int(side),
        ],
    )?;
    env.new_object(
        "android/text/style/ImageSpan",
        "(Landroid/graphics/drawable/Drawable;I)V",
        &[JValue::Object(&drawable), JValue::Int(alignment)],
    )
}

fn line_height(env: &mut JNIEnv, view: &JObject) -> Result<i32> {
    let paint = env
        .call_method(view, "getPaint", "()Landroid/text/TextPaint;", &[])?
        .l()?;
    let metrics = env
        .call_method(
            &paint,
            "getFontMetricsInt",
            "()Landroid/graphics/Paint$FontMetricsInt;",
            &[],
        )?
        .l()?;
    let ascent = env.get_field(&metrics, "ascent", "I")?.i()?;
    let descent = env.get_field(&metrics, "descent", "I")?.i()?;
    Ok((descent - ascent).max(1))
}

fn text_size(env: &mut JNIEnv, view: &JObject) -> Result<f32> {
    env.call_method(view, "getTextSize", "()F", &[])?.f()
}

fn emoji_spans(
    env: &mut JNIEnv,
    view: &JObject,
    content: &JObject,
    text: &str,
    created: &mut Vec<GlobalRef>,
) -> Result<()> {
    let found = emoji_in(text);
    if found.is_empty() {
        return Ok(());
    }
    let side = line_height(env, view)?;
    for emoji in found {
        let Some(bitmap) = cached(&emoji.url) else {
            download(env, emoji.url)?;
            continue;
        };
        let span = image_span(env, view, Some(bitmap.as_obj()), side, ALIGN_BOTTOM)?;
        set_span(env, content, &span, (emoji.start, emoji.end))?;
        created.push(env.new_global_ref(&span)?);
        env.delete_local_ref(span)?;
    }
    Ok(())
}

fn int_span<'local>(env: &mut JNIEnv<'local>, class: &str, value: i32) -> Result<JObject<'local>> {
    env.new_object(class, "(I)V", &[JValue::Int(value)])
}

fn relative<'local>(env: &mut JNIEnv<'local>, scale: f32) -> Result<JObject<'local>> {
    env.new_object(
        "android/text/style/RelativeSizeSpan",
        "(F)V",
        &[JValue::Float(scale)],
    )
}

fn faded(color: i32, strength: f32) -> i32 {
    let alpha = ((color as u32 >> 24) as f32 * strength).round() as u32;
    ((alpha << 24) | (color as u32 & 0x00FF_FFFF)) as i32
}

fn style_spans<'local>(
    env: &mut JNIEnv<'local>,
    style: &str,
    color: i32,
) -> Result<Vec<JObject<'local>>> {
    let foreground = "android/text/style/ForegroundColorSpan";
    let background = "android/text/style/BackgroundColorSpan";
    Ok(match style {
        "bold" => vec![int_span(env, "android/text/style/StyleSpan", BOLD)?],
        "italic" => vec![int_span(env, "android/text/style/StyleSpan", ITALIC)?],
        "underline" => vec![env.new_object("android/text/style/UnderlineSpan", "()V", &[])?],
        "strike" => vec![env.new_object("android/text/style/StrikethroughSpan", "()V", &[])?],
        "code" => {
            let family = env.new_string("monospace")?;
            vec![
                env.new_object(
                    "android/text/style/TypefaceSpan",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&family)],
                )?,
                int_span(env, background, 0x3380_8080)?,
            ]
        }
        "spoiler" => vec![int_span(env, background, 0x5900_0000)?],
        "marker" => vec![int_span(env, foreground, faded(color, 0.4))?],
        "heading1" => vec![relative(env, 1.45)?],
        "heading2" => vec![relative(env, 1.3)?],
        "heading3" => vec![relative(env, 1.15)?],
        "subtext" => vec![
            relative(env, 0.85)?,
            int_span(env, foreground, faded(color, 0.65))?,
        ],
        "quote" => vec![int_span(env, foreground, faded(color, 0.75))?],
        _ => Vec::new(),
    })
}

fn image_alignment(env: &mut JNIEnv) -> Result<i32> {
    Ok(if java::sdk_level(env)? >= SDK_Q {
        ALIGN_CENTER
    } else {
        ALIGN_BASELINE
    })
}

fn run_number(run: &Value, key: &str) -> i32 {
    run.get(key)
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(-1)
}

fn run_text<'a>(run: &'a Value, key: &str) -> &'a str {
    run.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn markdown_spans(
    env: &mut JNIEnv,
    view: &JObject,
    content: &JObject,
    text: &str,
    created: &mut Vec<GlobalRef>,
) -> Result<()> {
    let runs: Vec<Value> = serde_json::from_str(&app::composer_styles(text)).unwrap_or_default();
    if runs.is_empty() {
        return Ok(());
    }
    let length = env.call_method(content, "length", "()I", &[])?.i()?;
    let color = env
        .call_method(view, "getCurrentTextColor", "()I", &[])?
        .i()?;
    let image_side = (text_size(env, view)? * IMAGE_RUN_SCALE).round() as i32;
    let alignment = image_alignment(env)?;
    for run in runs.iter().take(MAXIMUM_RUNS) {
        let start = run_number(run, "from");
        let end = run_number(run, "to");
        if start < 0 || end <= start || end > length {
            continue;
        }
        let style = run_text(run, "style");
        let image = run_text(run, "image");
        let spans = if style == "image" && !image.is_empty() {
            let bitmap = cached(image);
            if bitmap.is_none() {
                download(env, image.to_owned())?;
            }
            let bitmap = bitmap.as_ref().map(GlobalRef::as_obj);
            vec![image_span(env, view, bitmap, image_side, alignment)?]
        } else {
            style_spans(env, style, color)?
        };
        for span in spans {
            set_span(env, content, &span, (start, end))?;
            created.push(env.new_global_ref(&span)?);
            env.delete_local_ref(span)?;
        }
    }
    Ok(())
}

fn apply(env: &mut JNIEnv, view: &JObject) -> Result<()> {
    let content = env
        .call_method(view, "getText", "()Landroid/text/Editable;", &[])?
        .l()?;
    if content.is_null() || !env.is_instance_of(&content, "android/text/Spannable")? {
        return Ok(());
    }
    for span in take_spans(env, view)? {
        env.call_method(
            &content,
            "removeSpan",
            "(Ljava/lang/Object;)V",
            &[JValue::Object(span.as_obj())],
        )?;
    }
    let text = crate::runtime::reflection::to_text(env, &content)?;
    let mut created = Vec::new();
    if !text.is_empty() {
        emoji_spans(env, view, &content, &text, &mut created)?;
        markdown_spans(env, view, &content, &text, &mut created)?;
    }
    keep_spans(env, view, created)
}

fn apply_all(env: &mut JNIEnv) -> Result<()> {
    for view in live_views(env)? {
        let applied = apply(env, view.as_obj());
        java::log_failure(env, "style the message composer", applied);
    }
    Ok(())
}

pub fn refresh(env: &mut JNIEnv) -> Result<()> {
    java::on_main(env, apply_all)
}

fn start_download(url: &str) -> bool {
    locked(&DOWNLOADING)
        .get_or_insert_with(HashSet::new)
        .insert(url.to_owned())
}

fn finish_download(url: &str) {
    if let Some(downloading) = locked(&DOWNLOADING).as_mut() {
        downloading.remove(url);
    }
}

fn downloadable(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty() && !authority.contains('@')
}

fn decode_options<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    env.new_object("android/graphics/BitmapFactory$Options", "()V", &[])
}

fn decode_with<'local>(
    env: &mut JNIEnv<'local>,
    bytes: &JObject,
    length: i32,
    options: &JObject,
) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/graphics/BitmapFactory",
        "decodeByteArray",
        "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
        &[
            JValue::Object(bytes),
            JValue::Int(0),
            JValue::Int(length),
            JValue::Object(options),
        ],
    )?
    .l()
}

fn decode_scaled<'local>(env: &mut JNIEnv<'local>, data: &[u8]) -> Result<Option<JObject<'local>>> {
    let bytes = env.byte_array_from_slice(data)?;
    let length = i32::try_from(data.len()).unwrap_or(i32::MAX);
    let bounds = decode_options(env)?;
    env.set_field(&bounds, "inJustDecodeBounds", "Z", JValue::Bool(1))?;
    decode_with(env, &bytes, length, &bounds)?;
    let width = env.get_field(&bounds, "outWidth", "I")?.i()?;
    let height = env.get_field(&bounds, "outHeight", "I")?.i()?;
    if width <= 0 || height <= 0 {
        return Ok(None);
    }
    let mut sample = 1;
    while width.max(height) / sample > MAXIMUM_DIMENSION {
        sample *= 2;
    }
    let options = decode_options(env)?;
    env.set_field(&options, "inSampleSize", "I", JValue::Int(sample))?;
    let bitmap = decode_with(env, &bytes, length, &options)?;
    Ok((!bitmap.is_null()).then_some(bitmap))
}

fn fetch(env: &mut JNIEnv, url: &str) -> Result<()> {
    let Some(data) = fetch_https(url, MAXIMUM_DOWNLOAD) else {
        return Ok(());
    };
    let Some(bitmap) = decode_scaled(env, &data)? else {
        return Ok(());
    };
    let size = env.call_method(&bitmap, "getByteCount", "()I", &[])?.i()?;
    let global = env.new_global_ref(&bitmap)?;
    locked(&IMAGES).put(url.to_owned(), global, usize::try_from(size).unwrap_or(0));
    refresh(env)
}

fn download(env: &mut JNIEnv, url: String) -> Result<()> {
    if !downloadable(&url) || !start_download(&url) {
        return Ok(());
    }
    let vm: JavaVM = env.get_java_vm()?;
    std::thread::spawn(move || {
        let Ok(mut env) = vm.attach_current_thread() else {
            log("Failed to attach a thread to download a composer image");
            finish_download(&url);
            return;
        };
        let outcome = fetch(&mut env, &url);
        finish_download(&url);
        java::log_failure(
            &mut env,
            &format!("download the composer image {url}"),
            outcome,
        );
    });
    Ok(())
}

fn is_phoenix_input(env: &mut JNIEnv, view: &JObject) -> Result<bool> {
    if view.is_null() || !env.is_instance_of(view, "android/widget/EditText")? {
        return Ok(false);
    }
    Ok(java::class_name(env, view)?.starts_with(PHOENIX_PACKAGE))
}

fn text_changed(env: &mut JNIEnv, view: &JObject) -> Result<()> {
    if !is_phoenix_input(env, view)? {
        return Ok(());
    }
    remember(env, view)?;
    let view = env.new_global_ref(view)?;
    java::on_main(env, move |env| apply(env, view.as_obj()))
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let text_view = env.find_class("android/widget/TextView")?;
    let char_sequence = env.find_class("java/lang/CharSequence")?;
    let int = crate::runtime::reflection::primitive(env, "java/lang/Integer")?;
    let changed = java::declared_method(
        env,
        &text_view,
        "onTextChanged",
        &[&char_sequence, &int, &int, &int],
    )?;
    java::hook(env, &changed, |env, chain| {
        let result = java::proceed(env, chain)?;
        let view = java::this_object(env, chain)?;
        let noted = text_changed(env, &view);
        java::log_failure(env, "follow the message composer", noted);
        Ok(result)
    })?;
    log("Hooked Phoenix's native message composer for emoji packs");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{codepoints, downloadable, faded};

    #[test]
    fn codepoints_join_in_lowercase_hex() {
        assert_eq!(codepoints("👍🏽"), "1f44d-1f3fd");
    }

    #[test]
    fn downloads_need_https_without_credentials() {
        assert!(downloadable("https://cdn.example/a.png"));
        assert!(!downloadable("http://cdn.example/a.png"));
        assert!(!downloadable("https://user@cdn.example/a.png"));
        assert!(!downloadable("https:///a.png"));
    }

    #[test]
    fn faded_scales_only_alpha() {
        assert_eq!(faded(0xFF11_2233_u32 as i32, 0.4), 0x6611_2233);
    }
}
