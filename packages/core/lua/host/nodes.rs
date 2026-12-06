use crate::lua::enums::TextKind;
use crate::lua::enums::{Align, BubbleGrouping, InsertNodeType, InsertPosition, Justify, NamePlacement, ReplyPlacement, TimePlacement};
use crate::lua::host::text_style::{self, Field};
use core::ffi::{c_char, c_int};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::lua::api::{self as lua, LuaState, NOREF};
use crate::lua::host::hooks::{
    busy, c_text, deferred, guild_of, message_author, patch_color, patch_number, patch_quad, push_snowflake_field, push_target_author,
    push_target_channel, read_node_patch, resolve_channel, running_plugins, set_optional, set_text, snowflake, write_raw, write_text,
};
use crate::lua::host::{self as host, NodeInsert, Plugin};
use crate::lua::json::to_json;
use crate::support::bridge::AstralRustString;
use crate::wire::abi::{AstralMentionDecoration, AstralNameContext, AstralNodePatch, AstralPatchTarget, NAME_TYPING};
use crate::wire::code_blocks::AstralCodeBlockContext;
use crate::wire::decorate::{
    AstralDecorationContext, AstralMessageBackgroundContext, AstralMessageBackgroundStyle, AstralTag, BubbleSurface,
    MEDIA_CORNERS_CONCENTRIC, MEDIA_CORNERS_FLUSH, MEDIA_CORNERS_REROUND, MEDIA_CORNERS_UNCHANGED,
};
use crate::wire::insert::{
    AstralInsertNode, INSERT_FOLLOW_TEXT, INSERT_HSCROLL, INSERT_IMAGE, INSERT_LOTTIE, INSERT_NATIVE, INSERT_PLAYER, INSERT_SLIDER,
    INSERT_TEXT, INSERT_VIEW,
};
use crate::wire::message_menu::AstralMenuEntry;

const INSERT_COLOR: u32 = 1 << 0;
const INSERT_BACKGROUND: u32 = 1 << 1;
const INSERT_RADIUS: u32 = 1 << 2;
const INSERT_PADDING: u32 = 1 << 3;
const INSERT_MARGIN: u32 = 1 << 4;
const INSERT_FONT_SIZE: u32 = 1 << 5;
const INSERT_WIDTH: u32 = 1 << 6;
const INSERT_HEIGHT: u32 = 1 << 7;
const INSERT_ROW: u32 = 1 << 8;
const INSERT_TINT: u32 = 1 << 9;
const INSERT_BOLD: u32 = 1 << 10;
const INSERT_JUSTIFY: u32 = 1 << 11;
const INSERT_FILL: u32 = 1 << 12;
const INSERT_MUTED: u32 = 1 << 13;
const INSERT_FILL_HEIGHT: u32 = 1 << 14;
const INSERT_COVER: u32 = 1 << 16;
const INSERT_FIXED: u32 = 1 << 17;
const INSERT_PULSE: u32 = 1 << 18;
const INSERT_ANIMATED: u32 = 1 << 19;
const INSERT_ABSOLUTE: u32 = 1 << 20;
const OVERFLOW_INSERT_PREFIX: &str = "astral.tap.overflow.";
const INSERT_ALIGN: u32 = 1 << 15;
const TAG_PILL: c_int = 0;
const TAG_ORIGINAL_POSTER: c_int = 1;
const TAG_ICON: c_int = 2;
const TAG_TEXT: c_int = 3;
const TAG_BARS: c_int = 4;

fn plugin_icon_uri(plugin: &Plugin, icon: &str) -> Option<String> {
    if icon.len() >= 500 {
        return None;
    }
    if icon.starts_with("res://") || icon.starts_with("https://") {
        return Some(icon.to_owned());
    }
    let requested = std::path::Path::new(icon);
    if icon.is_empty() || requested.is_absolute() || requested.components().any(|part| part.as_os_str() == "..") {
        return None;
    }
    let extension = requested.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    if extension != "png" && extension != "webp" {
        return None;
    }
    let full = std::path::Path::new(&plugin.package.directory).join(requested);
    full.is_file().then(|| format!("file://{}", full.display()))
}

#[unsafe(export_name = "AstralLuaImageRewrite")]
pub unsafe extern "C" fn astral_lua_image_rewrite(uri: *const c_char, rewritten: *mut c_char, capacity: usize) -> c_int {
    if uri.is_null() || rewritten.is_null() || capacity == 0 {
        return 0;
    }
    let Some(_held) = host::try_lock() else { return busy(0) };
    let mut current = unsafe { c_text(uri) };
    let mut changed = false;
    for plugin in running_plugins() {
        let mut index = 0;
        while index < unsafe { (*plugin).image_rewriters.len() } {
            let (prefix, reference) = unsafe { (&(*plugin).image_rewriters)[index].clone() };
            index += 1;
            if !current.starts_with(&prefix) {
                continue;
            }
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::push_str(state, &current);
            }
            if !host::call(plugin, 1, 1, "image rewrite") {
                host::fail_and_stop(plugin);
                break;
            }
            if unsafe { lua::lua_isstring(state, -1) } != 0
                && let Some(next) = unsafe { lua::to_bytes(state, -1) }
                && !next.is_empty()
                && next.len() < capacity
                && next.starts_with(b"http")
                && !next.iter().any(|byte| byte.is_ascii_control() || *byte == b' ')
            {
                current = String::from_utf8_lossy(next).into_owned();
                changed = true;
            }
            unsafe { lua::pop(state, 1) };
        }
    }
    if !changed {
        return 0;
    }
    unsafe { write_raw(rewritten, capacity, &current) };
    1
}

fn matched_text(identifier: *const core::ffi::c_char) -> Option<String> {
    if identifier.is_null() {
        return None;
    }
    let raw = unsafe { core::ffi::CStr::from_ptr(identifier) }.to_bytes();
    let start = crate::support::bytes::find(raw, TEXT_MARKER)? + TEXT_MARKER.len();
    let text: Vec<u8> = raw[start..].iter().rev().copied().collect();
    Some(String::from_utf8_lossy(&text).into_owned())
}

const TEXT_MARKER: &[u8] = crate::wire::patch::TEXT_SUFFIX_PREFIX;

unsafe fn push_patch_target(state: *mut LuaState, target: &AstralPatchTarget, prefix_length: usize, extended: bool) {
    let identifier = unsafe { c_text(target.identifier) };
    unsafe {
        lua::lua_createtable(state, 0, 6);
        set_text(state, "id", &identifier);
        set_text(state, "key", identifier.get(prefix_length..).unwrap_or_default());
        set_text(state, "type", &c_text(target.kind));
        push_snowflake_field(state, "message_id", target.message_id);
        push_target_author(state, target);
        push_target_channel(state, target);
        if let Some(text) = matched_text(target.identifier) {
            set_text(state, "text", &text);
        }
    }
    if !extended {
        return;
    }
    unsafe {
        if !target.parent.is_null() {
            set_text(state, "parent_id", &c_text(target.parent));
        }
        if target.node != 0 {
            lua::lua_pushinteger(state, i64::from(target.node));
            lua::set_field(state, -2, "node");
        }
        if target.checked >= 0 {
            lua::lua_pushboolean(state, target.checked);
            lua::set_field(state, -2, "checked");
        }
        if !target.label.is_null() {
            set_text(state, "label", &c_text(target.label));
        }
    }
}

