use std::collections::HashMap;
use std::sync::Arc;

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};
use serde_json::{Value, json};

use super::images;
use super::palette::{BLURPLE, DANGER_BUTTON, Palette, TRANSPARENT, WHITE};
use super::rich_text::{Target, rich_text};
use super::spec::{self, Item, flag, float, int, items, kind, text};
use super::widgets::{
    self, Face, GRAVITY_BOTTOM, GRAVITY_CENTER, GRAVITY_CENTER_HORIZONTAL, GRAVITY_CENTER_VERTICAL,
    GRAVITY_END, GRAVITY_START, GRAVITY_TOP, HORIZONTAL, MATCH_PARENT, VERTICAL, WRAP_CONTENT,
    call_bool, call_float, call_int,
};
use crate::{interface::dialogs, runtime::java};

const CORNER_DP: i32 = 8;
const DISABLED_ALPHA: f32 = 0.5;
const FILL_MINIMUM_DP: i32 = 140;
const MAXIMUM_INPUT: i32 = 4000;
const LOCAL_FRAME: i32 = 64;
const SCALE_TYPE: &str = "android/widget/ImageView$ScaleType";
const ICON_GLYPHS: [(&str, &str); 10] = [
    ("thumbs_up", "👍"),
    ("thumbs_down", "👎"),
    ("star", "★"),
    ("chevron_right", "›"),
    ("flag", "⚑"),
    ("deny", "⊘"),
    ("trash", "🗑"),
    ("info", "ⓘ"),
    ("link", "🔗"),
    ("file", "📎"),
];

pub struct Build {
    pub sheet: u64,
    pub activity: GlobalRef,
    pub density: f32,
    pub palette: Palette,
    pub kept_texts: HashMap<String, String>,
    pub keyed_inputs: HashMap<String, GlobalRef>,
    pub item_labels: Vec<GlobalRef>,
}

impl Build {
    pub fn dp(&self, value: i32) -> i32 {
        widgets::dp(self.density, value)
    }

    fn corner(&self) -> f32 {
        self.dp(CORNER_DP) as f32
    }
}

fn emit(sheet: u64, action: &str, value: String) {
    app::sheet_event(sheet, action.to_owned(), value, false);
}

fn object(value: &Value) -> Item {
    value.as_object().cloned().unwrap_or_default()
}

pub fn view_for<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
) -> Result<Option<JObject<'local>>> {
    let view = env.with_local_frame_returning_local(LOCAL_FRAME, |env| -> Result<JObject> {
        let kind = kind(item);
        let Some(view) = content(env, build, item, &kind)? else {
            return Ok(JObject::null());
        };
        let wrapped = if item.contains_key("background") || item.contains_key("border") {
            card(env, build, &view, item)?
        } else {
            view
        };
        decorate(env, build, &wrapped, item, &kind)?;
        Ok(wrapped)
    })?;
    Ok((!view.is_null()).then_some(view))
}

fn decorate(
    env: &mut JNIEnv,
    build: &Build,
    view: &JObject,
    item: &Item,
    kind: &str,
) -> Result<()> {
    let sheet = build.sheet;
    let action = text(item, "action");
    if !action.is_empty() && kind != "buttons" && kind != "input" {
        call_bool(env, view, "setClickable", true)?;
        widgets::on_click(env, view, move |_| {
            emit(sheet, &action, String::new());
            Ok(())
        })?;
    }
    let long_action = text(item, "long_action");
    if !long_action.is_empty() {
        call_bool(env, view, "setLongClickable", true)?;
        widgets::on_long_click(env, view, move || emit(sheet, &long_action, String::new()))?;
    }
    if item.contains_key("opacity") {
        call_float(env, view, "setAlpha", float(item, "opacity", 1.0))?;
    }
    Ok(())
}

