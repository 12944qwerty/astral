use objc2::AnyThread;
use objc2_foundation::{NSDictionary, NSString, NSUserDefaults, ns_string};
use serde_json::json;

use crate::runtime::bridging::{returned_dictionary, text};

const PHOENIX: &str = "phoenix";

#[unsafe(no_mangle)]
pub extern "C" fn AstralForcePhoenix() -> *mut NSDictionary {
    let suite = ns_string!("discord_fat_client");
    let client_key = ns_string!("launch_client");
    let unhealthy_key = ns_string!("unhealthy_phoenix_launches");
    let engine = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(suite))
        .unwrap_or_else(NSUserDefaults::standardUserDefaults);
    let client = engine
        .stringForKey(client_key)
        .map(|client| text(&client))
        .unwrap_or_default();
    let unhealthy = engine.integerForKey(unhealthy_key);
    let mut changed = false;
    if client != PHOENIX {
        unsafe { engine.setObject_forKey(Some(&NSString::from_str(PHOENIX)), client_key) };
        changed = true;
    }
    if unhealthy != 0 {
        engine.setInteger_forKey(0, unhealthy_key);
        changed = true;
    }
    let report = json!({
        "previousClient": client,
        "previousUnhealthyLaunches": unhealthy,
        "changed": changed,
    });
    returned_dictionary(&report.to_string())
}