#[unsafe(export_name = "AstralLuaPatchNode")]
pub unsafe extern "C" fn astral_lua_patch_node(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let (Some(target), Some(patch)) = (unsafe { target.as_ref() }, unsafe { patch.as_mut() }) else {
        return 0;
    };
    if target.identifier.is_null() || target.kind.is_null() {
        return 0;
    }
    let Some(_held) = host::try_lock() else { return busy(-1) };
    let identifier = unsafe { c_text(target.identifier) };
    let kind = unsafe { c_text(target.kind) };
    let mut owners = crate::lua::host::conflicts::PatchOwners::default();
    for plugin in running_plugins() {
        let patches: Vec<(usize, c_int)> = unsafe { &*plugin }
            .node_patches
            .iter()
            .filter(|entry| {
                identifier.starts_with(&entry.prefix)
                    && if host::is_node_path(&kind) {
                        entry.kind == kind
                    } else {
                        !host::is_node_path(&entry.kind) && (entry.kind.is_empty() || entry.kind == kind)
                    }
            })
            .map(|entry| (entry.prefix.len(), entry.reference))
            .collect();
        for (prefix_length, reference) in patches {
            if !unsafe { (*plugin).running() } {
                break;
            }
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, reference);
                push_patch_target(state, target, prefix_length, true);
            }
            if !host::call(plugin, 1, 1, "node patch") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                break;
            }
            if unsafe { lua::is_table(state, -1) } {
                let before = crate::lua::host::conflicts::PatchOwners::snapshot(patch);
                unsafe { read_node_patch(state, patch) };
                owners.note(&before, patch, unsafe { (*plugin).identifier() }, &identifier);
            }
            unsafe { lua::lua_settop(state, top) };
        }
    }
    c_int::from(patch.fields != 0)
}

unsafe fn copy_field(state: *mut LuaState, field: &str, out: &mut [c_char]) {
    unsafe { lua::get_field(state, -1, field) };
    if unsafe { lua::lua_isstring(state, -1) } != 0 {
        write_text(
            out,
            &String::from_utf8_lossy(unsafe { lua::to_bytes(state, -1) }.unwrap_or_default()),
        );
    }
    unsafe { lua::pop(state, 1) };
}

unsafe fn field_text(state: *mut LuaState, field: &str) -> Option<String> {
    unsafe { lua::get_field(state, -1, field) };
    let value = if unsafe { lua::lua_isstring(state, -1) } != 0 {
        Some(String::from_utf8_lossy(unsafe { lua::to_bytes(state, -1) }.unwrap_or_default()).into_owned())
    } else {
        None
    };
    unsafe { lua::pop(state, 1) };
    value
}

unsafe fn field_flag(state: *mut LuaState, field: &str) -> bool {
    unsafe { lua::get_field(state, -1, field) };
    let flag = unsafe { lua::lua_toboolean(state, -1) } != 0;
    unsafe { lua::pop(state, 1) };
    flag
}

fn c_string_length(text: &[c_char]) -> usize {
    text.iter().position(|byte| *byte == 0).unwrap_or(text.len())
}

unsafe fn read_insert_style(state: *mut LuaState, node: &mut AstralInsertNode) {
    unsafe {
        if let Some(color) = patch_color(state, "color") {
            node.color = color;
            node.fields |= if node.kind == INSERT_IMAGE { INSERT_TINT } else { INSERT_COLOR };
        } else if field_text(state, "color").as_deref() == Some("text") {
            node.fields |= INSERT_FOLLOW_TEXT;
        }
        if let Some(background) = patch_color(state, "background") {
            node.background = background;
            node.fields |= INSERT_BACKGROUND;
        }
        if let Some(radius) = patch_number(state, "radius", 0.0, 64.0) {
            node.radius = radius;
            node.fields |= INSERT_RADIUS;
        }
        if let Some(padding) = patch_quad(state, "padding") {
            node.padding = padding;
            node.fields |= INSERT_PADDING;
        }
        if let Some(margin) = patch_quad(state, "margin") {
            node.margin = margin;
            node.fields |= INSERT_MARGIN;
        }
        if let Some(size) = patch_number(state, "size", 6.0, 48.0) {
            node.font_size = size;
            node.fields |= INSERT_FONT_SIZE;
        }
        if let Some(width) = patch_number(state, "width", 0.0, 1000.0) {
            node.width = width;
            node.fields |= INSERT_WIDTH;
        }
        if let Some(height) = patch_number(state, "height", 0.0, 1000.0) {
            node.height = height;
            node.fields |= INSERT_HEIGHT;
        }
        if field_flag(state, "row") {
            node.fields |= INSERT_ROW;
        }
        if field_flag(state, "fill") {
            node.fields |= INSERT_FILL;
            node.fields &= !INSERT_WIDTH;
        }
        if field_flag(state, "fill_height") {
            node.fields |= INSERT_FILL_HEIGHT;
            node.fields &= !INSERT_HEIGHT;
        }
        if node.kind == INSERT_PLAYER && field_flag(state, "muted") {
            node.fields |= INSERT_MUTED;
        }
        if node.kind == INSERT_IMAGE && field_flag(state, "cover") {
            node.fields |= INSERT_COVER;
        }
        if node.kind == INSERT_IMAGE && field_flag(state, "animated") {
            node.fields |= INSERT_ANIMATED;
        }
        if field_flag(state, "absolute") {
            node.fields |= INSERT_ABSOLUTE;
        }
        if field_flag(state, "fixed") {
            node.fields |= INSERT_FIXED;
        }
        if let Some(justify) = field_text(state, "justify").as_deref().and_then(Justify::parse) {
            node.justify = justify;
            node.fields |= INSERT_JUSTIFY;
        }
        if let Some(align) = field_text(state, "align").as_deref().and_then(Align::parse) {
            node.align = align;
            node.fields |= INSERT_ALIGN;
        }
        if field_flag(state, "bold") {
            node.fields |= INSERT_BOLD;
        }
        if let Some(weight) = patch_number(state, "weight", 100.0, 900.0) {
            node.font_weight = (weight / 100.0).round() * 100.0;
            node.fields |= INSERT_BOLD;
        }
        if let Some(period) = patch_number(state, "pulse", 200.0, 10_000.0) {
            node.pulse_ms = period;
            node.pulse_delay_ms = patch_number(state, "pulse_delay", 0.0, 10_000.0).unwrap_or(0.0);
            node.fields |= INSERT_PULSE;
        }
    }
}

fn valid_native_kind(kind: &str) -> bool {
    (1..32).contains(&kind.len()) && kind.bytes().all(|byte| byte.is_ascii_alphabetic())
}

