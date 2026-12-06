mod images;
mod palette;
mod rich_text;
mod spec;
mod views;
mod widgets;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};
use serde_json::Value;

use self::palette::{Palette, TRANSPARENT};
use self::spec::Item;
use self::views::Build;
use self::widgets::{
    Face, GRAVITY_BOTTOM, GRAVITY_CENTER, GRAVITY_CENTER_HORIZONTAL, MATCH_PARENT, VERTICAL,
    WRAP_CONTENT, call_bool, call_int,
};
use crate::runtime::bridge::log;
use crate::{interface::dialogs, launch::activities, runtime::java};

const INSET_DP: i32 = 16;
const DISMISS_LISTENER: &str = "android/content/DialogInterface$OnDismissListener";
const SOFT_INPUT_ADJUST_RESIZE: i32 = 0x10;
const COLLAPSED_FRACTION: f64 = 0.6;
const EXPANDED_FRACTION: f64 = 0.9;

struct Sheet {
    activity: GlobalRef,
    dialog: GlobalRef,
    grabber: GlobalRef,
    title: GlobalRef,
    subtitle: GlobalRef,
    header: GlobalRef,
    footer: GlobalRef,
    content: GlobalRef,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    keyed_inputs: HashMap<String, GlobalRef>,
    item_labels: Vec<GlobalRef>,
    rendered_shape: Option<String>,
    header: Option<Header>,
}

/// The pinned header as last drawn. An update with the same header keeps
/// these views, so a search field there keeps its focus and the keyboard
/// while the items under it change.
struct Header {
    spec: String,
    keyed_inputs: HashMap<String, GlobalRef>,
    item_labels: Vec<GlobalRef>,
}

impl Sheet {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

static SHEETS: Mutex<Option<HashMap<u64, Arc<Sheet>>>> = Mutex::new(None);

fn sheets() -> MutexGuard<'static, Option<HashMap<u64, Arc<Sheet>>>> {
    SHEETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn find(sheet: u64) -> Option<Arc<Sheet>> {
    sheets().as_ref().and_then(|held| held.get(&sheet).cloned())
}

fn keep(sheet: u64, held: Arc<Sheet>) {
    sheets()
        .get_or_insert_with(HashMap::new)
        .insert(sheet, held);
}

fn take(sheet: u64) -> Option<Arc<Sheet>> {
    sheets().as_mut().and_then(|held| held.remove(&sheet))
}

fn closed(sheet: u64) {
    app::sheet_event(sheet, String::new(), String::new(), true);
}

fn finish(sheet: u64) {
    if take(sheet).is_some() {
        closed(sheet);
    }
}

fn parse(spec: &str) -> Option<Item> {
    match serde_json::from_str(spec).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn palette_of(env: &mut JNIEnv, activity: &JObject) -> Result<Palette> {
    Ok(Palette::new(palette::is_dark(env, activity)?))
}

fn padded_stack<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    density: f32,
    bottom: bool,
) -> Result<JObject<'local>> {
    let stack = widgets::linear(env, activity, VERTICAL)?;
    let inset = widgets::dp(density, INSET_DP);
    widgets::set_padding(
        env,
        &stack,
        [inset, 0, inset, if bottom { inset } else { 0 }],
    )?;
    Ok(stack)
}

fn grabber<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    density: f32,
    palette: &Palette,
) -> Result<JObject<'local>> {
    let grabber = widgets::view(env, "android/view/View", activity)?;
    widgets::set_rounded_background(
        env,
        &grabber,
        palette.divider,
        widgets::dp(density, 3) as f32,
    )?;
    let params =
        widgets::linear_params(env, widgets::dp(density, 36), widgets::dp(density, 5), 0.0)?;
    widgets::set_int_field(env, &params, "gravity", GRAVITY_CENTER_HORIZONTAL)?;
    widgets::set_top_margin(env, &params, widgets::dp(density, 8))?;
    widgets::set_params(env, &grabber, &params)?;
    Ok(grabber)
}

fn heading_text<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JObject,
    density: f32,
    style: (i32, f32, Face),
    vertical_padding: (i32, i32),
) -> Result<JObject<'local>> {
    let (color, size, face) = style;
    let label = widgets::styled_text(env, activity, color, size, face)?;
    call_int(env, &label, "setGravity", GRAVITY_CENTER)?;
    let inset = widgets::dp(density, INSET_DP);
    widgets::set_padding(
        env,
        &label,
        [
            inset,
            widgets::dp(density, vertical_padding.0),
            inset,
            widgets::dp(density, vertical_padding.1),
        ],
    )?;
    Ok(label)
}