fn content<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
    kind: &str,
) -> Result<Option<JObject<'local>>> {
    let palette = build.palette;
    let activity = build.activity.clone();
    let context = activity.as_obj();
    let view = match kind {
        "heading" => {
            let heading = label(env, build, item, 13.0, true, palette.muted)?;
            build.item_labels.push(env.new_global_ref(&heading)?);
            heading
        }
        "text" => {
            let bold = flag(item, "bold", false);
            let body = label(env, build, item, 15.0, bold, palette.primary)?;
            if item.contains_key("runs") {
                let target = Target {
                    view: env.new_global_ref(&body)?,
                    density: build.density,
                };
                let styled = rich_text(env, item, &target)?;
                widgets::set_char_sequence(env, &body, "setText", &styled)?;
            }
            build.item_labels.push(env.new_global_ref(&body)?);
            body
        }
        "message" => message(env, build, item)?,
        "attachment" => attachment(env, build, item)?,
        "code" => code(env, build, item)?,
        "image" => image(env, build, item)?,
        "video" => video(env, build, item)?,
        "web" => web(env, build, item)?,
        "icon" => icon(env, build, item)?,
        "row" | "column" => group(env, build, item, kind == "row")?,
        "buttons" => buttons(env, build, item)?,
        "input" => input(env, build, item)?,
        "divider" => {
            let divider = widgets::view(env, "android/view/View", context)?;
            call_int(env, &divider, "setBackgroundColor", palette.divider)?;
            widgets::set_linear_size(env, &divider, MATCH_PARENT, 1)?;
            divider
        }
        "spacer" => {
            let spacer = widgets::view(env, "android/view/View", context)?;
            let height = build.dp(int(item, "size", 8));
            widgets::set_linear_size(env, &spacer, 1, height)?;
            spacer
        }
        _ => return Ok(None),
    };
    Ok(Some(view))
}

fn label<'local>(
    env: &mut JNIEnv<'local>,
    build: &Build,
    item: &Item,
    size: f32,
    bold: bool,
    fallback: i32,
) -> Result<JObject<'local>> {
    let face = if flag(item, "mono", false) {
        Face::Mono
    } else if bold {
        Face::Bold
    } else {
        Face::Regular
    };
    let color = build.palette.color(item.get("color"), fallback);
    let label = widgets::styled_text(
        env,
        build.activity.as_obj(),
        color,
        float(item, "size", size),
        face,
    )?;
    widgets::set_text(env, &label, &text(item, "text"))?;
    let lines = int(item, "lines", 0);
    if lines > 0 {
        call_int(env, &label, "setMaxLines", lines)?;
    }
    let gravity = match text(item, "align").as_str() {
        "center" => GRAVITY_CENTER_HORIZONTAL,
        "end" => GRAVITY_END,
        _ => GRAVITY_START,
    };
    call_int(env, &label, "setGravity", gravity)?;
    Ok(label)
}

fn author_row(author: &Item) -> Value {
    let mut name = json!({ "type": "text", "text": text(author, "name"), "bold": true });
    if let Some(color) = author.get("color") {
        name["color"] = color.clone();
    }
    let mut row = vec![name];
    let tag = text(author, "guild_tag");
    let badge = text(author, "guild_badge_url");
    if !tag.is_empty() && !badge.is_empty() {
        row.push(json!({ "type": "image", "url": badge, "size": 16, "alt": tag }));
    }
    if !tag.is_empty() {
        row.push(json!({ "type": "text", "text": tag, "size": 12, "color": "muted" }));
    }
    json!({ "type": "row", "spacing": 4, "align": "center", "items": row })
}

fn message_layout(item: &Item) -> Value {
    let author = item.get("author").map(object).unwrap_or_default();
    let mut body = vec![author_row(&author)];
    let content = text(item, "content");
    if !content.is_empty() || item.contains_key("runs") {
        let mut line = json!({ "type": "text", "text": content });
        if let Some(runs) = item.get("runs") {
            line["runs"] = runs.clone();
        }
        body.push(line);
    }
    body.extend(items(item.get("attachments")).map(|attachment| Value::Object(attachment.clone())));
    let mut row = Vec::new();
    let avatar = text(&author, "avatar_url");
    if !avatar.is_empty() {
        let mut image = json!({ "type": "image", "url": avatar, "round": true, "size": 40 });
        let decoration = text(&author, "decoration_url");
        if !decoration.is_empty() {
            image["decoration_url"] = Value::String(decoration);
        }
        row.push(image);
    }
    row.push(json!({ "type": "column", "spacing": 6, "items": body }));
    json!({ "type": "row", "spacing": 12, "align": "top", "items": row })
}

fn message<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
) -> Result<JObject<'local>> {
    group(env, build, &object(&message_layout(item)), true)
}

