use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{create, dev, plugin_tests, repo};

const USAGE: &str =
    "usage: astral-dev editor <settings | folder <file> | save <file> | push|test|lint <file>>";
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
        "workspace.library": [repo::text(&sdk.join("library"))],
        "diagnostics.globals": ["astral", "arg"],
    })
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
        [command @ ("push" | "test" | "lint"), file] => on_folder(command, file),
        _ => Err(USAGE.into()),
    }
}