unsafe fn read_native(state: *mut LuaState, node: &mut AstralInsertNode) -> bool {
    let Some(kind) = (unsafe { field_text(state, "kind") }).filter(|kind| valid_native_kind(kind)) else {
        return false;
    };
    write_text(&mut node.native_kind, &kind);
    unsafe { lua::get_field(state, -1, "props") };
    let props = if unsafe { lua::is_table(state, -1) } {
        unsafe { crate::lua::json::to_json(state, -1, 0) }
    } else {
        None
    };
    unsafe { lua::lua_settop(state, -2) };
    if let Some(props) = props.filter(serde_json::Value::is_object).map(|props| props.to_string())
        && props.len() < node.native_props.len()
    {
        write_text(&mut node.native_props, &props);
    }
    true
}

struct InsertContext<'a> {
    plugin: &'a Plugin,
    identifier: u64,
    press: c_int,
    key: &'a str,
}

unsafe fn read_insert_node(
    state: *mut LuaState,
    context: &InsertContext,
    nodes: &mut [AstralInsertNode],
    count: &mut usize,
    parent: c_int,
    parent_absolute: bool,
) {
    if !unsafe { lua::is_table(state, -1) } || *count >= nodes.len() {
        return;
    }
    let node = &mut nodes[*count];
    unsafe { core::ptr::write_bytes(node as *mut AstralInsertNode, 0, 1) };
    node.kind = match unsafe { field_text(state, "type") }.as_deref().and_then(InsertNodeType::parse) {
        Some(InsertNodeType::Text) => INSERT_TEXT,
        Some(InsertNodeType::Image) => INSERT_IMAGE,
        Some(InsertNodeType::Player) => INSERT_PLAYER,
        Some(InsertNodeType::Lottie) => INSERT_LOTTIE,
        Some(InsertNodeType::Hscroll) => INSERT_HSCROLL,
        Some(InsertNodeType::Slider) => INSERT_SLIDER,
        Some(InsertNodeType::Native) => INSERT_NATIVE,
        Some(InsertNodeType::View) | None => INSERT_VIEW,
    };
    node.parent = parent;
    unsafe { copy_field(state, "text", &mut node.text) };
    unsafe { copy_field(state, "label", &mut node.label) };
    if let Some(icon) = unsafe { field_text(state, "icon") }.filter(|icon| !icon.is_empty() && icon.len() < 256)
        && let Some(uri) = plugin_icon_uri(context.plugin, &icon).filter(|uri| uri.len() < node.uri.len())
    {
        write_text(&mut node.uri, &uri);
    }
    if (node.kind == INSERT_PLAYER || node.kind == INSERT_LOTTIE)
        && let Some(video) = unsafe { field_text(state, "uri") }
            .filter(|video| video.len() < 256 && (video.starts_with("content://") || video.starts_with("https://")))
    {
        write_text(&mut node.uri, &video);
    }
    if node.kind == INSERT_NATIVE && !unsafe { read_native(state, node) } {
        node.kind = INSERT_VIEW;
    }
    if node.kind == INSERT_SLIDER {
        node.value = unsafe { patch_number(state, "value", 0.0, 1.0) }.unwrap_or(0.0);
        node.steps = unsafe { patch_number(state, "steps", 1.0, 1000.0) }.map_or(0, |steps| steps.round() as i32);
    }
    unsafe { read_insert_style(state, node) };
    let absolute = parent_absolute || node.fields & INSERT_ABSOLUTE != 0;
    if let Some(action) = unsafe { field_text(state, "action") }.filter(|action| !action.is_empty() && action.len() < 32)
        && context.press != NOREF
    {
        let prefix = if node.kind == INSERT_SLIDER {
            crate::app::pressable::INSERTED_SLIDER_PREFIX
        } else if absolute {
            OVERFLOW_INSERT_PREFIX
        } else {
            "astral.tap."
        };
        write_text(&mut node.tap, &format!("{prefix}{}:{action}:{}", context.identifier, context.key));
        if c_string_length(&node.tap) >= node.tap.len() - 1 {
            node.tap[0] = 0;
        }
    }
    let index = *count as c_int;
    *count += 1;
    unsafe { lua::get_field(state, -1, "children") };
    if unsafe { lua::is_table(state, -1) } {
        let children = unsafe { lua::luaL_len(state, -1) };
        let mut child = 1;
        while child <= children && *count < nodes.len() {
            unsafe { lua::lua_rawgeti(state, -1, child) };
            unsafe { read_insert_node(state, context, nodes, count, index, absolute) };
            unsafe { lua::pop(state, 1) };
            child += 1;
        }
    }
    unsafe { lua::pop(state, 1) };
}

#[unsafe(export_name = "AstralLuaInsertNodes")]
pub unsafe extern "C" fn astral_lua_insert_nodes(
    target: *const AstralPatchTarget,
    nodes: *mut AstralInsertNode,
    capacity: usize,
    at_start: *mut c_int,
) -> c_int {
    let Some(target) = (unsafe { target.as_ref() }) else { return 0 };
    if target.identifier.is_null() || target.kind.is_null() || nodes.is_null() || at_start.is_null() {
        return 0;
    }
    let Some(_held) = host::try_lock() else { return busy(-1) };
    let nodes = unsafe { core::slice::from_raw_parts_mut(nodes, capacity) };
    let identifier = unsafe { c_text(target.identifier) };
    let kind = unsafe { c_text(target.kind) };
    let mut count = 0;
    for plugin in running_plugins() {
        let inserts: Vec<(u64, usize, c_int, c_int)> = unsafe { &*plugin }
            .node_inserts
            .iter()
            .filter(|entry: &&NodeInsert| identifier.starts_with(&entry.prefix) && (entry.kind.is_empty() || entry.kind == kind))
            .map(|entry| (entry.identifier, entry.prefix.len(), entry.build, entry.press))
            .collect();
        for (registration, prefix_length, build, press) in inserts {
            if !unsafe { (*plugin).running() } {
                break;
            }
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, build);
                push_patch_target(state, target, prefix_length, true);
            }
            if !host::call(plugin, 1, 1, "node insert") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                break;
            }
            let key = identifier.get(prefix_length..).unwrap_or_default().to_owned();
            if unsafe { lua::is_table(state, -1) } {
                if unsafe { field_text(state, "position") }.as_deref().and_then(InsertPosition::parse) == Some(InsertPosition::Start) {
                    unsafe { *at_start = 1 };
                }
                unsafe { lua::get_field(state, -1, "type") };
                let single = unsafe { lua::lua_type(state, -1) } != lua::TNIL;
                unsafe { lua::pop(state, 1) };
                let context = InsertContext {
                    plugin: unsafe { &*plugin },
                    identifier: registration,
                    press,
                    key: &key,
                };
                if single {
                    unsafe { read_insert_node(state, &context, nodes, &mut count, -1, false) };
                } else {
                    let items = unsafe { lua::luaL_len(state, -1) };
                    let mut item = 1;
                    while item <= items && count < nodes.len() {
                        unsafe { lua::lua_rawgeti(state, -1, item) };
                        unsafe { read_insert_node(state, &context, nodes, &mut count, -1, false) };
                        unsafe { lua::pop(state, 1) };
                        item += 1;
                    }
                }
            }
            unsafe { lua::lua_settop(state, top) };
        }
    }
    count as c_int
}

pub const CODE_PREFIX: &str = "code:";

