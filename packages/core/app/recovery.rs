use std::time::Duration;

use serde_json::json;

use super::state::app;
use crate::lua::host as lua_host;
use crate::support::translations::{tr, tr_with};

pub const PROMPT: u64 = i64::MAX as u64;
const SETTLE: Duration = Duration::from_millis(1500);

pub fn prompt() {
    std::thread::spawn(|| {
        std::thread::sleep(SETTLE);
        let spec = json!({
            "title": tr("ASTRAL_RECOVERY_TITLE"),
            "message": tr_with("ASTRAL_LAUNCH_RECOVERY", &[("count", crate::diagnostics::launch_guard::RECOVERY_AFTER.to_string())]),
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
    if app().is_some_and(|current| current.end_recovery()) {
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
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        super::host::toast(&message, &names);
    });
}
