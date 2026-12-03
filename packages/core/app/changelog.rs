use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::support::crypto::{hex, sha256};
use crate::support::translations::tr;

pub const SHEET: u64 = i64::MAX as u64;
const FILE: &str = "changelog.md";
const SEEN_SETTING: &str = "changelog-seen";
const EMPTY_NOTES: &str = "No user-facing changes";
const CLOSE_ACTION: &str = "close";
const BULLET: &str = "\u{2022} ";

static CHECKED: AtomicBool = AtomicBool::new(false);
static SHOWING: AtomicBool = AtomicBool::new(false);

pub fn showing() -> bool {
    SHOWING.load(Ordering::Acquire)
}

fn notes() -> Option<String> {
    let directory = super::app()?.resources.clone();
    let text = std::fs::read_to_string(std::path::Path::new(&directory).join(FILE)).ok()?;
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn fingerprint(notes: &str) -> String {
    hex(&sha256(notes.as_bytes()))
}

fn run(start: usize, length: usize, style: &str) -> Value {
    json!({ "start": start + 1, "length": length, "style": style })
}

fn styled(line: &str) -> (String, Vec<Value>) {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let next = [("`", "code"), ("**", "bold")]
            .into_iter()
            .filter_map(|(marker, style)| rest.find(marker).map(|at| (at, marker, style)))
            .min_by_key(|(at, _, _)| *at);
        let Some((at, marker, style)) = next else {
            text.push_str(rest);
            break;
        };
        let after = &rest[at + marker.len()..];
        let Some(close) = after.find(marker) else {
            text.push_str(rest);
            break;
        };
        text.push_str(&rest[..at]);
        runs.push(run(text.len(), close, style));
        text.push_str(&after[..close]);
        rest = &after[close + marker.len()..];
    }
    (text, runs)
}

fn bullet(item: &str) -> Value {
    let (body, mut runs) = styled(item);
    let mut text = String::from(BULLET);
    let shift = text.len();
    for run in &mut runs {
        if let Some(start) = run["start"].as_u64() {
            run["start"] = json!(start as usize + shift);
        }
    }
    if let Some((scope, _)) = body.split_once(": ").filter(|(scope, _)| !scope.contains(' ')) {
        runs.push(run(shift, scope.len() + 1, "bold"));
    }
    text.push_str(&body);
    json!({ "type": "text", "text": text, "runs": runs })
}

pub fn items(notes: &str) -> Vec<Value> {
    let mut items = Vec::new();
    for line in notes.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if let Some(heading) = line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#')) {
            if !items.is_empty() {
                items.push(json!({ "type": "spacer", "size": 8 }));
            }
            items.push(json!({ "type": "heading", "text": heading.to_uppercase() }));
            continue;
        }
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            items.push(bullet(item));
            continue;
        }
        let (text, runs) = styled(line);
        items.push(json!({ "type": "text", "text": text, "runs": runs }));
    }
    items
}

fn spec(notes: &str) -> Value {
    json!({
        "title": tr("ASTRAL_WHATS_NEW"),
        "subtitle": format!("astral {}", super::app().map(|app| app.version.clone()).unwrap_or_default()),
        "items": items(notes),
        "footer": [{ "type": "buttons", "buttons": [{ "label": tr("ASTRAL_DONE"), "action": CLOSE_ACTION, "style": "primary" }] }],
    })
}

pub fn open() -> bool {
    let Some(notes) = notes() else { return false };
    let events: super::phoenix_sheets::EventHandler = std::sync::Arc::new(|action: &str, _: &str, ended: bool| {
        if ended {
            closed();
        } else {
            handle_event(action);
        }
    });
    let opened = super::phoenix_sheets::open(SHEET, &spec(&notes), events);
    if opened {
        SHOWING.store(true, Ordering::Release);
        crate::settings::pages::store_value(SEEN_SETTING, json!(fingerprint(&notes)));
    }
    opened
}

pub fn open_if_new() {
    if CHECKED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(notes) = notes().filter(|notes| !notes.starts_with(EMPTY_NOTES)) else {
        return;
    };
    let seen = crate::settings::pages::stored_value(SEEN_SETTING);
    if seen.as_ref().and_then(Value::as_str) == Some(fingerprint(&notes).as_str()) {
        return;
    }
    open();
}

pub fn handle_event(action: &str) {
    if action == CLOSE_ACTION {
        super::phoenix_sheets::close(SHEET);
    }
}

pub fn closed() {
    SHOWING.store(false, Ordering::Release);
    super::star_prompt::show_when_free();
}
