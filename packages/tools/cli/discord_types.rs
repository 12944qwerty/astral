use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::Value;

use crate::repo;

pub const SPEC_URL: &str =
    "https://raw.githubusercontent.com/discord/discord-api-spec/main/specs/openapi.json";
const OUTPUT: [&str; 4] = ["packages", "sdk", "library", "discord.lua"];
const ROOTS: [&str; 6] = [
    "MessageResponse",
    "GuildResponse",
    "GuildMemberResponse",
    "GuildChannelResponse",
    "UserResponse",
    "PollCreateRequest",
];

fn schemas(spec: &Value) -> &serde_json::Map<String, Value> {
    static EMPTY: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    spec.pointer("/components/schemas")
        .and_then(Value::as_object)
        .unwrap_or_else(|| EMPTY.get_or_init(serde_json::Map::new))
}

fn reference_name(reference: &str) -> Option<&str> {
    reference.strip_prefix("#/components/schemas/")
}

fn type_name(schema: &str, known: &BTreeSet<String>) -> String {
    let short = schema.strip_suffix("Response").unwrap_or(schema);
    if short != schema && known.contains(short) {
        format!("discord.{schema}")
    } else {
        format!("discord.{short}")
    }
}

fn collect_references(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if let Some(name) = object
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(reference_name)
            {
                found.push(name.to_owned());
            }
            object
                .values()
                .for_each(|child| collect_references(child, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_references(child, found)),
        _ => {}
    }
}

pub fn reachable(spec: &Value) -> BTreeSet<String> {
    let all = schemas(spec);
    let mut seen = BTreeSet::new();
    let mut pending: Vec<String> = ROOTS.iter().map(|root| (*root).to_owned()).collect();
    pending.extend(
        all.keys()
            .filter(|name| {
                name.starts_with("Message")
                    || name.contains("Component")
                    || name.starts_with("Poll")
            })
            .filter(|name| !name.ends_with("Request") || name.starts_with("Poll"))
            .cloned(),
    );
    while let Some(name) = pending.pop() {
        if !all.contains_key(&name) || !seen.insert(name.clone()) {
            continue;
        }
        let mut found = Vec::new();
        collect_references(&all[&name], &mut found);
        pending.extend(found);
    }
    seen
}

fn is_snowflake(schema: &Value) -> bool {
    schema.get("format").and_then(Value::as_str) == Some("snowflake")
}

fn variants(schema: &Value) -> Option<&Vec<Value>> {
    schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
}

fn lua_type(schema: &Value, known: &BTreeSet<String>) -> (String, bool) {
    if let Some(name) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(reference_name)
    {
        return (type_name(name, known), false);
    }
    if let Some(options) = variants(schema) {
        let mut nullable = false;
        let mut kinds: Vec<String> = Vec::new();
        for option in options {
            if option.get("type").and_then(Value::as_str) == Some("null") {
                nullable = true;
                continue;
            }
            let (kind, inner_nullable) = lua_type(option, known);
            nullable |= inner_nullable;
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let joined = if kinds.is_empty() {
            "nil".to_owned()
        } else {
            kinds.join("|")
        };
        return (joined, nullable);
    }
    let (kind, nullable) = match schema.get("type") {
        Some(Value::Array(kinds)) => {
            let nullable = kinds.iter().any(|kind| kind == "null");
            let main = kinds
                .iter()
                .find(|kind| *kind != "null")
                .cloned()
                .unwrap_or(Value::Null);
            (main, nullable)
        }
        Some(kind) => (kind.clone(), false),
        None => (Value::Null, false),
    };
    let text = match kind.as_str() {
        Some("string") if is_snowflake(schema) => "astral.Snowflake".to_owned(),
        Some("string") => "string".to_owned(),
        Some("integer") => "integer".to_owned(),
        Some("number") => "number".to_owned(),
        Some("boolean") => "boolean".to_owned(),
        Some("array") => {
            let (item, _) = schema
                .get("items")
                .map_or(("any".to_owned(), false), |items| lua_type(items, known));
            if item.contains('|') {
                format!("({item})[]")
            } else {
                format!("{item}[]")
            }
        }
        Some("object") => match schema.get("additionalProperties") {
            Some(values) if values.is_object() => {
                format!("table<string, {}>", lua_type(values, known).0)
            }
            _ => "table".to_owned(),
        },
        _ => "any".to_owned(),
    };
    (text, nullable)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn write_enum(out: &mut String, name: &str, schema: &Value, options: &[Value]) {
    let _ = writeln!(out, "---@alias {name}");
    for option in options {
        let Some(constant) = option.get("const") else {
            continue;
        };
        let label = option
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let _ = writeln!(out, "---| {constant} # {label}");
    }
    if options.iter().all(|option| option.get("const").is_none()) {
        let base = schema.get("type").and_then(Value::as_str).unwrap_or("any");
        let _ = writeln!(out, "---| {base}");
    }
    out.push('\n');
}

fn write_class(out: &mut String, name: &str, schema: &Value, known: &BTreeSet<String>) {
    let required: BTreeSet<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let _ = writeln!(out, "---@class {name}");
    let properties = schema.get("properties").and_then(Value::as_object);
    for (field, definition) in properties.into_iter().flatten() {
        let (kind, nullable) = lua_type(definition, known);
        let optional = if nullable || !required.contains(field.as_str()) {
            "?"
        } else {
            ""
        };
        let description = definition
            .get("description")
            .and_then(Value::as_str)
            .map(|text| format!(" {}", one_line(text)))
            .unwrap_or_default();
        let _ = writeln!(out, "---@field {field}{optional} {kind}{description}");
    }
    out.push('\n');
}

pub fn render(spec: &Value) -> String {
    let all = schemas(spec);
    let included = reachable(spec);
    let known: BTreeSet<String> = all.keys().cloned().collect();
    let mut ordered: BTreeMap<String, &Value> = BTreeMap::new();
    for name in &included {
        ordered.insert(type_name(name, &known), &all[name]);
    }
    let mut out = String::from("---@meta discord\n\n");
    for (name, schema) in ordered {
        match variants(schema) {
            Some(options) if options.iter().any(|option| option.get("const").is_some()) => {
                write_enum(&mut out, &name, schema, options);
            }
            _ if schema.get("properties").is_some() => write_class(&mut out, &name, schema, &known),
            _ => {
                let _ = writeln!(out, "---@alias {name} {}\n", lua_type(schema, &known).0);
            }
        }
    }
    out.trim_end().to_owned() + "\n"
}

pub fn generate(arguments: &[String]) -> Result<(), String> {
    let [spec_path] = arguments else {
        return Err(format!(
            "usage: astral sdk discord-types <openapi.json from {SPEC_URL}>"
        ));
    };
    let text =
        std::fs::read_to_string(spec_path).map_err(|error| format!("{spec_path}: {error}"))?;
    let spec: Value =
        serde_json::from_str(&text).map_err(|error| format!("{spec_path}: {error}"))?;
    let output = repo::path(&OUTPUT);
    std::fs::write(&output, render(&spec))
        .map_err(|error| format!("{}: {error}", output.display()))?;
    println!("wrote {}", output.display());
    Ok(())
}
