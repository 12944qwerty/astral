use core::ffi::c_int;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::host_names;
use super::tag::Tag;

const CALL_KIND: u8 = 1;

pub type Invoker = unsafe extern "C" fn(*const u8, usize) -> c_int;

static INVOKER: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Debug, PartialEq)]
pub enum HostValue {
    Null,
    Bool(bool),
    Int(i32),
    Long(i64),
    Double(f64),
    Text(String),
    List(Vec<HostValue>),
    Fields(Vec<(u16, HostValue)>),
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_host_calls_set_invoker(invoker: Option<Invoker>) {
    INVOKER.store(invoker.map_or(0, |invoker| invoker as usize), Ordering::Release);
}

fn invoker() -> Option<Invoker> {
    let raw = INVOKER.load(Ordering::Acquire);
    (raw != 0).then(|| unsafe { core::mem::transmute::<usize, Invoker>(raw) })
}

fn put_length(out: &mut Vec<u8>, length: usize) {
    out.extend_from_slice(&u32::try_from(length).unwrap_or(u32::MAX).to_le_bytes());
}

pub fn encode_value(out: &mut Vec<u8>, value: &HostValue) {
    match value {
        HostValue::Null => out.push(Tag::Null as u8),
        HostValue::Bool(flag) => out.push(Tag::flag(*flag) as u8),
        HostValue::Int(number) => {
            out.push(Tag::Int as u8);
            out.extend_from_slice(&number.to_le_bytes());
        }
        HostValue::Long(number) => {
            out.push(Tag::Long as u8);
            out.extend_from_slice(&number.to_le_bytes());
        }
        HostValue::Double(number) => {
            out.push(Tag::Double as u8);
            out.extend_from_slice(&number.to_le_bytes());
        }
        HostValue::Text(text) => {
            out.push(Tag::String as u8);
            put_length(out, text.len());
            out.extend_from_slice(text.as_bytes());
        }
        HostValue::List(items) => {
            out.push(Tag::Array as u8);
            put_length(out, items.len());
            for item in items {
                encode_value(out, item);
            }
        }
        HostValue::Fields(fields) => {
            out.push(Tag::Map as u8);
            put_length(out, fields.len());
            for (key, item) in fields {
                out.extend_from_slice(&key.to_le_bytes());
                encode_value(out, item);
            }
        }
    }
}

pub fn encode_call(module: u16, method: u16, arguments: &HostValue, body: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::new();
    encode_value(&mut encoded, arguments);
    let mut frame = Vec::with_capacity(16 + encoded.len() + body.len());
    frame.extend_from_slice(&[CALL_KIND, 0]);
    frame.extend_from_slice(&module.to_le_bytes());
    frame.extend_from_slice(&method.to_le_bytes());
    frame.extend_from_slice(&[0; 6]);
    put_length(&mut frame, encoded.len());
    frame.extend_from_slice(&encoded);
    frame.extend_from_slice(body);
    frame
}

fn number_of(name: &str) -> Result<u16, String> {
    host_names::number(name).ok_or_else(|| format!("Phoenix has no host name {name}"))
}

pub fn named_fields(fields: Vec<(String, HostValue)>) -> Result<HostValue, String> {
    fields
        .into_iter()
        .map(|(name, value)| Ok((number_of(&name)?, value)))
        .collect::<Result<Vec<_>, String>>()
        .map(HostValue::Fields)
}

fn method_frame(method: &str, arguments: &HostValue, body: &[u8]) -> Result<Vec<u8>, String> {
    if !host_names::loaded() {
        return Err("Phoenix's host names are not resolved yet".into());
    }
    let (module, _) = method
        .split_once('.')
        .ok_or_else(|| format!("{method} is not Module.method"))?;
    Ok(encode_call(number_of(module)?, number_of(method)?, arguments, body))
}

pub fn frame(method: &str, fields: Vec<(String, HostValue)>) -> Result<Vec<u8>, String> {
    method_frame(method, &named_fields(fields)?, &[])
}

pub fn send_frame(method: &str, frame: &[u8]) -> Result<(), String> {
    super::host_log::record(frame, "astral");
    let invoke = invoker().ok_or_else(|| "Phoenix's host bridge is not up yet".to_owned())?;
    if unsafe { invoke(frame.as_ptr(), frame.len()) } == 0 {
        return Err(format!("Phoenix did not take the {method} call"));
    }
    Ok(())
}

pub fn call(method: &str, fields: Vec<(String, HostValue)>) -> Result<(), String> {
    send_frame(method, &frame(method, fields)?)
}

pub fn call_value(method: &str, arguments: &HostValue, body: &[u8]) -> Result<(), String> {
    send_frame(method, &method_frame(method, arguments, body)?)
}

pub fn from_json(value: &serde_json::Value) -> Result<HostValue, String> {
    Ok(match value {
        serde_json::Value::Null => HostValue::Null,
        serde_json::Value::Bool(flag) => HostValue::Bool(*flag),
        serde_json::Value::Number(number) => match number.as_i64() {
            Some(whole) => i32::try_from(whole).map_or(HostValue::Long(whole), HostValue::Int),
            None => HostValue::Double(number.as_f64().unwrap_or_default()),
        },
        serde_json::Value::String(text) => HostValue::Text(text.clone()),
        serde_json::Value::Array(items) => {
            HostValue::List(items.iter().map(from_json).collect::<Result<_, _>>()?)
        }
        serde_json::Value::Object(fields) => named_fields(
            fields
                .iter()
                .map(|(name, value)| Ok((name.clone(), from_json(value)?)))
                .collect::<Result<Vec<_>, String>>()?,
        )?,
    })
}

pub fn call_json(method: &str, arguments: &serde_json::Value, body: &[u8]) -> Result<(), String> {
    call_value(method, &from_json(arguments)?, body)
}
