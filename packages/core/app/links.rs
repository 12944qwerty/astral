use std::sync::Mutex;

use serde_json::json;

use super::host::{self, Request};
use crate::settings::pages::{install_linked, link_package, linked_installed};
use crate::support::translations::{tr, tr_with};

pub const PROMPT: u64 = u64::MAX - 1;
const SCHEME: &str = "astral://";
const SETTINGS: &str = "settings";
const DISCORD_SETTINGS: &str = "discord://-/settings";
const SETTINGS_ATTEMPTS: u32 = 20;
const SETTINGS_RETRY: std::time::Duration = std::time::Duration::from_millis(250);
const KINDS: [&str; 5] = ["plugin", "theme", "icon-pack", "emoji-pack", "font-pack"];

static PENDING: Mutex<Option<(String, String)>> = Mutex::new(None);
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

pub fn open(url: &str) -> bool {
    if let Some(routes) = settings_routes(url) {
        open_settings(routes);
        return true;
    }
    if install_target(url).is_none() {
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

fn prompt(url: &str) {
    let Some((kind, identifier)) = install_target(url) else {
        return;
    };
    let Some(package) = link_package(&kind, &identifier) else {
        host::toast(tr("ASTRAL_LINK_UNKNOWN_ADDON"), &identifier);
        return;
    };
    *PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((kind, identifier));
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

pub fn answered(install: bool) {
    let pending = PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    if let Some((kind, identifier)) = pending.filter(|_| install) {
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