fn attachment<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
) -> Result<JObject<'local>> {
    let activity = build.activity.clone();
    let context = activity.as_obj();
    let mut filename = text(item, "filename");
    if filename.is_empty() {
        filename = text(item, "url");
    }
    let layout = widgets::linear(env, context, HORIZONTAL)?;
    call_int(env, &layout, "setGravity", GRAVITY_CENTER_VERTICAL)?;
    widgets::set_rounded_background(env, &layout, build.palette.surface, build.corner())?;
    let padding = build.dp(10);
    widgets::set_padding(env, &layout, [padding; 4])?;
    let file_icon = object(&json!({ "name": "file", "size": 18, "color": "muted" }));
    let glyph = icon(env, build, &file_icon)?;
    widgets::add(env, &layout, &glyph)?;
    let title = widgets::styled_text(env, context, build.palette.primary, 14.0, Face::Bold)?;
    widgets::set_text(env, &title, &filename)?;
    call_int(env, &title, "setMaxLines", 2)?;
    let end = widgets::enum_value(env, "android/text/TextUtils$TruncateAt", "END")?;
    env.call_method(
        &title,
        "setEllipsize",
        "(Landroid/text/TextUtils$TruncateAt;)V",
        &[JValue::Object(&end)],
    )?;
    let params = widgets::linear_params(env, 0, WRAP_CONTENT, 1.0)?;
    widgets::set_start_margin(env, &params, padding)?;
    widgets::add_with(env, &layout, &title, &params)?;
    Ok(layout)
}

fn code<'local>(env: &mut JNIEnv<'local>, build: &Build, item: &Item) -> Result<JObject<'local>> {
    let context = build.activity.as_obj();
    let body = widgets::styled_text(
        env,
        context,
        build.palette.primary,
        float(item, "size", 12.0),
        Face::Mono,
    )?;
    widgets::set_text(env, &body, &text(item, "text"))?;
    call_bool(env, &body, "setTextIsSelectable", true)?;
    let padding = build.dp(10);
    widgets::set_padding(env, &body, [padding; 4])?;
    let height = int(item, "height", 0);
    let fills = flag(item, "fill", false);
    let container = if fills || height > 0 {
        let scroll = widgets::view(env, "android/widget/ScrollView", context)?;
        let sideways = widgets::view(env, "android/widget/HorizontalScrollView", context)?;
        widgets::add(env, &sideways, &body)?;
        widgets::add(env, &scroll, &sideways)?;
        if fills {
            let minimum = if height > 0 { height } else { FILL_MINIMUM_DP };
            call_int(env, &scroll, "setMinimumHeight", build.dp(minimum))?;
        } else {
            widgets::set_linear_size(env, &scroll, MATCH_PARENT, build.dp(height))?;
        }
        scroll
    } else {
        body
    };
    widgets::set_rounded_background(env, &container, build.palette.code, build.corner())?;
    Ok(container)
}

fn image_view<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    cover: bool,
) -> Result<JObject<'local>> {
    let view = widgets::view(env, "android/widget/ImageView", context)?;
    let scale = widgets::enum_value(
        env,
        SCALE_TYPE,
        if cover { "CENTER_CROP" } else { "FIT_CENTER" },
    )?;
    env.call_method(
        &view,
        "setScaleType",
        "(Landroid/widget/ImageView$ScaleType;)V",
        &[JValue::Object(&scale)],
    )?;
    Ok(view)
}

