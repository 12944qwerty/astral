use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::repo;

#[derive(Deserialize)]
struct PermissionMap {
    permissions: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
struct DeclaredPermissions {
    #[serde(default)]
    permissions: Vec<String>,
}

pub fn parse_map(text: &str) -> Result<BTreeMap<String, String>, String> {
    toml::from_str::<PermissionMap>(text)
        .map(|map| map.permissions)
        .map_err(|error| format!("packages/sdk/permissions.toml: {error}"))
}

pub fn missing_permissions(
    map: &BTreeMap<String, String>,
    declared: &BTreeSet<String>,
    source: &str,
) -> BTreeSet<(String, String)> {
    let reference =
        regex::Regex::new(r"\bastral(?:\.[a-z_][a-z0-9_]*)+").expect("reference pattern");
    reference
        .find_iter(source)
        .filter_map(|found| {
            map.get(found.as_str())
                .map(|needed| (found.as_str().to_owned(), needed.clone()))
        })
        .filter(|(_, needed)| !declared.contains(needed))
        .collect()
}

pub fn plugin_sources(folder: &Path, out: &mut String) -> Result<(), String> {
    let entries =
        std::fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.file_name().is_some_and(|name| name != "tests") {
            plugin_sources(&path, out)?;
        } else if path.extension().is_some_and(|extension| extension == "lua") {
            out.push_str(&repo::read(&path)?);
            out.push('\n');
        }
    }
    Ok(())
}

fn declared(folder: &Path) -> Result<BTreeSet<String>, String> {
    let text = repo::read(&folder.join("manifest.toml"))?;
    let manifest: DeclaredPermissions = toml::from_str(&text)
        .map_err(|error| format!("{}/manifest.toml: {error}", folder.display()))?;
    Ok(manifest.permissions.into_iter().collect())
}

pub fn check_plugins() -> Result<(), String> {
    let map = parse_map(&repo::read(&repo::path(&[
        "packages",
        "sdk",
        "permissions.toml",
    ]))?)?;
    let mut folders = repo::plugin_folders()?;
    folders.extend(repo::internal_plugin_folders()?);
    let mut problems = Vec::new();
    for folder in folders {
        let mut source = String::new();
        plugin_sources(&folder, &mut source)?;
        for (call, needed) in missing_permissions(&map, &declared(&folder)?, &source) {
            let name = folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            problems.push(format!(
                "{name}: {call} needs \"{needed}\" in manifest.toml permissions"
            ));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(format!("plugin permissions:\n{}", problems.join("\n")))
}
