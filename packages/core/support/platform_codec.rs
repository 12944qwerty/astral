use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub enum Argument {
    Null,
    Flag(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Json(String),
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub enum Reply {
    Missing,
    Threw,
    Value(Argument),
}

fn argument(value: &Value) -> Argument {
    match value {
        Value::Null => Argument::Null,
        Value::Bool(flag) => Argument::Flag(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => Argument::Integer(integer),
            None => Argument::Number(number.as_f64().unwrap_or_default()),
        },
        Value::String(text) => Argument::Text(text.clone()),
        Value::Array(_) | Value::Object(_) => Argument::Json(value.to_string()),
    }
}

fn value(argument: Argument) -> Value {
    match argument {
        Argument::Null => Value::Null,
        Argument::Flag(flag) => Value::Bool(flag),
        Argument::Integer(integer) => Value::from(integer),
        Argument::Number(number) => serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number),
        Argument::Text(text) => Value::String(text),
        Argument::Json(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
    }
}

pub fn encode_arguments(arguments: &Value) -> Vec<u8> {
    let list: Vec<Argument> = match arguments {
        Value::Array(items) => items.iter().map(argument).collect(),
        other => vec![argument(other)],
    };
    postcard::to_stdvec(&list).unwrap_or_default()
}

pub fn decode_arguments(bytes: &[u8]) -> Value {
    let list: Vec<Argument> = postcard::from_bytes(bytes).unwrap_or_default();
    Value::Array(list.into_iter().map(value).collect())
}

pub fn encode_reply(reply: &Value) -> Vec<u8> {
    let reply = if reply.get("missing").and_then(Value::as_bool) == Some(true) {
        Reply::Missing
    } else if reply.get("threw").and_then(Value::as_bool) == Some(true) {
        Reply::Threw
    } else {
        Reply::Value(argument(reply.get("value").unwrap_or(&Value::Null)))
    };
    postcard::to_stdvec(&reply).unwrap_or_default()
}

pub fn decode_reply(bytes: &[u8]) -> Reply {
    postcard::from_bytes(bytes).unwrap_or(Reply::Value(Argument::Null))
}

pub fn reply_value(argument: Argument) -> Value {
    value(argument)
}