fn image<'local>(env: &mut JNIEnv<'local>, build: &Build, item: &Item) -> Result<JObject<'local>> {
    let context = build.activity.as_obj();
    let size = int(item, "size", 40);
    let width = build.dp(int(item, "width", size));
    let height = build.dp(int(item, "height", size));
    let address = text(item, "url");
    let decoration_address = text(item, "decoration_url");
    let view = image_view(env, context, text(item, "fit") == "cover")?;
    widgets::set_linear_size(env, &view, width, height)?;
    call_bool(env, &view, "setClipToOutline", true)?;
    let radius = if flag(item, "round", false) {
        width.min(height) as f32 / 2.0
    } else {
        build.dp(int(item, "radius", 0)) as f32
    };
    widgets::set_rounded_background(env, &view, TRANSPARENT, radius)?;
    if images::is_animated(&address) {
        images::load_animated(env, &address, &view, width, height)?;
    } else {
        images::load_into(env, &address, &view)?;
    }
    if decoration_address.is_empty() {
        return Ok(view);
    }
    let container = widgets::view(env, "android/widget/FrameLayout", context)?;
    widgets::set_linear_size(env, &container, width, height)?;
    let avatar_width = (width as f32 * 0.78) as i32;
    let avatar_height = (height as f32 * 0.78) as i32;
    let avatar_params =
        widgets::frame_params(env, avatar_width, avatar_height, Some(GRAVITY_CENTER))?;
    widgets::set_params(env, &view, &avatar_params)?;
    let decoration = image_view(env, context, false)?;
    let decoration_params = widgets::frame_params(env, width, height, None)?;
    widgets::set_params(env, &decoration, &decoration_params)?;
    widgets::add(env, &container, &view)?;
    widgets::add(env, &container, &decoration)?;
    images::load_into(env, &decoration_address, &decoration)?;
    Ok(container)
}

fn video<'local>(env: &mut JNIEnv<'local>, build: &Build, item: &Item) -> Result<JObject<'local>> {
    let width = build.dp(int(item, "width", 240));
    let height = build.dp(int(item, "height", 160));
    let view = widgets::view(env, "android/widget/VideoView", build.activity.as_obj())?;
    widgets::set_linear_size(env, &view, width, height)?;
    let address = text(item, "url");
    if !address.starts_with("https://") {
        return Ok(view);
    }
    let address = env.new_string(address)?;
    let uri = env
        .call_static_method(
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&address)],
        )?
        .l()?;
    env.call_method(
        &view,
        "setVideoURI",
        "(Landroid/net/Uri;)V",
        &[JValue::Object(&uri)],
    )?;
    let playing = env.new_global_ref(&view)?;
    let listener = dialogs::listener(
        env,
        "android/media/MediaPlayer$OnPreparedListener",
        move |env, arguments| {
            let player = java::element(env, arguments, 0)?;
            call_bool(env, &player, "setLooping", true)?;
            env.call_method(
                &player,
                "setVolume",
                "(FF)V",
                &[JValue::Float(0.0), JValue::Float(0.0)],
            )?;
            env.call_method(playing.as_obj(), "start", "()V", &[])?;
            Ok(())
        },
    )?;
    env.call_method(
        &view,
        "setOnPreparedListener",
        "(Landroid/media/MediaPlayer$OnPreparedListener;)V",
        &[JValue::Object(&listener)],
    )?;
    Ok(view)
}

fn web<'local>(env: &mut JNIEnv<'local>, build: &Build, item: &Item) -> Result<JObject<'local>> {
    let height = build.dp(int(item, "height", 240));
    let view = widgets::view(env, "android/webkit/WebView", build.activity.as_obj())?;
    widgets::set_linear_size(env, &view, MATCH_PARENT, height)?;
    call_int(env, &view, "setBackgroundColor", TRANSPARENT)?;
    let settings = env
        .call_method(&view, "getSettings", "()Landroid/webkit/WebSettings;", &[])?
        .l()?;
    call_bool(env, &settings, "setJavaScriptEnabled", true)?;
    call_bool(env, &settings, "setAllowFileAccess", false)?;
    call_bool(env, &settings, "setAllowContentAccess", false)?;
    call_bool(env, &settings, "setMediaPlaybackRequiresUserGesture", true)?;
    let radius = build.dp(int(item, "radius", 8)) as f32;
    widgets::set_rounded_background(env, &view, TRANSPARENT, radius)?;
    call_bool(env, &view, "setClipToOutline", true)?;
    let html = text(item, "html");
    let address = text(item, "url");
    if !html.is_empty() {
        let html = env.new_string(html)?;
        let mime = env.new_string("text/html")?;
        let encoding = env.new_string("utf-8")?;
        let none = JObject::null();
        env.call_method(
            &view,
            "loadDataWithBaseURL",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&none),
                JValue::Object(&html),
                JValue::Object(&mime),
                JValue::Object(&encoding),
                JValue::Object(&none),
            ],
        )?;
    } else if address.starts_with("https://") {
        let address = env.new_string(address)?;
        env.call_method(
            &view,
            "loadUrl",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&address)],
        )?;
    }
    Ok(view)
}

