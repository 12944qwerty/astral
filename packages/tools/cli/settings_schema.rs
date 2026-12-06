use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::{repo, signing};

const FILE: &str = "settings.toml";
const KINDS: [&str; 6] = ["switch", "choice", "number", "text", "color", "notice"];
const USAGE: &str = "usage: astral-dev settings types <plugin folder> [--stdout]";

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: String,
    pub kind: String,
    pub texts: Vec<String>,
    pub default: Option<toml::Value>,
    pub choices: Vec<String>,
}

fn text_of(table: &toml::Table, field: &str) -> Option<String> {
    table
        .get(field)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
}

fn entry(table: &toml::Table) -> Entry {
    let choices: Vec<&toml::Table> = table
        .get("choices")
        .and_then(toml::Value::as_array)
        .map(|list| list.iter().filter_map(toml::Value::as_table).collect())
        .unwrap_or_default();
    let texts = ["title", "subtitle", "section"]
        .iter()
        .filter_map(|field| text_of(table, field))
        .chain(choices.iter().flat_map(|choice| {
            ["title", "subtitle"]
                .iter()
                .filter_map(|field| text_of(choice, field))
        }))
        .collect();
    Entry {
        key: text_of(table, "key").unwrap_or_default(),
        kind: text_of(table, "type").unwrap_or_default(),
        texts,
        default: table.get("default").cloned(),
        choices: choices
            .iter()
            .filter_map(|choice| text_of(choice, "value"))
            .collect(),
    }
}

pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let table: toml::Table = text.parse().map_err(|error| format!("{FILE}: {error}"))?;
    Ok(table
        .get("setting")
        .and_then(toml::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(toml::Value::as_table)
                .map(entry)
                .collect()
        })
        .unwrap_or_default())
}

pub fn read(folder: &Path) -> Result<Option<Vec<Entry>>, String> {
    let path = folder.join(FILE);
    if !path.is_file() {
        return Ok(None);
    }
    parse(&repo::read(&path)?).map(Some)
}

fn default_problem(entry: &Entry) -> Option<String> {
    let default = entry.default.as_ref()?;
    let fits = match entry.kind.as_str() {
        "switch" => default.is_bool(),
        "number" => default.is_integer() || default.is_float(),
        "choice" => default
            .as_str()
            .is_some_and(|value| entry.choices.iter().any(|choice| choice == value)),
        "text" | "color" => default.is_str(),
        _ => false,
    };
    (!fits).then(|| {
        format!(
            "setting '{}' has a default that does not fit a {}",
            entry.key, entry.kind
        )
    })
}

pub fn problems(entries: &[Entry], strings: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut keys = BTreeSet::new();
    for entry in entries {
        if entry.key.is_empty() {
            problems.push("a setting has no key".to_owned());
        } else if !keys.insert(entry.key.clone()) {
            problems.push(format!("setting '{}' is declared twice", entry.key));
        }
        if !KINDS.contains(&entry.kind.as_str()) {
            problems.push(format!(
                "setting '{}' has type '{}'; use one of {}",
                entry.key,
                entry.kind,
                KINDS.join(", ")
            ));
        }
        if entry.kind == "choice" && entry.choices.is_empty() {
            problems.push(format!("choice setting '{}' has no choices", entry.key));
        }
        problems.extend(default_problem(entry));
        for text in &entry.texts {
            if !strings.contains(text) {
                problems.push(format!(
                    "setting '{}' uses {text}, which i18n/en-US.toml does not define",
                    entry.key
                ));
            }
        }
    }
    problems
}

fn english_keys(folder: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(folder.join("i18n/en-US.toml"))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .map(|table| table.keys().cloned().collect())
        .unwrap_or_default()
}

pub fn folder_problems(folder: &Path) -> Result<Vec<String>, String> {
    Ok(read(folder)?
        .map(|entries| problems(&entries, &english_keys(folder)))
        .unwrap_or_default())
}

fn lua_type(entry: &Entry) -> String {
    match entry.kind.as_str() {
        "switch" => "boolean".to_owned(),
        "number" => "number".to_owned(),
        "choice" if !entry.choices.is_empty() => entry
            .choices
            .iter()
            .map(|choice| format!("{choice:?}"))
            .collect::<Vec<_>>()
            .join("|"),
        _ => "string".to_owned(),
    }
}

pub fn lua_types(id: &str, entries: &[Entry]) -> String {
    let mut lines = vec![
        "---@meta".to_owned(),
        format!("---Settings of {id}, generated from its {FILE} by astral-dev settings types."),
    ];
    for entry in entries.iter().filter(|entry| entry.kind != "notice") {
        let kind = lua_type(entry);
        lines.extend([
            format!("---@param key {:?}", entry.key),
            format!("---@param fallback? {kind}"),
            format!("---@return {kind}"),
            "function astral.settings.get(key, fallback) end".to_owned(),
        ]);
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn types_directory() -> PathBuf {
    crate::create::sdk_directory().with_file_name("plugin-types")
}

pub fn write_types(folder: &Path) -> Result<Option<PathBuf>, String> {
    let Some(entries) = read(folder)? else {
        return Ok(None);
    };
    let id = signing::read_manifest(folder)?.id;
    let directory = types_directory();
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let path = directory.join(format!("{id}.lua"));
    std::fs::write(&path, lua_types(&id, &entries))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Some(path))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["types", folder, "--stdout"] => {
            let folder = Path::new(folder);
            let entries =
                read(folder)?.ok_or_else(|| format!("{} has no {FILE}", folder.display()))?;
            print!(
                "{}",
                lua_types(&signing::read_manifest(folder)?.id, &entries)
            );
            Ok(())
        }
        ["types", folder] => match write_types(Path::new(folder))? {
            Some(path) => {
                println!("{}", repo::text(&path));
                Ok(())
            }
            None => Err(format!("{folder} has no {FILE}")),
        },
        _ => Err(USAGE.into()),
    }
}