fn tap_actions(tree: &mut Value, identifier: u64, key: &str) {
    match tree {
        Value::Array(nodes) => nodes.iter_mut().for_each(|node| tap_actions(node, identifier, key)),
        Value::Object(node) => {
            if let Some(action) = node.remove("action").and_then(|action| action.as_str().map(str::to_owned))
                && !action.is_empty()
                && action.len() < 32
                && !action.contains(':')
            {
                node.insert("tap".into(), json!(format!("astral.tap.{identifier}:{action}:{key}")));
            }
            if let Some(children) = node.get_mut("children") {
                tap_actions(children, identifier, key);
            }
        }
        _ => {}
    }
}

unsafe fn push_code_target(state: *mut LuaState, key: &str, message: &str, channel: &str, index: i64, code: &str) {
    unsafe {
        lua::lua_createtable(state, 0, 7);
        set_text(state, "id", &format!("{CODE_PREFIX}{key}"));
        set_text(state, "key", key);
        set_text(state, "type", "code");
        set_text(state, "message_id", message);
        set_optional(state, "channel_id", channel);
        lua::lua_pushinteger(state, index);
        lua::set_field(state, -2, "index");
        set_text(state, "code", code);
    }
}

#[unsafe(export_name = "AstralLuaCodeBlock")]
pub unsafe extern "C" fn astral_lua_code_block(context: *const AstralCodeBlockContext, card: *mut AstralRustString) -> c_int {
    let (Some(context), Some(card)) = (unsafe { context.as_ref() }, unsafe { card.as_mut() }) else {
        return 0;
    };
    let Some(_held) = host::try_lock() else { return busy(-1) };
    let message = snowflake(context.message_id);
    let channel = snowflake(context.channel_id);
    let code = String::from_utf8_lossy(crate::support::bridge::bytes(context.code, context.code_length)).into_owned();
    let key = format!("{message}.{}", context.index);
    let target = format!("{CODE_PREFIX}{key}");
    for plugin in running_plugins() {
        let inserts: Vec<(u64, c_int)> = unsafe { &*plugin }
            .node_inserts
            .iter()
            .filter(|entry| entry.prefix.starts_with(CODE_PREFIX) && target.starts_with(&entry.prefix))
            .map(|entry| (entry.identifier, entry.build))
            .collect();
        for (identifier, build) in inserts {
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, build);
                push_code_target(state, &key, &message, &channel, i64::from(context.index), &code);
            }
            if !host::call(plugin, 1, 1, "code block insert") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                return 0;
            }
            let built = if unsafe { lua::is_table(state, -1) } {
                unsafe { to_json(state, -1, 0) }.filter(|tree| tree.is_object() || tree.is_array())
            } else {
                None
            };
            unsafe { lua::lua_settop(state, top) };
            let Some(mut tree) = built else { continue };
            tap_actions(&mut tree, identifier, &key);
            let codes = &mut host::host().code_block_code;
            if codes.len() > 256 {
                codes.clear();
            }
            codes.insert(key.clone(), code.clone());
            *card = AstralRustString::new(tree.to_string().into_bytes());
            return 1;
        }
    }
    0
}

#[unsafe(export_name = "AstralLuaMessageBackground")]
pub unsafe extern "C" fn astral_lua_message_background(
    context: *const AstralMessageBackgroundContext,
    style: *mut AstralMessageBackgroundStyle,
) -> c_int {
    let (Some(context), Some(style)) = (unsafe { context.as_ref() }, unsafe { style.as_mut() }) else {
        return 0;
    };
    let Some(_held) = host::try_lock() else { return busy(-1) };
    if !running_plugins()
        .into_iter()
        .any(|plugin| unsafe { !(*plugin).message_background_decorators.is_empty() })
    {
        return 0;
    }
    let message = snowflake(context.message_id);
    let channel = snowflake(context.channel_id);
    let mut user = snowflake(context.user_id);
    if user.is_empty() {
        let resolved = if channel.is_empty() {
            resolve_channel(0, &message)
        } else {
            channel.clone()
        };
        user = message_author(&resolved, &message);
    }
    for plugin in running_plugins() {
        let decorators = unsafe { &*plugin }.message_background_decorators.clone();
        for reference in decorators {
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 3);
                set_optional(state, "message_id", &message);
                set_optional(state, "author_id", &user);
                set_optional(state, "channel_id", &channel);
            }
            if !host::call(plugin, 1, 1, "message background") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                break;
            }
            let mut found = false;
            if unsafe { lua::is_table(state, -1) } {
                let color = unsafe { patch_color(state, "color") };
                unsafe { lua::get_field(state, -1, "radius") };
                let radius = if unsafe { lua::lua_isnumber(state, -1) } != 0 {
                    unsafe { lua::to_number(state, -1) }
                } else {
                    -1.0
                };
                unsafe { lua::pop(state, 1) };
                let bubble = unsafe { field_flag(state, "bubble") };
                let name_inside =
                    unsafe { field_text(state, "name") }.as_deref().and_then(NamePlacement::parse) == Some(NamePlacement::Inside);
                let time = unsafe { field_text(state, "time") }
                    .as_deref()
                    .and_then(TimePlacement::parse)
                    .unwrap_or_default();
                let reply = unsafe { field_text(state, "reply") }
                    .as_deref()
                    .and_then(ReplyPlacement::parse)
                    .unwrap_or_default();
                let grouping = unsafe { field_text(state, "grouping") }
                    .as_deref()
                    .and_then(BubbleGrouping::parse)
                    .unwrap_or_default();
                if let Some(color) = color
                    && radius.is_finite()
                    && (0.0..=32.0).contains(&radius)
                {
                    style.color = color;
                    style.radius = radius;
                    style.bubble = c_int::from(bubble);
                    style.reply = reply;
                    style.name_inside = c_int::from(name_inside);
                    style.time = time;
                    style.grouping = grouping;
                    style.padding_x = unsafe { patch_number(state, "padding_x", 0.0, 32.0) }.unwrap_or(0.0);
                    style.padding_y = unsafe { patch_number(state, "padding_y", 0.0, 32.0) }.unwrap_or(0.0);
                    style.surface = unsafe { bubble_surface(state) };
                    found = true;
                }
            }
            unsafe { lua::lua_settop(state, top) };
            if found {
                return 1;
            }
        }
        if unsafe { (*plugin).failed } {
            host::stop_plugin(plugin);
        }
    }
    0
}

unsafe fn bubble_surface(state: *mut LuaState) -> BubbleSurface {
    let media_corners = match unsafe { field_text(state, "media_corners") }.as_deref() {
        Some("concentric") => MEDIA_CORNERS_CONCENTRIC,
        Some("flush") => MEDIA_CORNERS_FLUSH,
        Some("reround") => MEDIA_CORNERS_REROUND,
        _ => MEDIA_CORNERS_UNCHANGED,
    };
    let border_width = unsafe { patch_number(state, "border_width", 0.0, 8.0) }.unwrap_or(0.0);
    BubbleSurface {
        blur: unsafe { patch_number(state, "blur", 0.0, 64.0) }.unwrap_or(0.0),
        circular: c_int::from(unsafe { field_text(state, "corner_curve") }.as_deref() == Some("circular")),
        media_corners,
        round_outer: c_int::from(unsafe { field_flag(state, "round_outer") }),
        group_spacing: unsafe { patch_number(state, "group_spacing", 0.0, 32.0) }.unwrap_or(-1.0),
        group_gap: unsafe { patch_number(state, "group_gap", 0.0, 64.0) }.unwrap_or(-1.0),
        roomy: c_int::from(unsafe { field_flag(state, "roomy") }),
        border_color: unsafe { patch_color(state, "border_color") }.unwrap_or(0),
        border_width,
    }
}