fn drawable_named(env: &mut JNIEnv, context: &JObject, name: &str) -> Result<i32> {
    let resources = widgets::resources(env, context)?;
    let package = env
        .call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()?;
    let name = env.new_string(format!("ic_mana_{name}"))?;
    let kind = env.new_string("drawable")?;
    env.call_method(
        &resources,
        "getIdentifier",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
        &[
            JValue::Object(&name),
            JValue::Object(&kind),
            JValue::Object(&package),
        ],
    )?
    .i()
}

fn icon<'local>(env: &mut JNIEnv<'local>, build: &Build, item: &Item) -> Result<JObject<'local>> {
    let context = build.activity.as_obj();
    let name = text(item, "name");
    let points = int(item, "size", 16);
    let size = build.dp(points + 4);
    let tint = build.palette.color(item.get("color"), build.palette.muted);
    let drawable = drawable_named(env, context, &name)?;
    if drawable != 0 {
        let view = widgets::view(env, "android/widget/ImageView", context)?;
        call_int(env, &view, "setImageResource", drawable)?;
        call_int(env, &view, "setColorFilter", tint)?;
        widgets::set_linear_size(env, &view, size, size)?;
        return Ok(view);
    }
    let glyph = ICON_GLYPHS
        .iter()
        .find(|(icon, _)| *icon == name)
        .map_or("•", |(_, glyph)| glyph);
    let view = widgets::styled_text(env, context, tint, points as f32, Face::Regular)?;
    widgets::set_text(env, &view, glyph)?;
    call_int(env, &view, "setGravity", GRAVITY_CENTER)?;
    Ok(view)
}

fn group<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
    horizontal: bool,
) -> Result<JObject<'local>> {
    let activity = build.activity.clone();
    let spacing = build.dp(int(item, "spacing", if horizontal { 10 } else { 4 }));
    let layout = widgets::linear(
        env,
        activity.as_obj(),
        if horizontal { HORIZONTAL } else { VERTICAL },
    )?;
    let gravity = if horizontal && text(item, "align") != "top" {
        GRAVITY_CENTER_VERTICAL
    } else {
        GRAVITY_TOP
    };
    call_int(env, &layout, "setGravity", gravity)?;
    for (index, child) in items(item.get("items")).enumerate() {
        let Some(view) = view_for(env, build, child)? else {
            continue;
        };
        let params = match widgets::linear_params_of(env, &view)? {
            Some(params) => params,
            None => widgets::linear_params(env, WRAP_CONTENT, WRAP_CONTENT, 0.0)?,
        };
        if horizontal && (kind(child) == "column" || flag(child, "grow", false)) {
            widgets::set_int_field(env, &params, "width", 0)?;
            widgets::set_weight(env, &params, 1.0)?;
        }
        if index > 0 {
            if horizontal {
                widgets::set_start_margin(env, &params, spacing)?;
            } else {
                widgets::set_top_margin(env, &params, spacing)?;
            }
        }
        widgets::add_with(env, &layout, &view, &params)?;
    }
    Ok(layout)
}

fn filled_button<'local>(
    env: &mut JNIEnv<'local>,
    build: &Build,
    label: &str,
    fill: i32,
) -> Result<JObject<'local>> {
    let button = widgets::view(env, "android/widget/Button", build.activity.as_obj())?;
    widgets::set_text(env, &button, label)?;
    call_bool(env, &button, "setAllCaps", false)?;
    call_int(env, &button, "setTextColor", WHITE)?;
    widgets::set_face(env, &button, Face::Bold)?;
    let none = JObject::null();
    env.call_method(
        &button,
        "setStateListAnimator",
        "(Landroid/animation/StateListAnimator;)V",
        &[JValue::Object(&none)],
    )?;
    widgets::set_rounded_background(env, &button, fill, build.corner())?;
    Ok(button)
}

