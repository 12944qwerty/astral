use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

const PROTOCOL_VERSION: &str = "2025-06-18";
const OUTPUT_LIMIT: usize = 60_000;

struct Tool {
    name: &'static str,
    description: &'static str,
    properties: fn() -> Value,
    required: &'static [&'static str],
    arguments: fn(&Value) -> Result<Vec<String>, String>,
}

fn text(arguments: &Value, key: &str) -> Result<String, String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("missing `{key}`"))
}

fn optional(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(|value| match value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .filter(|value| !value.is_empty())
}

fn device(arguments: &Value) -> Result<&'static str, String> {
    match optional(arguments, "device").as_deref() {
        None | Some("vphone") => Ok("vphone"),
        Some("avd") => Ok("avd"),
        Some(other) => Err(format!("device is vphone or avd, not {other}")),
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

fn no_properties() -> Value {
    json!({})
}

fn device_property() -> Value {
    json!({"device": {"type": "string", "enum": ["vphone", "avd"], "description": "vphone (default) or avd"}})
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "status",
        description: "astral's version and the plugins installed on the connected device.",
        properties: no_properties,
        required: &[],
        arguments: |_| Ok(strings(&["dev", "status"])),
    },
    Tool {
        name: "push_plugin",
        description: "Install a plugin folder on the device and hot reload it.",
        properties: || json!({"folder": {"type": "string", "description": "path to the plugin folder"}}),
        required: &["folder"],
        arguments: |arguments| {
            Ok(vec![
                "dev".into(),
                "push".into(),
                text(arguments, "folder")?,
            ])
        },
    },
    Tool {
        name: "eval",
        description: "Run Lua inside a running plugin and return the result.",
        properties: || json!({"plugin": {"type": "string", "description": "plugin id"}, "lua": {"type": "string"}}),
        required: &["plugin", "lua"],
        arguments: |arguments| {
            Ok(vec![
                "dev".into(),
                "eval".into(),
                text(arguments, "plugin")?,
                text(arguments, "lua")?,
            ])
        },
    },
    Tool {
        name: "set_enabled",
        description: "Turn an installed plugin on or off.",
        properties: || json!({"plugin": {"type": "string"}, "enabled": {"type": "boolean"}}),
        required: &["plugin", "enabled"],
        arguments: |arguments| {
            let action = if arguments
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true)
            {
                "enable"
            } else {
                "disable"
            };
            Ok(vec![
                "dev".into(),
                action.into(),
                text(arguments, "plugin")?,
            ])
        },
    },
    Tool {
        name: "logs",
        description: "astral's recent log lines from the device.",
        properties: no_properties,
        required: &[],
        arguments: |_| Ok(strings(&["dev", "logs"])),
    },
    Tool {
        name: "restart",
        description: "Soft restart: reload plugins, the theme and icons in place without relaunching Discord.",
        properties: no_properties,
        required: &[],
        arguments: |_| Ok(strings(&["dev", "restart"])),
    },
    Tool {
        name: "network",
        description: "Discord API traffic with credentials masked: start, stop, clear, list or show <id>.",
        properties: || json!({"action": {"type": "string", "enum": ["start", "stop", "clear", "list", "show"]}, "id": {"type": "string"}}),
        required: &["action"],
        arguments: |arguments| {
            let mut command = vec!["dev".into(), "network".into(), text(arguments, "action")?];
            command.extend(optional(arguments, "id"));
            Ok(command)
        },
    },
    Tool {
        name: "open",
        description: "Open a Discord link on the device: `user <id>`, `channel <guild> <channel> [message]`, `dm [channel]`, `settings [section]` or a URL.",
        properties: || {
            let mut properties = device_property();
            properties["target"] = json!({"type": "string"});
            properties
        },
        required: &["target"],
        arguments: |arguments| {
            let mut command = vec![device(arguments)?.to_owned(), "open".into()];
            command.extend(
                text(arguments, "target")?
                    .split_whitespace()
                    .map(str::to_owned),
            );
            Ok(command)
        },
    },
    Tool {
        name: "tap",
        description: "Android emulator only: tap the first view whose text, resource id or content description matches.",
        properties: || json!({"target": {"type": "string"}}),
        required: &["target"],
        arguments: |arguments| Ok(vec!["avd".into(), "tap".into(), text(arguments, "target")?]),
    },
    Tool {
        name: "capture_wire",
        description: "vphone only: record Phoenix's view batches for some seconds, decoded to <dir>/wire.jsonl.",
        properties: || json!({"directory": {"type": "string"}, "seconds": {"type": "integer", "minimum": 1, "maximum": 120}}),
        required: &["directory"],
        arguments: |arguments| {
            let seconds = optional(arguments, "seconds").unwrap_or_else(|| "15".into());
            Ok(vec![
                "vphone".into(),
                "capture".into(),
                "--seconds".into(),
                seconds,
                text(arguments, "directory")?,
            ])
        },
    },
    Tool {
        name: "astral",
        description: "Run any `cargo astral` command, given as a list of arguments, such as [\"lint\", \"--only\", \"lua\"].",
        properties: || json!({"arguments": {"type": "array", "items": {"type": "string"}}}),
        required: &["arguments"],
        arguments: |arguments| {
            let list: Vec<String> = arguments
                .get("arguments")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            if list.first().is_some_and(|first| first == "mcp") || list.is_empty() {
                return Err("give a command other than mcp".into());
            }
            Ok(list)
        },
    },
];

