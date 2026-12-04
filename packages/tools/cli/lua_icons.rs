use std::collections::BTreeSet;

use crate::repo;

const ASTRAL_IMAGE_PREFIX: &str = "astral_";

pub fn unknown_images(known: &BTreeSet<String>, source: &str) -> BTreeSet<String> {
    let reference = regex::Regex::new(r"res://([a-z0-9_]+)").expect("image pattern");
    reference
        .captures_iter(source)
        .map(|found| found[1].to_owned())
        .filter(|name| !name.starts_with(ASTRAL_IMAGE_PREFIX) && !known.contains(name))
        .collect()
}

pub fn check_plugins() -> Result<(), String> {
    let list = repo::read(&repo::path(&["packages", "sdk", "res-images.txt"]))?;
    let known: BTreeSet<String> = list.lines().map(str::to_owned).collect();
    let mut folders = repo::plugin_folders()?;
    folders.extend(repo::internal_plugin_folders()?);
    let mut problems = Vec::new();
    for folder in folders {
        let mut source = String::new();
        crate::lua_permissions::plugin_sources(&folder, &mut source)?;
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        for image in unknown_images(&known, &source) {
            problems.push(format!(
                "{name}: res://{image} is not one of Phoenix's images"
            ));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(format!("plugin images:\n{}", problems.join("\n")))
}
