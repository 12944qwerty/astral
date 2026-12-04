use std::path::PathBuf;

use crate::flags::Flags;
use crate::repo;
use crate::version_bump::{Level, first_value, next, replace_first_value};

const USAGE: &str = "usage: astral bump [--minor] <addon folder> ...";

fn addon_folder(name: &str) -> Result<PathBuf, String> {
    let mut folders = repo::plugin_folders()?;
    folders.extend(repo::pack_folders()?);
    folders
        .into_iter()
        .find(|folder| folder.file_name().is_some_and(|file| file == name))
        .ok_or_else(|| format!("no addon folder named {name}"))
}

fn bump_addon(catalog: &str, name: &str, level: Level) -> Result<String, String> {
    let manifest_path = addon_folder(name)?.join("manifest.toml");
    let manifest = format!("\n{}", repo::read(&manifest_path)?);
    let id =
        first_value(&manifest, 0, "id").ok_or_else(|| format!("{name}: manifest has no id"))?;
    let current = first_value(&manifest, 0, "version")
        .ok_or_else(|| format!("{name}: manifest has no version"))?;
    let version = next(current, level).map_err(|error| format!("{name}: {error}"))?;
    let bumped = replace_first_value(&manifest, 0, "version", &version).unwrap_or_default();
    std::fs::write(&manifest_path, &bumped[1..])
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let entry = catalog
        .find(&format!("\nid = \"{id}\""))
        .ok_or_else(|| format!("{id} is not in packages/catalog/index.toml"))?;
    let updated = replace_first_value(catalog, entry + 1, "version", &version)
        .ok_or_else(|| format!("{id}: catalog entry has no version"))?;
    println!("{id} {current} -> {version}");
    Ok(updated)
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("bump").boolean("minor").parse(arguments)?;
    if flags.rest.is_empty() {
        return Err(USAGE.into());
    }
    let level = if flags.flag("minor") {
        Level::Minor
    } else {
        Level::Patch
    };
    let catalog_path = repo::path(&["packages", "catalog", "index.toml"]);
    let mut catalog = repo::read(&catalog_path)?;
    for name in &flags.rest {
        catalog = bump_addon(&catalog, name, level)?;
    }
    std::fs::write(&catalog_path, catalog)
        .map_err(|error| format!("{}: {error}", catalog_path.display()))?;
    crate::signing::run(&[])
}