fn typing_style(channel: &str, text: &str) -> Option<text_style::TextStyle> {
    if !text_style::wanted() {
        return None;
    }
    let guild = guild_of(channel).unwrap_or_default();
    let named = if guild.is_empty() {
        crate::discord::cache::dm_recipient_named(channel, text)
    } else {
        crate::discord::cache::member_named(&guild, text)
    };
    let user = named.unwrap_or_default();
    let fields = [
        ("text", Field::Text(text)),
        ("user_id", Field::Text(&user)),
        ("channel_id", Field::Text(channel)),
        ("guild_id", Field::Text(&guild)),
    ];
    text_style::style(TextKind::Typing, &fields)
}

fn still_typing_dots_later(channel: String, text: String) {
    crate::support::executor::spawn(move || {
        let _held = host::lock();
        if typing_style(&channel, &text).is_some_and(|style| style.still) {
            crate::wire::names::still_typing_dots();
        }
    });
}

#[unsafe(export_name = "AstralLuaTyping")]
pub unsafe extern "C" fn astral_lua_typing(context: *const AstralNameContext, decoration: *mut AstralMentionDecoration) -> c_int {
    let (Some(context), Some(decoration)) = (unsafe { context.as_ref() }, unsafe { decoration.as_mut() }) else {
        return 0;
    };
    let channel = snowflake(context.channel_id);
    let text = unsafe { c_text(context.text) };
    let Some(_held) = host::try_lock() else {
        still_typing_dots_later(channel, text);
        return busy(0);
    };
    let Some(style) = typing_style(&channel, &text) else {
        return 0;
    };
    decoration.still = c_int::from(style.still);
    if let Some((image, round)) = style.image.zip(style.round)
        && image.starts_with("https://")
    {
        write_text(&mut decoration.image, &image);
        decoration.round = c_int::from(round);
    }
    c_int::from(style.still || !decoration.image().is_empty())
}

#[unsafe(export_name = "AstralLuaNameColor")]
pub unsafe extern "C" fn astral_lua_name_color(context: *const AstralNameContext, color: *mut u32) -> c_int {
    let Some(context) = (unsafe { context.as_ref() }) else { return 0 };
    let Some(_held) = host::try_lock() else { return busy(0) };
    if !text_style::wanted() {
        return 0;
    }
    let channel = snowflake(context.channel_id);
    let Some(guild) = guild_of(&channel) else { return 0 };
    let text = unsafe { c_text(context.text) };
    let mut user = snowflake(context.user_id);
    if user.is_empty() && context.kind == NAME_TYPING {
        let Some(named) = crate::discord::cache::member_named(&guild, &text) else {
            return 0;
        };
        user = named;
    }
    let within = unsafe { c_text(context.within) };
    let fields = [
        ("text", Field::Text(&text)),
        ("user_id", Field::Text(&user)),
        ("channel_id", Field::Text(&channel)),
        ("guild_id", Field::Text(&guild)),
        ("within", Field::Text(&within)),
        ("in_list", Field::Flag(context.in_list != 0)),
    ];
    let Some(found) = text_style::style(TextKind::from_wire(context.kind), &fields).and_then(|style| style.color) else {
        return 0;
    };
    if let Some(color) = unsafe { color.as_mut() } {
        *color = found;
    }
    1
}

const REMEMBERED_TAG_ROWS: usize = 512;
const DECORATION_CAPACITY: usize = 4;
const FRESH_TAGS: std::time::Duration = std::time::Duration::from_secs(30);

struct TagMemory {
    rows: BTreeMap<(u64, u64), (Vec<AstralTag>, std::time::Instant)>,
    order: VecDeque<(u64, u64)>,
}

static TAG_MEMORY: Mutex<TagMemory> = Mutex::new(TagMemory {
    rows: BTreeMap::new(),
    order: VecDeque::new(),
});

fn remember_tags(context: &AstralDecorationContext, tags: &[AstralTag]) {
    let mut memory = TAG_MEMORY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let row = (context.message_id, context.user_id);
    if !memory.rows.contains_key(&row) {
        memory.order.push_back(row);
        if memory.order.len() > REMEMBERED_TAG_ROWS
            && let Some(oldest) = memory.order.pop_front()
        {
            memory.rows.remove(&oldest);
        }
    }
    memory.rows.insert(row, (tags.to_vec(), std::time::Instant::now()));
}

pub fn forget_tags() {
    let mut memory = TAG_MEMORY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    memory.rows.clear();
    memory.order.clear();
}

fn remembered_tags(context: &AstralDecorationContext, tags: &mut [AstralTag], fresh: bool) -> Option<usize> {
    let memory = TAG_MEMORY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (found, stored) = memory.rows.get(&(context.message_id, context.user_id))?;
    if fresh && stored.elapsed() > FRESH_TAGS {
        return None;
    }
    let count = tags.len().min(found.len());
    tags[..count].copy_from_slice(&found[..count]);
    Some(count)
}

struct TagPress<'a> {
    registration: u64,
    message: &'a str,
    user: &'a str,
}

const TAG_PRESS_PREFIX: &str = "astral.tag.";

unsafe fn write_tag_action(state: *mut LuaState, tag: &mut AstralTag, pressed: Option<&TagPress>) {
    let Some(pressed) = pressed else { return };
    let Some(action) = (unsafe { field_text(state, "action") }) else {
        return;
    };
    if action.is_empty() || action.contains(':') || action.len() > 24 {
        return;
    }
    let identifier = format!(
        "{TAG_PRESS_PREFIX}{}:{action}:{}:{}",
        pressed.registration, pressed.message, pressed.user
    );
    write_text(&mut tag.action_id, &identifier);
}

pub fn press_decoration(identifier: &str) -> bool {
    let _held = host::lock();
    let Some(rest) = identifier.strip_prefix(TAG_PRESS_PREFIX) else {
        return false;
    };
    let mut parts = rest.splitn(4, ':');
    let (Some(registration), Some(action), Some(message), Some(user)) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let Ok(registration) = registration.parse::<u64>() else {
        return false;
    };
    for plugin in running_plugins() {
        let Some(press) = (unsafe { &*plugin })
            .decorators
            .iter()
            .find(|decorator| decorator.registration == registration)
            .and_then(|decorator| decorator.press)
        else {
            continue;
        };
        let channel = snowflake(crate::wire::ids::astral_wire_current_channel());
        let guild = guild_of(&channel);
        let state = unsafe { (*plugin).state() };
        let top = unsafe { lua::lua_gettop(state) };
        unsafe {
            lua::push_reference(state, press);
            lua::lua_createtable(state, 0, 4);
            set_text(state, "message_id", message);
            set_optional(state, "user_id", user);
            set_optional(state, "channel_id", &channel);
            if let Some(guild) = &guild {
                set_text(state, "guild_id", guild);
            }
            lua::push_str(state, action);
        }
        if !host::call(plugin, 2, 0, "decoration press") {
            unsafe { lua::lua_settop(state, top) };
            host::fail_and_stop(plugin);
            return true;
        }
        unsafe { lua::lua_settop(state, top) };
        return true;
    }
    false
}

