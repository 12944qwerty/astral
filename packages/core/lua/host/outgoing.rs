use std::sync::Mutex;

use serde_json::{Value, json};

use crate::lua::api as lua;
use crate::lua::enums::Event;
use crate::lua::host::{self as host, Plugin};
use crate::lua::json::{push_json_protected, to_json};

const IDENTIFY: i64 = 2;
const PRESENCE: i64 = 3;
const RESUME: i64 = 6;

static LAST_PRESENCE: Mutex<Option<Value>> = Mutex::new(None);

#[derive(Debug, PartialEq)]
enum Outcome {
    Keep,
    Replace(Value),
    Drop,
}

fn remember_presence(presence: &Value) {
    if presence.is_object() {
        *LAST_PRESENCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(presence.clone());
    }
}

pub fn last_presence() -> Option<Value> {
    LAST_PRESENCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

fn wanted_by(plugin: *mut Plugin, op: &str) -> Vec<i32> {
    let plugin = unsafe { &*plugin };
    if !plugin.running() {
        return Vec::new();
    }
    plugin
        .event_callbacks
        .values()
        .filter(|callback| callback.event == Event::GatewaySend && (callback.types.is_empty() || callback.types.contains(op)))
        .map(|callback| callback.reference)
        .collect()
}

fn run_subscribers(op: i64, data: Value) -> Outcome {
    let name = op.to_string();
    let mut current = data;
    let mut changed = false;
    let _held = host::lock();
    for plugin in host::plugins() {
        for reference in wanted_by(plugin, &name) {
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            let pushed = unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 2);
                lua::lua_pushinteger(state, op);
                lua::set_field(state, -2, "op");
                push_json_protected(state, &current, 0)
            };
            if !pushed {
                unsafe { lua::lua_settop(state, top) };
                continue;
            }
            unsafe { lua::set_field(state, -2, "data") };
            if !host::call_or_stop(plugin, 1, 1, Event::GatewaySend.value()) {
                break;
            }
            if unsafe { lua::lua_type(state, -1) == lua::TBOOLEAN && lua::lua_toboolean(state, -1) == 0 } {
                unsafe { lua::lua_settop(state, top) };
                return Outcome::Drop;
            }
            if unsafe { lua::is_table(state, -1) }
                && let Some(replaced) = unsafe { to_json(state, -1, 0) }
            {
                current = replaced;
                changed = true;
            }
            unsafe { lua::lua_settop(state, top) };
        }
    }
    if changed { Outcome::Replace(current) } else { Outcome::Keep }
}

pub fn process_outgoing_gateway(message: &[u8]) -> Option<String> {
    let mut frame: Value = serde_json::from_slice(message).ok().filter(Value::is_object)?;
    let op = frame.get("op").and_then(Value::as_i64)?;
    match op {
        RESUME => None,
        IDENTIFY => {
            let presence = frame.pointer("/d/presence")?.clone();
            remember_presence(&presence);
            let Outcome::Replace(replaced) = run_subscribers(PRESENCE, presence) else {
                return None;
            };
            frame["d"]["presence"] = replaced;
            Some(frame.to_string())
        }
        _ => {
            let data = frame.get("d").cloned().unwrap_or(Value::Null);
            if op == PRESENCE {
                remember_presence(&data);
            }
            match run_subscribers(op, data) {
                Outcome::Keep => None,
                Outcome::Drop => Some(String::new()),
                Outcome::Replace(replaced) => {
                    frame["d"] = replaced;
                    Some(frame.to_string())
                }
            }
        }
    }
}

pub fn resend_presence() -> bool {
    let Some(presence) = last_presence() else {
        return false;
    };
    let frame = json!({"op": PRESENCE, "d": presence}).to_string();
    host::platform_flag("sendGateway", &json!([frame]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identify_presence_is_remembered_without_subscribers() {
        let identify = br#"{"op":2,"d":{"token":"secret","presence":{"status":"online","activities":[],"since":0,"afk":false}}}"#;
        assert_eq!(process_outgoing_gateway(identify), None);
        assert_eq!(
            last_presence().and_then(|presence| presence["status"].as_str().map(str::to_owned)),
            Some("online".into())
        );
    }

    #[test]
    fn resume_and_garbage_pass_through() {
        assert_eq!(process_outgoing_gateway(br#"{"op":6,"d":{"token":"secret"}}"#), None);
        assert_eq!(process_outgoing_gateway(b"not json"), None);
        assert_eq!(process_outgoing_gateway(br#"{"op":1,"d":42}"#), None);
    }
}
