use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use super::host::{self, Request};
use crate::support::translations::{tr, tr_with};

pub const SHEET: u64 = super::changelog::SHEET - 1;
const SHOWN_SETTING: &str = "star-prompt-shown";
const REPOSITORY: &str = "astral-app/astral";
const REPOSITORY_URL: &str = "https://github.com/astral-app/astral";
const STAR_ACTION: &str = "star";
const CLOSE_ACTION: &str = "close";
const STARRED_PAGES: u32 = 5;
const PAGE_SIZE: usize = 100;
const MAX_LOGIN_LENGTH: usize = 39;
const HTTP_OK: i32 = 200;

static CHECKED: AtomicBool = AtomicBool::new(false);
static WAITING: AtomicBool = AtomicBool::new(false);
static STARS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
const STAR_COLOR: &str = "#F0B232";

fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= MAX_LOGIN_LENGTH
        && !login.starts_with('-')
        && login.chars().all(|character| character.is_ascii_alphanumeric() || character == '-')
}

pub fn github_login(accounts: &[Value]) -> Option<String> {
    accounts
        .iter()
        .filter(|account| account.get("type").and_then(Value::as_str) == Some("github"))
        .find_map(|account| account.get("name").and_then(Value::as_str))
        .filter(|login| valid_login(login))
        .map(str::to_owned)
}

pub fn starred_in(page: &[Value]) -> bool {
    page.iter().any(|repository| {
        repository
            .get("full_name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.eq_ignore_ascii_case(REPOSITORY))
    })
}

fn has_starred(login: &str) -> Option<bool> {
    for page in 1..=STARRED_PAGES {
        let url = format!("https://api.github.com/users/{login}/starred?per_page={PAGE_SIZE}&page={page}");
        let (status, body) = crate::network::http::fetch(&url);
        if status != HTTP_OK {
            return None;
        }
        let repositories: Vec<Value> = serde_json::from_slice(&body).ok()?;
        if starred_in(&repositories) {
            return Some(true);
        }
        if repositories.len() < PAGE_SIZE {
            return Some(false);
        }
    }
    None
}

fn star_count() -> Option<u64> {
    let (status, body) = crate::network::http::fetch(&format!("https://api.github.com/repos/{REPOSITORY}"));
    if status != HTTP_OK {
        return None;
    }
    serde_json::from_slice::<Value>(&body).ok()?.get("stargazers_count")?.as_u64()
}

fn shown() -> bool {
    crate::settings::pages::stored_value(SHOWN_SETTING).and_then(|value| value.as_bool()) == Some(true)
}

pub fn note_accounts(accounts: &[Value]) {
    if shown() || CHECKED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(login) = github_login(accounts) else {
        return;
    };
    crate::support::executor::spawn(move || {
        if has_starred(&login) == Some(false) {
            if let Some(count) = star_count() {
                let _ = STARS.set(count);
            }
            WAITING.store(true, Ordering::Release);
            show_when_free();
        }
    });
}

pub fn spec(stars: Option<u64>) -> Value {
    let mut items = vec![
        json!({ "type": "text", "text": "\u{2605}", "size": 56, "color": STAR_COLOR, "align": "center" }),
        json!({ "type": "text", "text": tr("ASTRAL_STAR_TITLE"), "size": 22, "bold": true, "align": "center" }),
        json!({ "type": "text", "text": tr("ASTRAL_STAR_BODY"), "color": "muted", "align": "center" }),
    ];
    if let Some(count) = stars.filter(|count| *count > 0) {
        items.push(json!({
            "type": "text",
            "text": tr_with("ASTRAL_STAR_COUNT", &[("count", count.to_string())]),
            "size": 13,
            "color": STAR_COLOR,
            "bold": true,
            "align": "center",
        }));
    }
    json!({
        "compact": true,
        "items": items,
        "footer": [{ "type": "buttons", "direction": "column", "buttons": [
            { "label": tr("ASTRAL_STAR_BUTTON"), "action": STAR_ACTION, "style": "primary" },
            { "label": tr("ASTRAL_NOT_NOW"), "action": CLOSE_ACTION },
        ] }],
    })
}

pub fn show_when_free() {
    if super::app().is_none() || super::changelog::showing() || !WAITING.swap(false, Ordering::AcqRel) {
        return;
    }
    let events: super::phoenix_sheets::EventHandler = std::sync::Arc::new(|action: &str, _: &str, ended: bool| {
        if !ended {
            handle_event(action);
        }
    });
    if super::phoenix_sheets::open(SHEET, &spec(STARS.get().copied()), events) {
        crate::settings::pages::store_value(SHOWN_SETTING, json!(true));
    } else {
        WAITING.store(true, Ordering::Release);
    }
}

pub fn handle_event(action: &str) {
    if action == STAR_ACTION {
        host::request(Request::OpenUrl { url: REPOSITORY_URL });
    }
    if action == STAR_ACTION || action == CLOSE_ACTION {
        super::phoenix_sheets::close(SHEET);
    }
}