unsafe fn collect_tags(state: *mut LuaState, plugin: &Plugin, tags: &mut [AstralTag], count: &mut usize, pressed: Option<&TagPress>) {
    if !unsafe { lua::is_table(state, -1) } {
        unsafe { lua::pop(state, 1) };
        return;
    }
    let length = unsafe { lua::luaL_len(state, -1) };
    let mut index = 1;
    while index <= length && *count < tags.len() {
        unsafe { lua::lua_rawgeti(state, -1, index) };
        index += 1;
        if unsafe { lua::is_table(state, -1) } {
            let icon = unsafe { field_text(state, "icon") }.and_then(|icon| plugin_icon_uri(plugin, &icon));
            if let Some(icon) = icon {
                let tag = &mut tags[*count];
                *count += 1;
                unsafe { core::ptr::write_bytes(tag as *mut AstralTag, 0, 1) };
                tag.shape = TAG_ICON;
                write_text(&mut tag.icon, &icon);
                unsafe { lua::get_field(state, -1, "tint") };
                if unsafe { lua::lua_isinteger(state, -1) } != 0 {
                    tag.tint = unsafe { lua::to_integer(state, -1) } as u32;
                }
                unsafe { lua::pop(state, 1) };
                if let Some(text) = unsafe { field_text(state, "text") } {
                    write_text(&mut tag.text, &text);
                }
                tag.trailing = u32::from(unsafe { field_flag(state, "trailing") });
                unsafe { write_tag_action(state, tag, pressed) };
                unsafe { lua::pop(state, 1) };
                continue;
            }
            let text = unsafe { field_text(state, "text") }.filter(|text| !text.is_empty());
            if let Some(text) = text {
                let tag = &mut tags[*count];
                *count += 1;
                unsafe { core::ptr::write_bytes(tag as *mut AstralTag, 0, 1) };
                write_text(&mut tag.text, &text);
                unsafe {
                    lua::get_field(state, -1, "color");
                    tag.background = if lua::lua_isinteger(state, -1) != 0 {
                        lua::to_integer(state, -1) as u32
                    } else {
                        0xFF58_65F2
                    };
                    lua::pop(state, 1);
                    lua::get_field(state, -1, "text_color");
                    tag.foreground = if lua::lua_isinteger(state, -1) != 0 {
                        lua::to_integer(state, -1) as u32
                    } else {
                        0xFFFF_FFFF
                    };
                    lua::pop(state, 1);
                    lua::get_field(state, -1, "colors");
                    if lua::is_table(state, -1) {
                        for stop in 1..=3 {
                            lua::lua_rawgeti(state, -1, stop);
                            if lua::lua_isinteger(state, -1) != 0 {
                                tag.gradient[tag.gradient_count as usize] = lua::to_integer(state, -1) as u32;
                                tag.gradient_count += 1;
                            }
                            lua::pop(state, 1);
                        }
                    }
                    lua::pop(state, 1);
                }
                unsafe { write_tag_action(state, tag, pressed) };
                tag.sheen = u32::from(unsafe { field_flag(state, "sheen") });
                tag.joins_badge = u32::from(unsafe { field_flag(state, "joins_badge") });
                tag.trailing = u32::from(unsafe { field_flag(state, "trailing") });
                tag.shape = match unsafe { field_text(state, "shape") }.as_deref() {
                    Some("op") => TAG_ORIGINAL_POSTER,
                    Some("text") => TAG_TEXT,
                    Some("bars") => TAG_BARS,
                    _ => TAG_PILL,
                };
            }
        }
        unsafe { lua::pop(state, 1) };
    }
    unsafe { lua::pop(state, 1) };
}

fn decorate_with_lua(context: &AstralDecorationContext, tags: &mut [AstralTag]) -> usize {
    let message = snowflake(context.message_id);
    let channel = resolve_channel(context.channel_id, &message);
    let mut user = snowflake(context.user_id);
    if user.is_empty() {
        user = message_author(&channel, &message);
    }
    let guild = guild_of(&channel);
    let mut count = 0;
    for plugin in running_plugins() {
        let decorators: Vec<(c_int, Option<u64>)> = unsafe { &*plugin }
            .decorators
            .iter()
            .map(|decorator| (decorator.reference, decorator.press.map(|_| decorator.registration)))
            .collect();
        for (reference, registration) in decorators {
            if count >= tags.len() {
                break;
            }
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 4);
                set_text(state, "message_id", &message);
                set_optional(state, "user_id", &user);
                set_optional(state, "channel_id", &channel);
                if let Some(guild) = &guild {
                    set_text(state, "guild_id", guild);
                }
            }
            if host::call(plugin, 1, 1, "decorate") {
                let pressed = registration.map(|registration| TagPress {
                    registration,
                    message: &message,
                    user: &user,
                });
                unsafe { collect_tags(state, &*plugin, tags, &mut count, pressed.as_ref()) };
            }
            if unsafe { (*plugin).failed } {
                break;
            }
        }
        if unsafe { (*plugin).failed } {
            host::stop_plugin(plugin);
        }
    }
    count
}

#[unsafe(export_name = "AstralLuaDecorate")]
pub unsafe extern "C" fn astral_lua_decorate(context: *const AstralDecorationContext, tags: *mut AstralTag, capacity: usize) -> usize {
    let Some(context) = (unsafe { context.as_ref() }) else { return 0 };
    if tags.is_null() {
        return 0;
    }
    let tags = unsafe { core::slice::from_raw_parts_mut(tags, capacity) };
    if let Some(remembered) = remembered_tags(context, tags, true) {
        return remembered;
    }
    queue_decoration(context);
    if let Some(remembered) = remembered_tags(context, tags, false) {
        return remembered;
    }
    deferred(0)
}

#[derive(Clone, Copy, PartialEq)]
struct QueuedDecoration {
    message: u64,
    user: u64,
    channel: u64,
}

static QUEUED_DECORATIONS: Mutex<Vec<QueuedDecoration>> = Mutex::new(Vec::new());
static DECORATION_WORKER: AtomicBool = AtomicBool::new(false);

fn queue_decoration(context: &AstralDecorationContext) {
    let queued = QueuedDecoration {
        message: context.message_id,
        user: context.user_id,
        channel: context.channel_id,
    };
    let mut queue = QUEUED_DECORATIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !queue.contains(&queued) {
        queue.push(queued);
    }
    drop(queue);
    if !DECORATION_WORKER.swap(true, Ordering::AcqRel) {
        crate::support::executor::spawn(run_queued_decorations);
    }
}

pub fn decorations_queued() -> bool {
    DECORATION_WORKER.load(Ordering::Acquire)
}

