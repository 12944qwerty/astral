use std::io::Write;

use serde_json::Value;

use super::host::{self, Request};
use super::reports;
use super::state::{Platform, app};

const LOG_LIMIT: usize = 512 << 10;
const STATE_LIMIT: u64 = 256 << 10;
const PRIVATE_STATE: [&str; 3] = ["settings.toml", "plugin-storage.sqlite", "dev-pairing-code"];

pub fn environment() -> Value {
    let mut environment = reports::environment();
    environment["plugin_list"] = crate::lua::host::plugin_list();
    environment
}

fn sanitized(text: &str) -> String {
    crate::diagnostics::privacy::sanitize(text.as_bytes())
}

fn newest(text: String) -> String {
    if text.len() <= LOG_LIMIT {
        return text;
    }
    let start = text.len() - LOG_LIMIT;
    let start = text[start..].find('\n').map_or(start, |offset| start + offset + 1);
    text[start..].to_owned()
}

fn state_files(state: &str) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(state) else { return Vec::new() };
    let mut files: Vec<(String, String)> = entries
        .flatten()
        .filter(|entry| {
            entry
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= STATE_LIMIT)
        })
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if PRIVATE_STATE.iter().any(|private| name.starts_with(private)) {
                return None;
            }
            let text = std::fs::read_to_string(entry.path()).ok()?;
            Some((name, sanitized(&text)))
        })
        .collect();
    files.sort();
    files
}

fn entitlements() -> Option<String> {
    let facts: Value = host::request(Request::EnvironmentFacts)
        .into_text()
        .and_then(|text| serde_json::from_str(&text).ok())?;
    let blob = crate::lua::host::install::decode_base64(facts.get("kernelEntitlements")?.as_str()?)?;
    let plist = crate::diagnostics::macho::entitlements_from_blob(&blob)?;
    Some(String::from_utf8_lossy(&plist).into_owned())
}

fn toml_text(value: &Value) -> Option<String> {
    crate::settings::store::without_nulls(value).and_then(|value| toml::to_string_pretty(&value).ok())
}

pub fn archive(environment: &Value) -> Option<Vec<u8>> {
    let current = app()?;
    let mut files: Vec<(String, String)> = vec![
        ("debug-info.toml".into(), toml_text(environment)?),
        (
            "logs/astral.log".into(),
            newest(sanitized(&crate::support::dev_server::log_lines().join("\n"))),
        ),
        (
            "plugins.toml".into(),
            toml_text(&serde_json::json!({ "plugins": crate::lua::host::plugins_json() }))?,
        ),
    ];
    for (name, text) in state_files(&current.state) {
        files.push((format!("state/{name}"), text));
    }
    for (index, report) in reports::list().as_array().into_iter().flatten().enumerate() {
        if let Some(detail) = report.get("detail").and_then(Value::as_str).filter(|detail| !detail.is_empty()) {
            files.push((format!("crashes/{index}.txt"), sanitized(detail)));
        }
    }
    if current.platform == Platform::Ios
        && let Some(entitlements) = entitlements()
    {
        files.push(("Entitlements.xml".into(), entitlements));
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in files {
        zip.start_file(name, options).ok()?;
        zip.write_all(text.as_bytes()).ok()?;
    }
    zip.finish().ok().map(std::io::Cursor::into_inner)
}