fn buttons<'local>(
    env: &mut JNIEnv<'local>,
    build: &Build,
    item: &Item,
) -> Result<JObject<'local>> {
    let column = text(item, "direction") == "column";
    let layout = widgets::linear(
        env,
        build.activity.as_obj(),
        if column { VERTICAL } else { HORIZONTAL },
    )?;
    let height = build.dp(40);
    let gap = build.dp(8);
    for (index, spec) in items(item.get("buttons")).enumerate() {
        let fill = match text(spec, "style").as_str() {
            "primary" => BLURPLE,
            "danger" => DANGER_BUTTON,
            _ => build.palette.secondary_button,
        };
        let button = filled_button(env, build, &text(spec, "label"), fill)?;
        widgets::set_text_size(env, &button, 15.0)?;
        let enabled = !flag(spec, "disabled", false);
        call_bool(env, &button, "setEnabled", enabled)?;
        call_float(
            env,
            &button,
            "setAlpha",
            if enabled { 1.0 } else { DISABLED_ALPHA },
        )?;
        let action = text(spec, "action");
        let sheet = build.sheet;
        widgets::on_click(env, &button, move |_| {
            if !action.is_empty() {
                emit(sheet, &action, String::new());
            }
            Ok(())
        })?;
        let params = if column {
            widgets::linear_params(env, MATCH_PARENT, height, 0.0)?
        } else {
            widgets::linear_params(env, 0, height, 1.0)?
        };
        if index > 0 {
            if column {
                widgets::set_top_margin(env, &params, gap)?;
            } else {
                widgets::set_start_margin(env, &params, gap)?;
            }
        }
        widgets::add_with(env, &layout, &button, &params)?;
    }
    Ok(layout)
}

fn limit_length(env: &mut JNIEnv, field: &JObject) -> Result<()> {
    let filter = env.new_object(
        "android/text/InputFilter$LengthFilter",
        "(I)V",
        &[JValue::Int(MAXIMUM_INPUT)],
    )?;
    let filters = env.new_object_array(1, "android/text/InputFilter", &filter)?;
    env.call_method(
        field,
        "setFilters",
        "([Landroid/text/InputFilter;)V",
        &[JValue::Object(&filters)],
    )?;
    Ok(())
}

fn text_field<'local>(
    env: &mut JNIEnv<'local>,
    build: &Build,
    item: &Item,
) -> Result<JObject<'local>> {
    let field = widgets::view(env, "android/widget/EditText", build.activity.as_obj())?;
    let hint = env.new_string(text(item, "placeholder"))?;
    widgets::set_char_sequence(env, &field, "setHint", &hint)?;
    call_int(env, &field, "setTextColor", build.palette.primary)?;
    call_int(env, &field, "setHintTextColor", build.palette.muted)?;
    widgets::set_text_size(env, &field, 16.0)?;
    limit_length(env, &field)?;
    Ok(field)
}

fn track(env: &mut JNIEnv, build: &mut Build, field: &JObject, item: &Item) -> Result<()> {
    let key = text(item, "key");
    let value = build
        .kept_texts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| text(item, "value"));
    widgets::set_text(env, field, &value)?;
    if !key.is_empty() {
        build.keyed_inputs.insert(key, env.new_global_ref(field)?);
    }
    let change_action = text(item, "change_action");
    if change_action.is_empty() {
        return Ok(());
    }
    let sheet = build.sheet;
    let interface = java::framework_class(env, "android/text/TextWatcher")?;
    let watcher = java::proxy(
        env,
        &interface,
        Arc::new(move |env, invocation| {
            if invocation.method == "afterTextChanged" {
                let editable = java::element(env, &invocation.arguments, 0)?;
                let value = if editable.is_null() {
                    String::new()
                } else {
                    crate::runtime::reflection::to_text(env, &editable)?
                };
                emit(sheet, &change_action, value);
            }
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        field,
        "addTextChangedListener",
        "(Landroid/text/TextWatcher;)V",
        &[JValue::Object(&watcher)],
    )?;
    Ok(())
}

fn submit_on_click(
    env: &mut JNIEnv,
    build: &Build,
    button: &JObject,
    field: &JObject,
    action: String,
) -> Result<()> {
    let field = env.new_global_ref(field)?;
    let sheet = build.sheet;
    widgets::on_click(env, button, move |env| {
        let value = widgets::edit_text_value(env, field.as_obj())?
            .trim()
            .to_owned();
        if value.is_empty() || action.is_empty() {
            return Ok(());
        }
        emit(sheet, &action, value);
        widgets::set_text(env, field.as_obj(), "")
    })
}

fn labelled_input<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
) -> Result<JObject<'local>> {
    let activity = build.activity.clone();
    let layout = widgets::linear(env, activity.as_obj(), VERTICAL)?;
    let field = text_field(env, build, item)?;
    widgets::set_rounded_background(env, &field, build.palette.surface, build.corner())?;
    let padding = build.dp(12);
    widgets::set_padding(env, &field, [padding; 4])?;
    call_int(
        env,
        &field,
        "setMinHeight",
        build.dp(int(item, "height", 96)),
    )?;
    call_int(env, &field, "setGravity", GRAVITY_TOP | GRAVITY_START)?;
    track(env, build, &field, item)?;
    let submit = filled_button(env, build, &text(item, "submit_label"), BLURPLE)?;
    submit_on_click(env, build, &submit, &field, text(item, "action"))?;
    let field_params = widgets::linear_params(env, MATCH_PARENT, WRAP_CONTENT, 0.0)?;
    widgets::add_with(env, &layout, &field, &field_params)?;
    let submit_params = widgets::linear_params(env, MATCH_PARENT, build.dp(40), 0.0)?;
    widgets::set_top_margin(env, &submit_params, build.dp(8))?;
    widgets::add_with(env, &layout, &submit, &submit_params)?;
    Ok(layout)
}

