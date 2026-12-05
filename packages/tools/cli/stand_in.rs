use core::ffi::c_char;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use astral_core::app::host::{Bridge, Reply, Request};
use astral_core::lua::host::http::{HttpRequest, HttpResponse};
use astral_core::lua::host::{self as lua_host, Config};
use astral_core::settings::store::{AstralSettingsHandle, astral_settings_open, store};
use astral_core::support::bridge::{AstralRustString, bytes};
use serde_json::{Value, json};

use crate::files;
use crate::flags::Flags;
use crate::repo;

const ME: &str = "100000000000000001";
const FRIEND: &str = "100000000000000002";
const GUILD: &str = "300000000000000001";
const CHANNEL: &str = "300000000000000002";
const DIRECT: &str = "300000000000000003";
const SETTINGS_RECHECK_MS: u64 = 500;
const START_TIMEOUT: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(400);
const FAILURE_WORDS: [&str; 3] = ["error", "failed", "traceback"];

#[derive(Default)]
struct StandInBridge {
    logs: Mutex<Vec<String>>,
    requests: Mutex<usize>,
    delivered: Mutex<usize>,
}

impl Bridge for StandInBridge {
    fn deliver(&self, _bytes: &[u8]) {
        *self
            .delivered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
    }

    fn request(&self, _request: Request) -> Reply {
        *self
            .requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        Reply::Unsupported
    }

    fn log(&self, line: &str) {
        self.logs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line.to_owned());
    }
}

static PLATFORM_LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn platform_answer(name: &str, arguments: &Value) -> Value {
    match name {
        "has" | "triggerHaptic" | "writeSecret" | "confirm" | "discordRequest"
        | "networkRequest" => json!(true),
        "developerLog" => {
            let line = arguments[0].as_str().unwrap_or_default().to_owned();
            PLATFORM_LOGS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(line);
            Value::Null
        }
        _ => Value::Null,
    }
}

unsafe extern "C" fn platform_call(
    method: *const c_char,
    method_length: usize,
    arguments: *const c_char,
    length: usize,
) -> AstralRustString {
    let name = String::from_utf8_lossy(bytes(method, method_length)).into_owned();
    let arguments =
        astral_core::support::platform_codec::decode_arguments(bytes(arguments, length));
    let reply = json!({ "value": platform_answer(&name, &arguments) });
    AstralRustString::new(astral_core::support::platform_codec::encode_reply(&reply))
}

fn user(id: &str, name: &str) -> Value {
    json!({ "id": id, "username": name, "global_name": name, "avatar": null, "discriminator": "0", "public_flags": 0 })
}

fn message(id: &str, channel: &str, author: &str, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": channel,
        "guild_id": if channel == CHANNEL { Value::from(GUILD) } else { Value::Null },
        "author": user(author, if author == ME { "me" } else { "friend" }),
        "content": content,
        "type": 0,
        "flags": 0,
        "timestamp": "2026-12-05T12:00:00.000000+00:00",
        "embeds": [],
        "attachments": [],
        "mentions": if content.contains(ME) { vec![user(ME, "me")] } else { Vec::new() },
        "mention_roles": [],
        "nonce": id,
    })
}

fn dispatch(sequence: u64, kind: &str, data: Value) -> String {
    let mut frame = json!({ "op": 0, "s": sequence, "t": kind });
    frame["d"] = data;
    frame.to_string()
}

fn gateway_script() -> Vec<String> {
    let guild = json!({
        "id": GUILD,
        "name": "Stand-in",
        "owner_id": FRIEND,
        "roles": [{ "id": GUILD, "name": "@everyone", "position": 0, "permissions": "1024", "hoist": false }],
        "channels": [{ "id": CHANNEL, "type": 0, "name": "general", "position": 0 }],
        "members": [{ "user": user(ME, "me"), "roles": [] }],
        "emojis": [],
        "stickers": [],
    });
    vec![
        json!({ "op": 10, "d": { "heartbeat_interval": 41250 } }).to_string(),
        dispatch(
            1,
            "READY",
            json!({
                "v": 10,
                "user": user(ME, "me"),
                "guilds": [guild],
                "private_channels": [{ "id": DIRECT, "type": 1, "recipient_ids": [FRIEND] }],
                "relationships": [{ "id": FRIEND, "type": 1, "user": user(FRIEND, "friend") }],
                "connected_accounts": [],
                "session_id": "stand-in",
            }),
        ),
        dispatch(
            2,
            "MESSAGE_CREATE",
            message(
                "400000000000000001",
                CHANNEL,
                FRIEND,
                "hello from the stand-in",
            ),
        ),
        dispatch(
            3,
            "MESSAGE_CREATE",
            message(
                "400000000000000002",
                DIRECT,
                FRIEND,
                &format!("hey <@{ME}> https://example.com"),
            ),
        ),
        dispatch(
            4,
            "MESSAGE_CREATE",
            message("400000000000000003", CHANNEL, ME, "my own message"),
        ),
        dispatch(
            5,
            "MESSAGE_UPDATE",
            message("400000000000000001", CHANNEL, FRIEND, "hello, edited"),
        ),
        dispatch(
            6,
            "TYPING_START",
            json!({ "channel_id": CHANNEL, "guild_id": GUILD, "user_id": FRIEND, "timestamp": 1_765_000_000 }),
        ),
        dispatch(
            7,
            "PRESENCE_UPDATE",
            json!({ "user": { "id": FRIEND }, "guild_id": GUILD, "status": "online", "activities": [] }),
        ),
        dispatch(
            8,
            "MESSAGE_REACTION_ADD",
            json!({ "user_id": FRIEND, "channel_id": CHANNEL, "message_id": "400000000000000003", "guild_id": GUILD, "emoji": { "id": null, "name": "👍" } }),
        ),
        dispatch(
            9,
            "MESSAGE_DELETE",
            json!({ "id": "400000000000000001", "channel_id": CHANNEL, "guild_id": GUILD }),
        ),
    ]
}