fn tool_list() -> Value {
    let mut tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": {"type": "object", "properties": (tool.properties)(), "required": tool.required},
            })
        })
        .collect();
    tools.push(json!({
        "name": "screenshot",
        "description": "A screenshot of the vphone or the Android emulator.",
        "inputSchema": {"type": "object", "properties": device_property(), "required": []},
    }));
    json!({ "tools": tools })
}

fn executable() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|error| format!("Failed to find the astral binary: {error}"))
}

fn trimmed(output: &str) -> String {
    if output.len() <= OUTPUT_LIMIT {
        return output.to_owned();
    }
    let mut start = output.len() - OUTPUT_LIMIT;
    while !output.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &output[start..])
}

fn run_astral(arguments: &[String]) -> (bool, String) {
    let Ok(binary) = executable() else {
        return (false, "Failed to find the astral binary".into());
    };
    match Command::new(binary).args(arguments).output() {
        Ok(output) => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let cleaned: String = combined
                .lines()
                .filter(|line| !line.starts_with("mbx["))
                .collect::<Vec<_>>()
                .join("\n");
            (output.status.success(), trimmed(cleaned.trim()))
        }
        Err(error) => (
            false,
            format!("Failed to run astral {}: {error}", arguments.join(" ")),
        ),
    }
}

fn screenshot(arguments: &Value) -> Value {
    let device = match device(arguments) {
        Ok(device) => device,
        Err(error) => return failure(&error),
    };
    let extension = if device == "avd" { "png" } else { "jpg" };
    let path = std::env::temp_dir().join(format!("astral-mcp-{}.{extension}", std::process::id()));
    let (ok, output) = run_astral(&[
        device.to_owned(),
        "screenshot".into(),
        path.to_string_lossy().into_owned(),
    ]);
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    match bytes {
        Ok(bytes) if ok => json!({
            "content": [{"type": "image", "data": STANDARD.encode(bytes), "mimeType": if device == "avd" { "image/png" } else { "image/jpeg" }}],
        }),
        _ => failure(&output),
    }
}

fn failure(message: &str) -> Value {
    json!({"content": [{"type": "text", "text": message}], "isError": true})
}

fn call(params: &Value) -> Value {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if name == "screenshot" {
        return screenshot(&arguments);
    }
    let Some(tool) = TOOLS.iter().find(|tool| tool.name == name) else {
        return failure(&format!("no tool named {name}"));
    };
    let command = match (tool.arguments)(&arguments) {
        Ok(command) => command,
        Err(error) => return failure(&error),
    };
    let (ok, output) = run_astral(&command);
    let shown = if output.is_empty() {
        "done".to_owned()
    } else {
        output
    };
    json!({"content": [{"type": "text", "text": shown}], "isError": !ok})
}

pub fn respond(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "astral", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => tool_list(),
        "tools/call" => call(&params),
        _ => {
            return Some(
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("unknown method {method}")}}),
            );
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn run(_arguments: &[String]) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("Failed to read the MCP request: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => respond(&message),
            Err(error) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": error.to_string()}}),
            ),
        };
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}")
                .map_err(|error| format!("Failed to write the MCP reply: {error}"))?;
            stdout
                .flush()
                .map_err(|error| format!("Failed to flush the MCP reply: {error}"))?;
        }
    }
    Ok(())
}
