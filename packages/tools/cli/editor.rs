use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{Value, json};

use crate::{create, dev, plugin_tests, repo, signing};

const USAGE: &str = "usage: astral-dev editor <settings | folder <file> | save <file> | push|test|lint|errors <file> | eval <file> <lua>>";
const ERROR_LOCATION: &str = r"([\w./-]+):(\d+): ([^\n]*)";
const PUSHED_EXTENSIONS: [&str; 4] = ["lua", "toml", "png", "json"];
const PLUTO_SYMBOLS: [&str; 13] = [
    "!=", "+=", "-=", "*=", "/=", "%=", "//=", "^=", "|=", "&=", "<<=", ">>=", "continue",
];

pub fn plugin_folder(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .find(|directory| directory.join("manifest.toml").is_file())
        .map(Path::to_path_buf)
}

pub fn pushes_on_save(file: &Path) -> bool {
    let pushed_kind = file
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| PUSHED_EXTENSIONS.contains(&extension));
    let in_tests = file
        .components()
        .any(|component| component.as_os_str() == "tests");
    pushed_kind && !in_tests
}

pub fn language_server_settings(sdk: &Path) -> Value {
    json!({
        "runtime.version": "Lua 5.4",
        "runtime.plugin": repo::text(&sdk.join("pluto.lua")),
        "runtime.nonstandardSymbol": PLUTO_SYMBOLS,
        "workspace.library": [
            repo::text(&sdk.join("library")),
            repo::text(&crate::settings_schema::types_directory()),
        ],
        "diagnostics.globals": ["astral", "arg"],
    })
}

fn module_of<'a>(chunk: &'a str, id: &str, main: &'a str) -> &'a str {
    if chunk == id {
        return main;
    }
    chunk
        .strip_prefix(id)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(chunk)
}

pub fn error_locations(error: &str, folder: &Path, id: &str, main: &str) -> Vec<Value> {
    let pattern = Regex::new(ERROR_LOCATION).expect("pattern");
    pattern
        .captures_iter(error)
        .filter_map(|found| {
            let file = folder.join(module_of(&found[1], id, main));
            file.is_file().then(|| {
                json!({
                    "file": repo::text(&file),
                    "line": found[2].parse::<u64>().unwrap_or(1),
                    "message": found[3].trim(),
                })
            })
        })
        .collect()
}

fn device_error(id: &str) -> Result<String, String> {
    let mut device = dev::Dev::new();
    device.forward()?;
    let status: Value = serde_json::from_str(&device.request("GET", "/status", None)?)
        .map_err(|error| format!("Failed to read the device status: {error}"))?;
    Ok(status["plugins"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|plugin| plugin["id"] == id)
        .and_then(|plugin| plugin["error"].as_str())
        .unwrap_or_default()
        .to_owned())
}

fn errors(file: &str) -> Result<(), String> {
    let folder = folder_of(file)?;
    let manifest = signing::read_manifest(&folder)?;
    let error = device_error(&manifest.id)?;
    println!(
        "{}",
        Value::from(error_locations(
            &error,
            &folder,
            &manifest.id,
            &manifest.main
        ))
    );
    Ok(())
}

fn eval(file: &str, code: &str) -> Result<(), String> {
    let folder = folder_of(file)?;
    let id = signing::read_manifest(&folder)?.id;
    dev::run(&["eval".to_owned(), id, code.to_owned()])
}

fn settings() -> Result<(), String> {
    let sdk = create::install_sdk()?;
    println!("{}", language_server_settings(&sdk));
    Ok(())
}

fn folder_of(file: &str) -> Result<PathBuf, String> {
    plugin_folder(Path::new(file)).ok_or_else(|| format!("{file} is not inside a plugin folder"))
}

fn on_folder(command: &str, file: &str) -> Result<(), String> {
    let folder = repo::text(&folder_of(file)?);
    match command {
        "test" => {
            let count = plugin_tests::run_folder(Path::new(&folder))?;
            println!("{folder}: {count} test files passed");
            Ok(())
        }
        "lint" => crate::author::run(&["lint".to_owned(), folder]),
        _ => dev::run(&["push".to_owned(), folder]),
    }
}

fn save(file: &str) -> Result<(), String> {
    if Path::new(file)
        .file_name()
        .is_some_and(|name| name == "settings.toml")
        && let Some(folder) = plugin_folder(Path::new(file))
    {
        crate::settings_schema::write_types(&folder)?;
    }
    if !pushes_on_save(Path::new(file)) {
        return Ok(());
    }
    match plugin_folder(Path::new(file)) {
        Some(folder) => dev::run(&["push".to_owned(), repo::text(&folder)]),
        None => Ok(()),
    }
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["settings"] => settings(),
        ["folder", file] => {
            println!("{}", repo::text(&folder_of(file)?));
            Ok(())
        }
        ["save", file] => save(file),
        ["errors", file] => errors(file),
        ["eval", file, code] => eval(file, code),
        [command @ ("push" | "test" | "lint"), file] => on_folder(command, file),
        _ => Err(USAGE.into()),
    }
}
