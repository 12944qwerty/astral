use serde_json::{Map, Value, json};

use super::api::{Outcome, check_text, opt_text, push_flag, require_internal};
use crate::lua::api::{self as lua, LuaState};
use crate::lua::json::{push_json, to_json};
use crate::wire::{host_names, host_send};

pub unsafe fn call(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.phoenix.call") }?;
    let module = unsafe { check_text(state, 1) }?;
    let method = unsafe { check_text(state, 2) }?;
    let arguments = if unsafe { lua::lua_type(state, 3) } <= lua::TNIL {
        Value::Null
    } else {
        unsafe { to_json(state, 3, 0) }.ok_or("astral.phoenix.call: arguments must be JSON-like")?
    };
    let body = unsafe { opt_text(state, 4, "") }?;
    match host_send::call_json(&format!("{module}.{method}"), &arguments, body.as_bytes()) {
        Ok(()) => unsafe { push_flag(state, true) },
        Err(error) => {
            unsafe { lua::lua_pushboolean(state, 0) };
            unsafe { lua::push_str(state, &error) };
            Ok(2)
        }
    }
}

pub unsafe fn methods(state: *mut LuaState) -> Outcome {
    unsafe { require_internal(state, "astral.phoenix.methods") }?;
    let filter = unsafe { opt_text(state, 1, "") }?;
    let names: Map<String, Value> = host_names::matching(&filter)
        .into_iter()
        .map(|(name, number)| (name, json!(number)))
        .collect();
    unsafe { push_json(state, &Value::Object(names), 0) };
    Ok(1)
}
