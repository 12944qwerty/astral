use std::sync::Mutex;

use serde_json::json;

use super::host::{self, Request};
use crate::settings::pages::{install_linked, link_package, linked_installed};
use crate::support::translations::{tr, tr_with};

pub const PROMPT: u64 = super::recovery::PROMPT - 1;
const SCHEME: &str = "astral://";
const SETTINGS: &str = "settings";
const DISCORD_SETTINGS: &str = "discord://-/settings";
const SETTINGS_ATTEMPTS: u32 = 20;
const SETTINGS_RETRY: std::time::Duration = std::time::Duration::from_millis(250);
const REPOSITORY_ROUTE: &str = "repo/add";
const URL_ROUTE: &str = "install/url";
const KINDS: [&str; 5] = ["plugin", "theme", "icon-pack", "emoji-pack", "font-pack"];

enum Pending {
    Package(String, String),
    Repository(String, String, String),
    Url(serde_json::Value),
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static EARLY: Mutex<Option<String>> = Mutex::new(None);

pub fn install_target(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix(SCHEME)?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts = rest.trim_matches('/').split('/');
    let (Some("install"), Some(kind), Some(identifier), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    let valid = !identifier.is_empty()
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
    (KINDS.contains(&kind) && valid).then(|| (kind.to_owned(), identifier.to_owned()))
}

pub fn settings_routes(url: &str) -> Option<Vec<String>> {
    let rest = url.strip_prefix(SCHEME)?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts = rest.trim_matches('/').split('/').filter(|part| !part.is_empty());
    if parts.next() != Some(SETTINGS) {
        return None;
    }
    let routes: Vec<String> = parts.map(str::to_owned).collect();
    Some(if routes.is_empty() { vec![String::new()] } else { routes })
}

fn open_settings(routes: Vec<String>) {
    crate::lua::host::platform_flag("openURL", &json!([DISCORD_SETTINGS]));
    std::thread::spawn(move || {
        for _ in 0..SETTINGS_ATTEMPTS {
            std::thread::sleep(SETTINGS_RETRY);
            if crate::settings::navigator::open_routes(&routes) {
                return;
            }
        }
    });
}

fn route(url: &str) -> Option<&str> {
    let rest = url.strip_prefix(SCHEME)?;
    Some(rest.split(['?', '#']).next().unwrap_or_default().trim_matches('/'))
}

pub fn query(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next().unwrap_or_default();
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| percent_decoded(value))
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let digits = bytes.get(index + 1..index + 3).and_then(|pair| core::str::from_utf8(pair).ok());
        if bytes[index] == b'%'
            && let Some(byte) = digits.and_then(|pair| u8::from_str_radix(pair, 16).ok())
        {
            decoded.push(byte);
            index += 3;
            continue;
        }
        decoded.push(if bytes[index] == b'+' { b' ' } else { bytes[index] });
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn handles(url: &str) -> bool {
    install_target(url).is_some() || matches!(route(url), Some(REPOSITORY_ROUTE | URL_ROUTE))
}

pub fn open(url: &str) -> bool {
    if let Some(routes) = settings_routes(url) {
        open_settings(routes);
        return true;
    }
    if !handles(url) {
        return false;
    }
    if !super::started() {
        *EARLY.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(url.to_owned());
        return true;
    }
    prompt(url);
    true
}

pub fn open_early() {
    let early = EARLY.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    if let Some(url) = early {
        prompt(&url);
    }
}

fn confirm(title: &str, message: &str, icon: &str, subtitle: &str, details: &[serde_json::Value], action: &str) {
    let spec = json!({
        "title": title,
        "message": message,
        "icon": icon,
        "subtitle": subtitle,
        "details": details,
        "image": "",
        "confirm": action,
        "cancel": tr("ASTRAL_LINK_CANCEL"),
        "destructive": false,
    })
    .to_string();
    host::request(Request::Confirm {
        request: PROMPT,
        spec: &spec,
    });
}

fn set_pending(pending: Pending) {
    *PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(pending);
}

fn prompt_repository(url: &str) {
    let (Some(source), Some(key)) = (query(url, "url"), query(url, "key")) else {
        host::toast(tr("ASTRAL_LINK_REPOSITORY_INVALID"), "");
        return;
    };
    let name = query(url, "name").unwrap_or_default();
    if !crate::plugins::repositories::valid_url(&source) || !crate::plugins::repositories::valid_key(&key) {
        host::toast(tr("ASTRAL_LINK_REPOSITORY_INVALID"), "");
        return;
    }
    let shown = if name.trim().is_empty() { source.clone() } else { name.clone() };
    let details = [
        json!({"icon": "res://ic_mana_link", "text": tr_with("ASTRAL_LINK_REPOSITORY_SOURCE", &[("url", source.clone())])}),
        json!({"icon": "res://ic_mana_key", "text": tr_with("ASTRAL_LINK_REPOSITORY_KEY", &[("fingerprint", crate::plugins::repositories::fingerprint(&key))])}),
    ];
    set_pending(Pending::Repository(source, key, name));
    confirm(
        &tr_with("ASTRAL_LINK_REPOSITORY_TITLE", &[("name", shown)]),
        tr("ASTRAL_LINK_REPOSITORY_MESSAGE"),
        "res://ic_mana_shop",
        "",
        &details,
        tr("ASTRAL_LINK_REPOSITORY_ADD"),
    );
}

fn prompt_url(url: &str) {
    let Some(base) = query(url, "url") else {
        host::toast(tr("ASTRAL_LINK_URL_FAILED"), "");
        return;
    };
    std::thread::spawn(move || match crate::plugins::marketplace::probe_url_package(&base) {
        Ok(found) => {
            let name = found
                .package
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let description = found
                .package
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let details = [
                json!({"icon": "res://ic_mana_shield", "text": tr_with("ASTRAL_LINK_SIGNED_BY", &[("name", found.signer.clone())])}),
                json!({"icon": "res://ic_mana_key", "text": tr_with("ASTRAL_LINK_REPOSITORY_KEY", &[("fingerprint", found.fingerprint.clone())])}),
            ];
            set_pending(Pending::Url(found.package));
            confirm(
                &tr_with("ASTRAL_LINK_INSTALL_TITLE", &[("name", name)]),
                &description,
                "res://ic_mana_puzzle_piece",
                "",
                &details,
                tr("ASTRAL_LINK_INSTALL"),
            );
        }
        Err(failure) => host::toast(tr("ASTRAL_LINK_URL_FAILED"), &failure),
    });
}

fn prompt(url: &str) {
    match route(url) {
        Some(REPOSITORY_ROUTE) => return prompt_repository(url),
        Some(URL_ROUTE) => return prompt_url(url),
        _ => {}
    }
    let Some((kind, identifier)) = install_target(url) else {
        return;
    };
    let Some(package) = link_package(&kind, &identifier) else {
        host::toast(tr("ASTRAL_LINK_UNKNOWN_ADDON"), &identifier);
        return;
    };
    set_pending(Pending::Package(kind, identifier));
    let details = [
        json!({"icon": "res://ic_mana_shop", "text": tr("ASTRAL_LINK_FROM_MARKETPLACE")}),
        json!({"icon": "res://ic_mana_shield", "text": tr("ASTRAL_LINK_SIGNED")}),
    ];
    let spec = json!({
        "title": tr_with("ASTRAL_LINK_INSTALL_TITLE", &[("name", package.name)]),
        "message": package.description,
        "icon": package.icon,
        "subtitle": package.byline,
        "details": details,
        "image": "",
        "confirm": tr("ASTRAL_LINK_INSTALL"),
        "cancel": tr("ASTRAL_LINK_CANCEL"),
        "destructive": false,
    })
    .to_string();
    host::request(Request::Confirm {
        request: PROMPT,
        spec: &spec,
    });
}

fn add_repository(url: &str, key: &str, name: &str) {
    let current = crate::plugins::repositories::trusted();
    let Some(updated) = crate::plugins::repositories::added(current, url, key, name) else {
        host::toast(tr("ASTRAL_LINK_REPOSITORY_INVALID"), "");
        return;
    };
    let shown = updated.last().map(|repository| repository.name.clone()).unwrap_or_default();
    crate::settings::pages::store_value(
        crate::plugins::repositories::SETTING,
        crate::plugins::repositories::encode(&updated),
    );
    crate::plugins::marketplace::refresh_catalog();
    host::toast(&tr_with("ASTRAL_LINK_REPOSITORY_ADDED", &[("name", shown)]), "");
}

fn install_url_package(package: &serde_json::Value) {
    let name = package
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let identifier = package.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    let done: crate::support::host_callback::Changed = std::sync::Arc::new(move || {
        let key = if linked_installed("plugin", &identifier) {
            "ASTRAL_LINK_INSTALLED"
        } else {
            "ASTRAL_LINK_INSTALL_FAILED"
        };
        host::toast(&tr_with(key, &[("name", name.clone())]), "");
    });
    crate::settings::pages::install_package(package, "plugin", done);
}

pub fn answered(install: bool) {
    let pending = PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    let pending = match pending.filter(|_| install) {
        Some(Pending::Repository(url, key, name)) => return add_repository(&url, &key, &name),
        Some(Pending::Url(package)) => return install_url_package(&package),
        Some(Pending::Package(kind, identifier)) => Some((kind, identifier)),
        None => None,
    };
    if let Some((kind, identifier)) = pending {
        std::thread::spawn(move || {
            let name = link_package(&kind, &identifier).map(|package| package.name).unwrap_or_default();
            let (installed_kind, installed_identifier) = (kind.clone(), identifier.clone());
            let done: crate::support::host_callback::Changed = std::sync::Arc::new(move || {
                let key = if linked_installed(&installed_kind, &installed_identifier) {
                    "ASTRAL_LINK_INSTALLED"
                } else {
                    "ASTRAL_LINK_INSTALL_FAILED"
                };
                host::toast(&tr_with(key, &[("name", name.clone())]), "");
            });
            install_linked(&kind, &identifier, done);
        });
    }
}
