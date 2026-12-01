use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::lua::host::install::{decode_base64, encode_base64};
use crate::lua::protobuf::{set_varint_path_created, valid_path};

const MAX_OVERRIDES: usize = 64;
const MAX_DISPATCHED: usize = 8;
const USER_SETTINGS_TYPE: i64 = 1;

#[derive(Default)]
struct State {
    overrides: BTreeMap<(String, Vec<u32>), u64>,
    original: Option<String>,
    dispatched: HashSet<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = state();
    work(guard.get_or_insert_with(State::default))
}

pub fn set(plugin: &str, path: Vec<u32>, value: u64) -> Result<bool, String> {
    if !valid_path(&path) {
        return Err("setting paths are 1 to 16 positive field numbers".into());
    }
    with(|state| {
        let key = (plugin.to_owned(), path);
        if state.overrides.get(&key) == Some(&value) {
            return Ok(false);
        }
        if !state.overrides.contains_key(&key) && state.overrides.len() >= MAX_OVERRIDES {
            return Err(format!("at most {MAX_OVERRIDES} setting overrides"));
        }
        state.overrides.insert(key, value);
        Ok(true)
    })
}

pub fn clear(plugin: &str, path: &[u32]) -> bool {
    with(|state| state.overrides.remove(&(plugin.to_owned(), path.to_vec())).is_some())
}

pub fn clear_plugin(plugin: &str) -> bool {
    with(|state| {
        let before = state.overrides.len();
        state.overrides.retain(|(owner, _), _| owner != plugin);
        state.overrides.len() != before
    })
}

pub fn active() -> bool {
    with(|state| !state.overrides.is_empty())
}

fn apply(state: &State, proto: &str) -> Option<String> {
    if state.overrides.is_empty() {
        return None;
    }
    let mut bytes = decode_base64(proto)?;
    let mut changed = false;
    for ((_, path), value) in &state.overrides {
        let (updated, field_changed, _) = set_varint_path_created(&bytes, path, *value)?;
        bytes = updated;
        changed |= field_changed;
    }
    changed.then(|| encode_base64(&bytes))
}

fn settings_proto<'a>(kind: &str, data: &'a mut Value) -> Option<(&'a mut Value, bool)> {
    match kind {
        "READY" => data
            .get_mut("user_settings_proto")
            .filter(|proto| proto.is_string())
            .map(|proto| (proto, true)),
        "USER_SETTINGS_PROTO_UPDATE" => {
            let full = data.get("partial").and_then(Value::as_bool) != Some(true);
            let settings = data.get_mut("settings")?;
            if settings.get("type").and_then(Value::as_i64) != Some(USER_SETTINGS_TYPE) {
                return None;
            }
            settings
                .get_mut("proto")
                .filter(|proto| proto.is_string())
                .map(|proto| (proto, full))
        }
        _ => None,
    }
}

pub fn rewrite_event(kind: &str, data: &mut Value) -> bool {
    let Some((proto, full)) = settings_proto(kind, data) else {
        return false;
    };
    let Some(text) = proto.as_str().map(str::to_owned) else {
        return false;
    };
    with(|state| {
        let own = state.dispatched.remove(&text);
        if full && !own {
            state.original = Some(text.clone());
        }
        match apply(state, &text) {
            Some(applied) => {
                *proto = Value::String(applied);
                true
            }
            None => false,
        }
    })
}

pub fn redispatch() -> bool {
    let message = with(|state| {
        let original = state.original.clone()?;
        let proto = apply(state, &original).unwrap_or(original);
        if state.dispatched.len() >= MAX_DISPATCHED {
            state.dispatched.clear();
        }
        state.dispatched.insert(proto.clone());
        Some(
            json!({
                "op": 0,
                "t": "USER_SETTINGS_PROTO_UPDATE",
                "s": null,
                "d": { "partial": false, "settings": { "type": USER_SETTINGS_TYPE, "proto": proto } },
            })
            .to_string(),
        )
    });
    message.is_some_and(|message| crate::lua::host::platform_flag("dispatchGateway", &json!([message])))
}