fn size_window(
    env: &mut JNIEnv,
    dialog: &JObject,
    activity: &JObject,
    spec: &Item,
    compact: bool,
) -> Result<()> {
    let window = env
        .call_method(dialog, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    if window.is_null() {
        return Ok(());
    }
    let clear = env.new_object(
        "android/graphics/drawable/ColorDrawable",
        "(I)V",
        &[JValue::Int(TRANSPARENT)],
    )?;
    env.call_method(
        &window,
        "setBackgroundDrawable",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&clear)],
    )?;
    call_int(env, &window, "setGravity", GRAVITY_BOTTOM)?;
    let fraction = if spec::flag(spec, "expanded", false) {
        EXPANDED_FRACTION
    } else {
        COLLAPSED_FRACTION
    };
    let height = if compact {
        WRAP_CONTENT
    } else {
        (f64::from(widgets::screen_height(env, activity)?) * fraction) as i32
    };
    env.call_method(
        &window,
        "setLayout",
        "(II)V",
        &[JValue::Int(MATCH_PARENT), JValue::Int(height)],
    )?;
    call_int(env, &window, "setSoftInputMode", SOFT_INPUT_ADJUST_RESIZE)
}

fn build_sheet(env: &mut JNIEnv, activity: &JObject, spec: &Item) -> Result<Sheet> {
    let density = widgets::density(env, activity)?;
    let palette = palette_of(env, activity)?;
    let dialog = env.new_object(
        "android/app/Dialog",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let root = widgets::linear(env, activity, VERTICAL)?;
    let background = widgets::rounded(
        env,
        palette.background,
        widgets::dp(density, 16) as f32,
        true,
    )?;
    widgets::set_background(env, &root, &background)?;
    let grabber = grabber(env, activity, density, &palette)?;
    let title = heading_text(
        env,
        activity,
        density,
        (palette.primary, 18.0, Face::Bold),
        (14, 12),
    )?;
    let subtitle = heading_text(
        env,
        activity,
        density,
        (palette.muted, 13.0, Face::Regular),
        (0, 10),
    )?;
    let header = padded_stack(env, activity, density, false)?;
    let footer = padded_stack(env, activity, density, true)?;
    let content = padded_stack(env, activity, density, true)?;
    let scroll = widgets::view(env, "android/widget/ScrollView", activity)?;
    call_bool(env, &scroll, "setFillViewport", true)?;
    widgets::add(env, &scroll, &content)?;
    for part in [&grabber, &title, &subtitle, &header] {
        widgets::add(env, &root, part)?;
    }
    let compact = spec::flag(spec, "compact", false);
    let scroll_params = if compact {
        widgets::linear_params(env, MATCH_PARENT, WRAP_CONTENT, 0.0)?
    } else {
        widgets::linear_params(env, MATCH_PARENT, 0, 1.0)?
    };
    widgets::add_with(env, &root, &scroll, &scroll_params)?;
    widgets::add(env, &root, &footer)?;
    env.call_method(
        &dialog,
        "setContentView",
        "(Landroid/view/View;)V",
        &[JValue::Object(&root)],
    )?;
    size_window(env, &dialog, activity, spec, compact)?;
    Ok(Sheet {
        activity: env.new_global_ref(activity)?,
        dialog: env.new_global_ref(&dialog)?,
        grabber: env.new_global_ref(&grabber)?,
        title: env.new_global_ref(&title)?,
        subtitle: env.new_global_ref(&subtitle)?,
        header: env.new_global_ref(&header)?,
        footer: env.new_global_ref(&footer)?,
        content: env.new_global_ref(&content)?,
        state: Mutex::new(State::default()),
    })
}

fn apply_chrome(env: &mut JNIEnv, held: &Sheet, spec: &Item) -> Result<()> {
    let dismissable = spec::flag(spec, "dismissable", true);
    call_bool(env, held.dialog.as_obj(), "setCancelable", dismissable)?;
    call_bool(
        env,
        held.dialog.as_obj(),
        "setCanceledOnTouchOutside",
        dismissable,
    )?;
    widgets::set_shown(
        env,
        held.grabber.as_obj(),
        spec::flag(spec, "grabber", true),
    )
}

fn show(env: &mut JNIEnv, sheet: u64, activity: &JObject, spec: &Item) -> Result<()> {
    let held = Arc::new(build_sheet(env, activity, spec)?);
    apply_chrome(env, &held, spec)?;
    dialogs::on_dialog(
        env,
        held.dialog.as_obj(),
        "setOnDismissListener",
        DISMISS_LISTENER,
        move || finish(sheet),
    )?;
    keep(sheet, held.clone());
    render(env, sheet, &held, spec)?;
    env.call_method(held.dialog.as_obj(), "show", "()V", &[])?;
    Ok(())
}

fn update_in_place(env: &mut JNIEnv, held: &Sheet, spec: &Item) -> Result<bool> {
    let shape = spec::shape(spec);
    let labels = {
        let mut state = held.state();
        if state.rendered_shape.as_deref() != Some(shape.as_str()) {
            state.rendered_shape = Some(shape);
            return Ok(false);
        }
        state.item_labels.clone()
    };
    let items = spec::labels(spec);
    if items.len() != labels.len() {
        return Ok(false);
    }
    let palette = palette_of(env, held.activity.as_obj())?;
    widgets::set_text(env, held.title.as_obj(), &spec::text(spec, "title"))?;
    widgets::set_text(env, held.subtitle.as_obj(), &spec::text(spec, "subtitle"))?;
    for (item, label) in items.into_iter().zip(labels) {
        let fallback = if spec::kind(item) == "heading" {
            palette.muted
        } else {
            palette.primary
        };
        widgets::set_text(env, label.as_obj(), &spec::text(item, "text"))?;
        call_int(
            env,
            label.as_obj(),
            "setTextColor",
            palette.color(item.get("color"), fallback),
        )?;
    }
    Ok(true)
}

struct Focus {
    key: String,
    selection: i32,
}

fn kept_inputs(env: &mut JNIEnv, held: &Sheet) -> Result<(HashMap<String, String>, Option<Focus>)> {
    let inputs: Vec<(String, GlobalRef)> = held
        .state()
        .keyed_inputs
        .iter()
        .map(|(key, field)| (key.clone(), field.clone()))
        .collect();
    let mut texts = HashMap::new();
    let mut focus = None;
    for (key, field) in inputs {
        texts.insert(key.clone(), widgets::edit_text_value(env, field.as_obj())?);
        let focused = env
            .call_method(field.as_obj(), "hasFocus", "()Z", &[])?
            .z()?;
        if focused && focus.is_none() {
            let selection = env
                .call_method(field.as_obj(), "getSelectionStart", "()I", &[])?
                .i()?;
            focus = Some(Focus { key, selection });
        }
    }
    Ok((texts, focus))
}

fn fill_stack(
    env: &mut JNIEnv,
    build: &mut Build,
    stack: &JObject,
    spec: &Item,
    key: &str,
    allow_fill: bool,
) -> Result<()> {
    env.call_method(stack, "removeAllViews", "()V", &[])?;
    let gap = build.dp(12);
    for item in views::spec_items(spec, key) {
        let Some(view) = views::view_for(env, build, item)? else {
            continue;
        };
        let fills = allow_fill && spec::flag(item, "fill", false);
        let params = if fills {
            widgets::linear_params(env, MATCH_PARENT, 0, 1.0)?
        } else {
            widgets::linear_params(env, MATCH_PARENT, WRAP_CONTENT, 0.0)?
        };
        widgets::set_top_margin(env, &params, gap)?;
        widgets::add_with(env, stack, &view, &params)?;
        env.delete_local_ref(params)?;
        env.delete_local_ref(view)?;
    }
    Ok(())
}

fn show_if_filled(env: &mut JNIEnv, stack: &JObject) -> Result<()> {
    let filled = widgets::child_count(env, stack)? > 0;
    widgets::set_shown(env, stack, filled)
}

fn set_heading(env: &mut JNIEnv, label: &JObject, text: &str) -> Result<()> {
    widgets::set_text(env, label, text)?;
    widgets::set_shown(env, label, !text.is_empty())
}

fn refocus(env: &mut JNIEnv, field: &JObject, selection: i32) -> Result<()> {
    env.call_method(field, "requestFocus", "()Z", &[])?;
    let length = widgets::edit_text_value(env, field)?.encode_utf16().count();
    let selection = selection.clamp(0, i32::try_from(length).unwrap_or(i32::MAX));
    call_int(env, field, "setSelection", selection)
}

fn render(env: &mut JNIEnv, sheet: u64, held: &Sheet, spec: &Item) -> Result<()> {
    if update_in_place(env, held, spec)? {
        return Ok(());
    }
    let (kept_texts, focus) = kept_inputs(env, held)?;
    let mut build = Build {
        sheet,
        activity: held.activity.clone(),
        density: widgets::density(env, held.activity.as_obj())?,
        palette: palette_of(env, held.activity.as_obj())?,
        kept_texts,
        keyed_inputs: HashMap::new(),
        item_labels: Vec::new(),
    };
    set_heading(env, held.title.as_obj(), &spec::text(spec, "title"))?;
    set_heading(env, held.subtitle.as_obj(), &spec::text(spec, "subtitle"))?;
    let header_spec = spec::header(spec);
    let kept_header = held
        .state()
        .header
        .as_ref()
        .filter(|header| header.spec == header_spec)
        .map(|header| (header.keyed_inputs.clone(), header.item_labels.clone()));
    let header = if let Some((keyed_inputs, item_labels)) = kept_header {
        build.keyed_inputs = keyed_inputs.clone();
        build.item_labels = item_labels.clone();
        Header {
            spec: header_spec,
            keyed_inputs,
            item_labels,
        }
    } else {
        fill_stack(env, &mut build, held.header.as_obj(), spec, "header", false)?;
        show_if_filled(env, held.header.as_obj())?;
        Header {
            spec: header_spec,
            keyed_inputs: build.keyed_inputs.clone(),
            item_labels: build.item_labels.clone(),
        }
    };
    let header_keys: Vec<String> = header.keyed_inputs.keys().cloned().collect();
    fill_stack(env, &mut build, held.content.as_obj(), spec, "items", true)?;
    fill_stack(env, &mut build, held.footer.as_obj(), spec, "footer", false)?;
    show_if_filled(env, held.footer.as_obj())?;
    let focused = focus
        .filter(|focus| !header_keys.contains(&focus.key))
        .and_then(|focus| {
            build
                .keyed_inputs
                .get(&focus.key)
                .cloned()
                .map(|field| (field, focus.selection))
        });
    {
        let mut state = held.state();
        state.keyed_inputs = build.keyed_inputs;
        state.item_labels = build.item_labels;
        state.header = Some(header);
    }
    match focused {
        Some((field, selection)) => refocus(env, field.as_obj(), selection),
        None => Ok(()),
    }
}

fn open_on_main(env: &mut JNIEnv, sheet: u64, spec: Option<Item>) -> Result<()> {
    let activity = activities::usable_main(env)?;
    let (Some(spec), Some(activity)) = (spec, activity) else {
        closed(sheet);
        return Ok(());
    };
    if let Err(error) = show(env, sheet, &activity, &spec) {
        let described = java::describe_failure(env, &error);
        log(&format!(
            "Failed to open the plugin sheet {sheet}: {described}"
        ));
        if let Some(held) = take(sheet) {
            let dismissed = env.call_method(held.dialog.as_obj(), "dismiss", "()V", &[]);
            java::log_failure(env, "dismiss a failed plugin sheet", dismissed.map(drop));
        }
        closed(sheet);
    }
    Ok(())
}

pub fn open(env: &mut JNIEnv, sheet: u64, spec: &str) -> Result<()> {
    let spec = parse(spec);
    java::on_main(env, move |env| open_on_main(env, sheet, spec))
}

pub fn update(env: &mut JNIEnv, sheet: u64, spec: &str) -> Result<()> {
    let Some(spec) = parse(spec) else {
        return Ok(());
    };
    java::on_main(env, move |env| {
        let Some(held) = find(sheet) else {
            return Ok(());
        };
        apply_chrome(env, &held, &spec)?;
        render(env, sheet, &held, &spec)
    })
}

pub fn close(env: &mut JNIEnv, sheet: u64) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(held) = find(sheet) else {
            return Ok(());
        };
        env.call_method(held.dialog.as_obj(), "dismiss", "()V", &[])?;
        Ok(())
    })
}
