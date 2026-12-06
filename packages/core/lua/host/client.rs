use serde_json::{Map, Value, json};

use super::api::{Outcome, push_flag, require_internal};
use crate::app::host::{self, Reply, Request};
use crate::app::inspector;
use crate::diagnostics::disk_full;
use crate::support::image_cache;
use crate::lua::api::{self as lua, LuaState};
use crate::lua::json::push_json;

fn snake_case(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    for character in key.chars() {
        if character.is_ascii_uppercase() {
            out.push('_');
            out.push(character.to_ascii_lowercase());
        } else {
            out.push(character);
        }
    }
    out
}

pub fn snake_keys(entry: &Value) -> Value {
    match entry {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (snake_case(key), value.clone()))
                .collect::<Map<String, Value>>(),
        ),
        other => other.clone(),
    }
}

fn app_icon_state() -> Value {
    match host::request(Request::AppIcons) {
        Reply::Text(Some(text)) => serde_json::from_str(&text).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

pub unsafe fn app_icons(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.app_icons") }?;
    let current = app_icon_state();
    let icons = json!({
        "supported": current["supported"].as_bool().unwrap_or(false),
        "current": current["current"].as_str().unwrap_or_default(),
        "icons": current["icons"].as_array().cloned().unwrap_or_default(),
    });
    unsafe { push_json(state, &icons, 0) };
    Ok(1)
}

pub unsafe fn set_app_icon(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.set_app_icon") }?;
    let name = unsafe { super::api::opt_text(state, 1, "") }?;
    unsafe { push_flag(state, host::request(Request::SetAppIcon { name: &name }).flag()) }
}

pub unsafe fn set_cutout(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.set_cutout") }?;
    let visible = unsafe { lua::lua_toboolean(state, 1) } != 0;
    unsafe { push_flag(state, host::request(Request::SetCutout { visible }).flag()) }
}

pub unsafe fn network_recording(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.network_recording") }?;
    unsafe { push_flag(state, inspector::recording()) }
}

pub unsafe fn set_network_recording(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.set_network_recording") }?;
    inspector::set_recording(unsafe { lua::lua_toboolean(state, 1) } != 0);
    Ok(0)
}

pub unsafe fn network_requests(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.network_requests") }?;
    let entries: Vec<Value> = inspector::list(0)
        .as_array()
        .map(|entries| entries.iter().map(snake_keys).collect())
        .unwrap_or_default();
    unsafe { push_json(state, &Value::Array(entries), 0) };
    Ok(1)
}

pub unsafe fn clear_network(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.clear_network") }?;
    inspector::clear();
    Ok(0)
}

pub fn storage_state() -> Value {
    let free = image_cache::directory().and_then(|directory| disk_full::free_bytes(directory));
    let failure = disk_full::latest_failure();
    json!({
        "free": free,
        "low": disk_full::is_low(free),
        "threshold": disk_full::LOW_STORAGE_BYTES,
        "failed_at": failure.as_ref().map(|(at, _)| *at),
        "failed_file": failure.map(|(_, file)| file),
    })
}

pub unsafe fn storage(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.storage") }?;
    unsafe { push_json(state, &storage_state(), 0) };
    Ok(1)
}

pub unsafe fn packs(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.packs") }?;
    unsafe { push_json(state, &crate::settings::pages::pack_state(), 0) };
    Ok(1)
}

pub unsafe fn select_pack(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.select_pack") }?;
    let kind = unsafe { super::api::check_text(state, 1) }?;
    let id = unsafe { super::api::opt_text(state, 2, "") }?;
    unsafe { push_flag(state, crate::settings::pages::select_pack(&kind, &id)) }
}

pub unsafe fn set_emoji_animated(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.set_emoji_animated") }?;
    crate::settings::pages::set_emoji_animated(unsafe { lua::lua_toboolean(state, 1) } != 0);
    Ok(0)
}

pub unsafe fn import_unbound_theme(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.client.import_unbound_theme") }?;
    crate::settings::pages::import_unbound_theme();
    Ok(0)
}