fn send_button<'local>(env: &mut JNIEnv<'local>, build: &Build) -> Result<JObject<'local>> {
    let send = widgets::view(env, "android/widget/ImageButton", build.activity.as_obj())?;
    let icon = env
        .get_static_field("android/R$drawable", "ic_menu_send", "I")?
        .i()?;
    call_int(env, &send, "setImageResource", icon)?;
    call_int(env, &send, "setColorFilter", WHITE)?;
    widgets::set_rounded_background(env, &send, BLURPLE, build.dp(16) as f32)?;
    Ok(send)
}

fn input<'local>(
    env: &mut JNIEnv<'local>,
    build: &mut Build,
    item: &Item,
) -> Result<JObject<'local>> {
    if !text(item, "submit_label").is_empty() {
        return labelled_input(env, build, item);
    }
    let activity = build.activity.clone();
    let container = widgets::linear(env, activity.as_obj(), HORIZONTAL)?;
    call_int(env, &container, "setGravity", GRAVITY_BOTTOM)?;
    widgets::set_rounded_background(env, &container, build.palette.surface, build.dp(20) as f32)?;
    widgets::set_padding(
        env,
        &container,
        [build.dp(14), build.dp(4), build.dp(6), build.dp(6)],
    )?;
    let field = text_field(env, build, item)?;
    widgets::set_background(env, &field, &JObject::null())?;
    track(env, build, &field, item)?;
    let field_params = widgets::linear_params(env, 0, WRAP_CONTENT, 1.0)?;
    widgets::add_with(env, &container, &field, &field_params)?;
    let action = text(item, "action");
    if !action.is_empty() {
        let send = send_button(env, build)?;
        submit_on_click(env, build, &send, &field, action)?;
        let size = build.dp(32);
        let send_params = widgets::linear_params(env, size, size, 0.0)?;
        widgets::add_with(env, &container, &send, &send_params)?;
    }
    Ok(container)
}

fn card<'local>(
    env: &mut JNIEnv<'local>,
    build: &Build,
    content: &JObject,
    item: &Item,
) -> Result<JObject<'local>> {
    let padding = build.dp(int(item, "padding", 12));
    let layout = widgets::linear(env, build.activity.as_obj(), VERTICAL)?;
    let fill = if item.contains_key("background") {
        build
            .palette
            .color(item.get("background"), build.palette.surface)
    } else {
        TRANSPARENT
    };
    let radius = build.dp(int(item, "radius", CORNER_DP)) as f32;
    let drawable = widgets::rounded(env, fill, radius, false)?;
    if item.contains_key("border") {
        let width = build.dp(int(item, "border_width", 1));
        let color = build.palette.color(item.get("border"), build.palette.muted);
        env.call_method(
            &drawable,
            "setStroke",
            "(II)V",
            &[JValue::Int(width), JValue::Int(color)],
        )?;
    }
    widgets::set_background(env, &layout, &drawable)?;
    widgets::set_padding(env, &layout, [padding; 4])?;
    widgets::add(env, &layout, content)?;
    Ok(layout)
}

pub fn spec_items<'a>(spec: &'a Item, key: &str) -> impl Iterator<Item = &'a Item> {
    spec::items(spec.get(key))
}