fn take_queued_decorations() -> Vec<QueuedDecoration> {
    core::mem::take(&mut *QUEUED_DECORATIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

fn run_queued_decorations() {
    loop {
        let queued = take_queued_decorations();
        if !queued.is_empty() {
            decorate_queued(&queued);
            crate::wire::decorate::mark_authors_learned();
        }
        DECORATION_WORKER.store(false, Ordering::Release);
        let more = !QUEUED_DECORATIONS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty();
        if !more || DECORATION_WORKER.swap(true, Ordering::AcqRel) {
            return;
        }
    }
}

fn decorate_queued(queued: &[QueuedDecoration]) {
    let _held = host::lock();
    for entry in queued {
        let context = AstralDecorationContext {
            prefix: c"message.author:".as_ptr(),
            message_id: entry.message,
            user_id: entry.user,
            channel_id: entry.channel,
        };
        let mut tags = [AstralTag::zeroed(); DECORATION_CAPACITY];
        let count = decorate_with_lua(&context, &mut tags);
        remember_tags(&context, &tags[..count]);
    }
}

pub fn set_menu_message(channel: u64, message: u64) {
    let _held = host::lock();
    let host = host::host();
    host.menu_channel = channel;
    host.menu_message = message;
}

pub fn press_inserted_node(identifier: &str) -> bool {
    press_inserted_node_with(identifier, None)
}

pub fn slide_inserted_node(identifier: &str, value: f64) -> bool {
    press_inserted_node_with(identifier, Some(value))
}

fn press_inserted_node_with(identifier: &str, value: Option<f64>) -> bool {
    let _held = host::lock();
    let Some(rest) = identifier
        .strip_prefix(OVERFLOW_INSERT_PREFIX)
        .or_else(|| identifier.strip_prefix("astral.tap."))
        .or_else(|| identifier.strip_prefix(crate::app::pressable::INSERTED_SLIDER_PREFIX))
    else {
        return false;
    };
    let Some((registration, rest)) = rest.split_once(':') else {
        return false;
    };
    let Some((action, key)) = rest.split_once(':') else { return false };
    if registration.is_empty() || !registration.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let Ok(registration) = registration.parse::<u64>() else {
        return false;
    };
    for plugin in running_plugins() {
        let Some((prefix, kind, press)) = (unsafe { &*plugin })
            .node_inserts
            .iter()
            .find(|entry| entry.identifier == registration && entry.press != NOREF)
            .map(|entry| (entry.prefix.clone(), entry.kind.clone(), entry.press))
        else {
            continue;
        };
        if prefix.starts_with(CODE_PREFIX) {
            let code = host::host().code_block_code.get(key).cloned().unwrap_or_default();
            let (message, index) = match key.rsplit_once('.') {
                Some((message, index)) => (message.to_owned(), index.parse::<i64>().unwrap_or(0)),
                None => (key.to_owned(), 0),
            };
            let channel = snowflake(crate::wire::ids::astral_wire_current_channel());
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, press);
                push_code_target(state, key, &message, &channel, index, &code);
                lua::push_str(state, action);
            }
            if !host::call(plugin, 2, 0, "code block press") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                return true;
            }
            unsafe { lua::lua_settop(state, top) };
            return true;
        }
        let full = std::ffi::CString::new(format!("{prefix}{key}")).unwrap_or_default();
        let kind = std::ffi::CString::new(kind).unwrap_or_default();
        let message = unsafe { crate::wire::patch::astral_wire_message_of(full.as_ptr()) };
        let target = AstralPatchTarget {
            identifier: full.as_ptr(),
            kind: kind.as_ptr(),
            key: prefix.len(),
            message_id: message,
            author_id: 0,
            channel_id: crate::wire::ids::astral_wire_current_channel(),
            parent: core::ptr::null(),
            node: 0,
            checked: -1,
            label: core::ptr::null(),
        };
        let state = unsafe { (*plugin).state() };
        let top = unsafe { lua::lua_gettop(state) };
        unsafe {
            lua::push_reference(state, press);
            push_patch_target(state, &target, prefix.len(), true);
            lua::push_str(state, action);
            if let Some(value) = value {
                lua::lua_pushnumber(state, value);
            }
        }
        if !host::call(plugin, 2 + c_int::from(value.is_some()), 0, "insert press") {
            unsafe { lua::lua_settop(state, top) };
            host::fail_and_stop(plugin);
            return true;
        }
        unsafe { lua::lua_settop(state, top) };
        return true;
    }

    false
}

fn popover_guild(title: &str) -> String {
    let guilds = crate::discord::cache::guilds();
    let matches: Vec<&str> = guilds
        .as_array()
        .into_iter()
        .flatten()
        .filter(|guild| guild.get("name").and_then(Value::as_str) == Some(title))
        .filter_map(|guild| guild.get("id").and_then(Value::as_str))
        .collect();
    if matches.len() == 1 { matches[0].to_owned() } else { String::new() }
}

fn channel_sheet_target(title: &str) -> Option<(String, Option<String>)> {
    let rest = title.strip_prefix("channel:")?;
    let mut parts = rest.split(':');
    let channel = parts.next().filter(|id| crate::discord::cache::snowflake(id))?.to_owned();
    let guild = parts.next().filter(|id| crate::discord::cache::snowflake(id)).map(str::to_owned);
    Some((channel, guild))
}

unsafe fn push_popover(state: *mut LuaState) {
    let host = host::host();
    unsafe {
        lua::lua_createtable(state, 0, 3);
        set_text(state, "title", &host.popover_title);
        set_optional(state, "guild_id", &host.popover_guild);
        set_optional(state, "channel_id", &host.popover_channel);
    }
}

fn popover_action_shows(plugin: *mut Plugin, when: c_int) -> bool {
    if when == NOREF {
        return true;
    }
    let state = unsafe { (*plugin).state() };
    let top = unsafe { lua::lua_gettop(state) };
    unsafe {
        lua::push_reference(state, when);
        push_popover(state);
    }
    if !host::call(plugin, 1, 1, "menu.action when") {
        unsafe { lua::lua_settop(state, top) };
        return false;
    }
    let shows = unsafe { lua::lua_toboolean(state, -1) } != 0;
    unsafe { lua::lua_settop(state, top) };
    shows
}

#[unsafe(export_name = "AstralLuaPopoverMenu")]
pub unsafe extern "C" fn astral_lua_popover_menu(title: *const c_char, entries: *mut AstralMenuEntry, capacity: usize) -> usize {
    if entries.is_null() {
        return 0;
    }
    let Some(_held) = host::try_lock() else { return busy(0) };
    let title = unsafe { c_text(title) };
    let host = host::host();
    if let Some((channel, guild)) = channel_sheet_target(&title) {
        host.popover_title = crate::discord::cache::channel_name(&channel).unwrap_or_default();
        host.popover_guild = guild.unwrap_or_else(|| crate::discord::cache::channel_guild(&channel).unwrap_or_default());
        host.popover_channel = channel;
    } else {
        host.popover_guild = popover_guild(&title);
        host.popover_title = title;
        host.popover_channel = String::new();
    }
    let entries = unsafe { core::slice::from_raw_parts_mut(entries, capacity) };
    let mut count = 0;
    for plugin in running_plugins() {
        let actions: Vec<(String, String, String, bool, c_int)> = unsafe { &*plugin }
            .menu_actions
            .iter()
            .map(|action| {
                (
                    action.tap_identifier(),
                    action.label.clone(),
                    action.icon.clone(),
                    action.danger,
                    action.when,
                )
            })
            .collect();
        for (identifier, label, icon, danger, when) in actions {
            if count >= capacity {
                return count;
            }
            if !popover_action_shows(plugin, when) {
                continue;
            }
            let entry = &mut entries[count];
            count += 1;
            write_text(&mut entry.action_id, &identifier);
            write_text(&mut entry.label, &label);
            write_text(&mut entry.icon, &icon);
            entry.danger = c_int::from(danger);
        }
    }
    count
}

