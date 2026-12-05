use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;

use super::state::app;
use crate::lua::host as lua_host;
use crate::support::translations::{tr, tr_with};

pub const PROMPT: u64 = i64::MAX as u64;
const SETTLE: Duration = Duration::from_millis(1500);

static SAFE_START: AtomicBool = AtomicBool::new(false);

pub fn safe_starting() -> bool {
    SAFE_START.load(Ordering::Acquire)
}

pub fn request_safe_start() {
    if SAFE_START.swap(true, Ordering::AcqRel) || !super::started() {
        return;
    }
    lua_host::pause();
    super::refresh_settings();
    prompt_safe_start();
}

pub fn prompt_recovery() {
    prompt(tr_with(
        "ASTRAL_LAUNCH_RECOVERY",
        &[("count", crate::diagnostics::launch_guard::RECOVERY_AFTER.to_string())],
    ));
}

pub fn prompt_safe_start() {
    prompt(tr("ASTRAL_SAFE_START").to_owned());
}

fn prompt(message: String) {
    crate::support::executor::after(SETTLE, move || {
        let spec = json!({
            "title": tr("ASTRAL_RECOVERY_TITLE"),
            "message": message,
            "image": "",
            "confirm": tr("ASTRAL_RECOVERY_RESUME"),
            "cancel": tr("ASTRAL_RECOVERY_KEEP_PAUSED"),
            "destructive": false,
        })
        .to_string();
        super::confirm(PROMPT, &spec);
    });
}

pub fn answered(resume: bool) {
    if !resume {
        return;
    }
    let safe_start = SAFE_START.swap(false, Ordering::AcqRel);
    if app().is_some_and(|current| current.end_recovery()) || safe_start {
        lua_host::resume();
        super::refresh_settings();
    }
}

pub fn announce_roll_back(failures: core::ffi::c_int, plugins: &[String]) {
    let message = tr_with("ASTRAL_LAUNCH_ROLLED_BACK", &[("count", failures.to_string())]);
    crate::support::log::log(
        crate::support::log::WARNING,
        "default",
        &format!("Rolled back plugin updates after failed launches: {}", plugins.join(", ")),
    );
    let names = plugins.join(", ");
    crate::support::executor::after(SETTLE, move || {
        super::host::toast(&message, &names);
    });
}
