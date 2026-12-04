use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{Map, Value, json};

use crate::lua::host::http::{HttpRequest, HttpResponse};

const CAPACITY: usize = 300;
const PREVIEW_BYTES: usize = 4096;
const MASK: &str = "•••";
const SECRET_HEADERS: [&str; 6] = [
    "authorization",
    "cookie",
    "set-cookie",
    "x-super-properties",
    "x-fingerprint",
    "x-captcha-key",
];
const SECRET_FIELDS: [&str; 10] = [
    "token",
    "password",
    "authorization",
    "ticket",
    "code",
    "secret",
    "captcha_key",
    "new_password",
    "email",
    "phone",
];
const SECRET_QUERY: [&str; 4] = ["token", "code", "ticket", "signature"];

static RECORDING: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
static ENTRIES: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());

pub fn recording() -> bool {
    RECORDING.load(Ordering::Relaxed)
}

pub fn set_recording(on: bool) {
    RECORDING.store(on, Ordering::Relaxed);
}

pub fn clear() {
    entries().clear();
}

fn entries() -> std::sync::MutexGuard<'static, VecDeque<Value>> {
    ENTRIES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn secret(name: &str, list: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    list.iter().any(|secret| name == *secret || name.ends_with(&format!("_{secret}")))
}

pub fn mask_headers(headers: &[(String, String)]) -> Value {
    Value::Array(
        headers
            .iter()
            .map(|(name, value)| {
                let shown = if secret(name, &SECRET_HEADERS) { MASK } else { value.as_str() };
                json!([name, shown])
            })
            .collect(),
    )
}

pub fn mask_url(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let masked: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, _)) if secret(key, &SECRET_QUERY) => format!("{key}={MASK}"),
            _ => pair.to_owned(),
        })
        .collect();
    format!("{base}?{}", masked.join("&"))
}

pub fn mask_json(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                if secret(key, &SECRET_FIELDS) && !child.is_null() {
                    *child = Value::String(MASK.into());
                } else {
                    mask_json(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(mask_json),
        _ => {}
    }
}

pub fn preview(body: &[u8]) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    if let Ok(mut parsed) = serde_json::from_slice::<Value>(body) {
        mask_json(&mut parsed);
        let text = parsed.to_string();
        if text.len() <= PREVIEW_BYTES {
            return parsed;
        }
        return Value::String(format!("{}…", truncated(&text)));
    }
    match std::str::from_utf8(body) {
        Ok(text) if text.len() > PREVIEW_BYTES => Value::String(format!("{}…", truncated(text))),
        Ok(text) => Value::String(text.to_owned()),
        Err(_) => Value::String(format!("{} bytes of binary data", body.len())),
    }
}

fn truncated(text: &str) -> &str {
    let mut end = PREVIEW_BYTES.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub fn begin(request: &HttpRequest, outcome: &str) -> u64 {
    if !recording() {
        return 0;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("startedMs".into(), json!(crate::support::bridge::epoch_ms()));
    entry.insert(
        "method".into(),
        json!(if request.method.is_empty() {
            "GET"
        } else {
            request.method.as_str()
        }),
    );
    entry.insert("url".into(), json!(mask_url(&request.url)));
    entry.insert("requestHeaders".into(), mask_headers(&request.headers));
    entry.insert("requestBytes".into(), json!(request.body.len()));
    entry.insert("request".into(), preview(&request.body));
    entry.insert("outcome".into(), json!(outcome));
    let mut entries = entries();
    while entries.len() >= CAPACITY {
        entries.pop_front();
    }
    entries.push_back(Value::Object(entry));
    id
}

pub fn finish(id: u64, response: &HttpResponse) {
    if id == 0 {
        return;
    }
    let mut entries = entries();
    let Some(entry) = entries.iter_mut().rev().find(|entry| entry["id"] == json!(id)) else {
        return;
    };
    let started = entry["startedMs"].as_i64().unwrap_or_default();
    entry["status"] = json!(response.status);
    entry["durationMs"] = json!(crate::support::bridge::epoch_ms() - started);
    entry["responseHeaders"] = mask_headers(&response.headers);
    entry["responseBytes"] = json!(response.body.len());
    entry["response"] = preview(&response.body);
}

pub fn list(after: u64) -> Value {
    Value::Array(
        entries()
            .iter()
            .filter(|entry| entry["id"].as_u64().unwrap_or_default() > after)
            .cloned()
            .collect(),
    )
}

pub fn status() -> Value {
    json!({ "recording": recording(), "entries": entries().len() })
}