fn press_menu_action(action: u64) -> bool {
    let Some((owner, reference)) = running_plugins().into_iter().find_map(|plugin| {
        unsafe { &*plugin }
            .menu_actions
            .iter()
            .find(|entry| entry.identifier == action)
            .map(|entry| (plugin, entry.reference))
    }) else {
        return false;
    };
    let state = unsafe { (*owner).state() };
    unsafe {
        lua::push_reference(state, reference);
        push_popover(state);
    }
    host::call_or_stop(owner, 1, 0, "menu.action");
    true
}

pub fn press_message_action(identifier: &str) -> bool {
    let _held = host::lock();
    let Some(rest) = identifier
        .strip_prefix(host::OVERLAY_ACTION_PREFIX)
        .or_else(|| identifier.strip_prefix("astral.action."))
    else {
        return false;
    };
    if rest.is_empty() || !rest.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let Ok(action) = rest.parse::<u64>() else { return false };
    if action == 0 {
        return false;
    }
    if press_menu_action(action) {
        return true;
    }
    let (channel_id, message_id) = (host::host().menu_channel, host::host().menu_message);
    if channel_id == 0 || message_id == 0 {
        host::developer_log(&format!("Failed to press message action {action}: no menu message"));
        return false;
    }
    let Some((owner, reference)) = running_plugins().into_iter().find_map(|plugin| {
        unsafe { &*plugin }
            .message_actions
            .iter()
            .find(|entry| entry.identifier == action)
            .map(|entry| (plugin, entry.reference))
    }) else {
        return false;
    };
    let channel = channel_id.to_string();
    let message = message_id.to_string();
    let record = crate::discord::cache::message(&channel, &message);
    if record.is_none() {
        host::developer_log(&format!("Message action {action} found no cached message {message}"));
    }
    let guild = crate::discord::cache::channel_guild(&channel);
    let user = record
        .as_ref()
        .and_then(|record| {
            record
                .get("author")
                .and_then(|author| author.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let state = unsafe { (*owner).state() };
    unsafe {
        lua::push_reference(state, reference);
        lua::lua_createtable(state, 0, 4);
        set_text(state, "message_id", &message);
        set_text(state, "channel_id", &channel);
        set_optional(state, "user_id", &user);
        if let Some(guild) = &guild {
            set_text(state, "guild_id", guild);
        }
    }
    host::call_or_stop(owner, 1, 0, "message.action");
    true
}

fn action_shows(plugin: *mut Plugin, when: c_int) -> Option<Option<String>> {
    if when == NOREF {
        return Some(None);
    }
    let (menu_channel, menu_message) = (host::host().menu_channel, host::host().menu_message);
    if menu_message == 0 {
        return None;
    }
    let message = menu_message.to_string();
    let channel = if menu_channel != 0 {
        Some(menu_channel.to_string())
    } else {
        crate::discord::cache::message_channel(&message)
    };
    let channel = channel.filter(|channel| !channel.is_empty())?;
    let state = unsafe { (*plugin).state() };
    let top = unsafe { lua::lua_gettop(state) };
    unsafe {
        lua::push_reference(state, when);
        lua::lua_createtable(state, 0, 2);
        set_text(state, "message_id", &message);
        set_text(state, "channel_id", &channel);
    }
    if !host::call(plugin, 1, 1, "message.action when") {
        unsafe { lua::lua_settop(state, top) };
        return None;
    }
    let label = (unsafe { lua::lua_type(state, -1) } == lua::TSTRING)
        .then(|| unsafe { lua::to_bytes(state, -1) }.map(|text| String::from_utf8_lossy(text).into_owned()))
        .flatten()
        .filter(|label| !label.is_empty());
    let shows = label.is_some() || unsafe { lua::lua_toboolean(state, -1) } != 0;
    unsafe { lua::lua_settop(state, top) };
    shows.then_some(label)
}

#[unsafe(export_name = "AstralLuaMessageMenu")]
pub unsafe extern "C" fn astral_lua_message_menu(entries: *mut AstralMenuEntry, capacity: usize) -> usize {
    if entries.is_null() {
        return 0;
    }
    let Some(_held) = host::try_lock() else { return busy(0) };
    let entries = unsafe { core::slice::from_raw_parts_mut(entries, capacity) };
    let mut count = 0;
    for plugin in running_plugins() {
        let actions: Vec<(String, String, String, bool, bool, c_int)> = unsafe { &*plugin }
            .message_actions
            .iter()
            .map(|action| {
                (
                    action.tap_identifier(),
                    action.label.clone(),
                    action.icon.clone(),
                    action.danger,
                    action.before_delete,
                    action.when,
                )
            })
            .collect();
        for (identifier, label, icon, danger, before_delete, when) in actions {
            if count >= capacity {
                return count;
            }
            let Some(relabelled) = action_shows(plugin, when) else {
                continue;
            };
            let entry = &mut entries[count];
            count += 1;
            write_text(&mut entry.action_id, &identifier);
            write_text(&mut entry.label, &relabelled.unwrap_or(label));
            write_text(&mut entry.icon, &icon);
            entry.danger = c_int::from(danger);
            entry.before_delete = c_int::from(before_delete);
        }
    }
    count
}

#[unsafe(export_name = "AstralLuaMessageText")]
pub unsafe extern "C" fn astral_lua_message_text(
    message_id: u64,
    text: *mut c_char,
    text_capacity: usize,
    note: *mut c_char,
    note_capacity: usize,
) -> c_int {
    let Some(_held) = host::try_lock() else { return busy(0) };
    let Some((displayed, displayed_note)) = host::host().displayed_texts.get(&message_id).cloned() else {
        return 0;
    };
    unsafe {
        write_raw(text, text_capacity, &displayed);
        write_raw(note, note_capacity, &displayed_note);
    }
    1
}

#[unsafe(export_name = "AstralLuaSendTransform")]
pub unsafe extern "C" fn astral_lua_send_transform(channel_id: u64, text: *const c_char, rewritten: *mut c_char, capacity: usize) -> c_int {
    let content = unsafe { c_text(text) };
    let Some(changed) = crate::lua::host::events::transform_outgoing_message(&snowflake(channel_id), "send", &content) else {
        return 0;
    };
    if changed.len() >= capacity {
        return 0;
    }
    unsafe { write_raw(rewritten, capacity, &changed) };
    1
}