fn history_exchange() -> (HttpRequest, HttpResponse) {
    let path = format!("/api/v9/channels/{CHANNEL}/messages");
    let request = HttpRequest {
        method: "GET".into(),
        url: format!("https://discord.com{path}?limit=50"),
        path,
        headers: vec![("accept".into(), "application/json".into())],
        body: Vec::new(),
    };
    let messages = json!([
        message("400000000000000003", CHANNEL, ME, "my own message"),
        message(
            "400000000000000001",
            CHANNEL,
            FRIEND,
            "hello from the stand-in"
        ),
    ]);
    let response = HttpResponse {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: messages.to_string().into_bytes(),
    };
    (request, response)
}

fn settings(root: &Path) -> *const AstralSettingsHandle {
    let path = repo::text(&root.join("settings.toml"));
    let handle =
        unsafe { astral_settings_open(path.as_ptr().cast(), path.len(), SETTINGS_RECHECK_MS) };
    if let Some(mut guard) = unsafe { store(handle) } {
        guard.set("astral", "developer-mode", json!(true));
        guard.save();
    }
    handle
}

fn copy_plugins(destination: &Path, only: &str) -> Result<usize, String> {
    let mut copied = 0;
    for folder in repo::plugin_folders()? {
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !only.is_empty() && name != only {
            continue;
        }
        let mut failure = None;
        files::walk(
            &folder,
            &|path| path.components().any(|part| part.as_os_str() == "tests"),
            &mut |path| {
                let Ok(relative) = path.strip_prefix(&folder) else {
                    return;
                };
                if path.is_file()
                    && let Err(error) = files::copy(path, &destination.join(&name).join(relative))
                {
                    failure = Some(error);
                }
            },
        );
        if let Some(error) = failure {
            return Err(error);
        }
        copied += 1;
    }
    Ok(copied)
}

fn plugins() -> Vec<Value> {
    lua_host::plugins_json()
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn wait_for_start(expected: usize) {
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        let listed = plugins();
        let settled = listed.len() >= expected
            && listed.iter().all(|plugin| {
                plugin["running"].as_bool() == Some(true)
                    || !plugin["error"].as_str().unwrap_or_default().is_empty()
            });
        if settled {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn drive() {
    for message in gateway_script() {
        let _ = astral_core::lua::host::events::process_gateway_message(message.as_bytes());
    }
    let (request, mut response) = history_exchange();
    let mut outgoing = request.clone();
    let _ = lua_host::http::intercept_request(&mut outgoing);
    let _ = lua_host::http::intercept_response(&request, &mut response);
    std::thread::sleep(SETTLE);
}

struct Outcome {
    failures: Vec<String>,
    running: usize,
}

fn failing_lines(logs: &[String]) -> Vec<String> {
    logs.iter()
        .filter(|line| {
            let lower = line.to_lowercase();
            FAILURE_WORDS.iter().any(|word| lower.contains(word))
        })
        .cloned()
        .collect()
}

fn outcome(bridge: &StandInBridge) -> Outcome {
    let mut failures = Vec::new();
    let mut running = 0;
    for plugin in plugins() {
        let id = plugin["id"].as_str().unwrap_or_default();
        let error = plugin["error"].as_str().unwrap_or_default();
        if plugin["running"].as_bool() == Some(true) && error.is_empty() {
            running += 1;
        } else {
            failures.push(format!(
                "{id}: {}",
                if error.is_empty() {
                    "did not start"
                } else {
                    error
                }
            ));
        }
    }
    let logs = bridge
        .logs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    failures.extend(failing_lines(&logs));
    Outcome { failures, running }
}

pub fn run_stand_in(work: &Path, only: &str) -> Result<usize, String> {
    let plugins_directory = work.join("plugins");
    let expected = copy_plugins(&plugins_directory, only)?;
    if expected == 0 {
        return Err(format!("no plugin folder named {only}"));
    }
    let bridge = Arc::new(StandInBridge::default());
    astral_core::app::host::set_bridge(bridge.clone());
    lua_host::set_platform(Some(platform_call));
    lua_host::start(
        vec![repo::text(&plugins_directory)],
        settings(work),
        true,
        Config {
            storage_path: repo::text(&work.join("storage.sqlite")),
            ..Config::default()
        },
    );
    wait_for_start(expected);
    drive();
    let result = outcome(&bridge);
    lua_host::stop();
    for failure in &result.failures {
        eprintln!("  {failure}");
    }
    if !result.failures.is_empty() {
        return Err(format!(
            "{} problems in the stand-in Phoenix run",
            result.failures.len()
        ));
    }
    Ok(result.running)
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("stand-in")
        .string("plugin", "")
        .parse(arguments)?;
    let work = repo::scratch()?;
    let directory: PathBuf = work.0.join("stand-in");
    let running = run_stand_in(&directory, &flags.get("plugin"))?;
    println!("{running} plugins ran against the stand-in Phoenix without errors");
    Ok(())
}
