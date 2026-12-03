use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::support::crypto::{hex, sha256};
use crate::support::translations::tr;

pub const SHEET: u64 = i64::MAX as u64;
const FILE: &str = "changelog.md";
const SEEN_SETTING: &str = "changelog-seen";
const EMPTY_NOTES: &str = "No user-facing changes";
const CLOSE_ACTION: &str = "close";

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

const REPOSITORY_URL: &str = "https://github.com/astral-app/astral";
const OPEN_PREFIX: &str = "open:";
const SECTION_GAP: f64 = 14.0;

struct Section {
    icon: &'static str,
    color: &'static str,
}

fn section(heading: &str) -> Section {
    match heading.to_ascii_lowercase().as_str() {
        "added" | "features" => Section {
            icon: "\u{2728}",
            color: "#23A55A",
        },
        "fixed" | "bug fixes" => Section {
            icon: "\u{1F41B}",
            color: "#F0B232",
        },
        "changed" | "improved" => Section {
            icon: "\u{1F527}",
            color: "#5865F2",
        },
        "performance" | "faster" => Section {
            icon: "\u{26A1}",
            color: "#F0B232",
        },
        "removed" => Section {
            icon: "\u{1F5D1}",
            color: "#949BA4",
        },
        "security" => Section {
            icon: "\u{1F512}",
            color: "#F23F43",
        },
        _ => Section {
            icon: "\u{2022}",
            color: "#949BA4",
        },
    }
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

fn pull_request(item: &str) -> (&str, Option<&str>) {
    let trimmed = item.trim_end();
    let Some(body) = trimmed.strip_suffix(')') else {
        return (item, None);
    };
    let Some(open) = body.rfind(" (#") else { return (item, None) };
    let number = &body[open + 3..];
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return (item, None);
    }
    (&body[..open], Some(number))
}

fn bullet(item: &str, color: &str) -> Value {
    let (item, pull) = pull_request(item);
    let (body, mut runs) = styled(item);
    if let Some((scope, _)) = body.split_once(": ").filter(|(scope, _)| !scope.contains(' ')) {
        runs.push(run(0, scope.len() + 1, "bold"));
        runs.push(json!({ "start": 1, "length": scope.len() + 1, "color": "muted" }));
    }
    let mut row = vec![
        json!({ "type": "text", "text": "\u{25CF}", "color": color, "size": 9 }),
        json!({ "type": "text", "text": body, "runs": runs, "grow": true }),
    ];
    if let Some(number) = pull {
        row.push(json!({
            "type": "pill",
            "label": format!("#{number}"),
            "action": format!("{OPEN_PREFIX}{REPOSITORY_URL}/pull/{number}"),
        }));
    }
    json!({ "type": "row", "spacing": 10, "items": row })
}

pub fn items(notes: &str) -> Vec<Value> {
    let mut items = Vec::new();
    let mut color = section("").color;
    for line in notes.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if let Some(heading) = line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#')) {
            let section = section(heading);
            color = section.color;
            if !items.is_empty() {
                items.push(json!({ "type": "spacer", "size": SECTION_GAP }));
            }
            items.push(json!({
                "type": "heading",
                "text": format!("{}  {}", section.icon, heading.to_uppercase()),
                "color": section.color,
            }));
            continue;
        }
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            items.push(bullet(item, color));
            continue;
        }
        let (text, runs) = styled(line);
        items.push(json!({ "type": "text", "text": text, "runs": runs, "color": "muted" }));
    }
    items
}

fn header() -> Vec<Value> {
    let Some(app) = super::app() else { return Vec::new() };
    let mut row = vec![json!({ "type": "text", "text": format!("astral {}", app.version), "color": "muted", "bold": true })];
    if !app.commit.is_empty() && app.commit != "unknown" {
        row.push(json!({
            "type": "pill",
            "label": app.commit,
            "action": format!("{OPEN_PREFIX}{REPOSITORY_URL}/commit/{}", app.commit),
        }));
    }
    vec![json!({ "type": "row", "spacing": 8, "justify": "center", "items": row })]
}

fn spec(notes: &str) -> Value {
    json!({
        "title": tr("ASTRAL_WHATS_NEW"),
        "header": header(),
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
    if let Some(url) = action.strip_prefix(OPEN_PREFIX) {
        super::host::request(super::host::Request::OpenUrl { url });
        return;
    }
    if action == CLOSE_ACTION {
        super::phoenix_sheets::close(SHEET);
    }
}

pub fn closed() {
    SHOWING.store(false, Ordering::Release);
    super::star_prompt::show_when_free();
}
