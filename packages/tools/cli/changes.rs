use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::repo::{self, strings};

const WHOLE_WORKSPACE: [&str; 8] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
    "clippy.toml",
    ".cargo/",
    ".config/hakari.toml",
    "packages/workspace-hack/",
];
const MANIFESTS: [&str; 3] = ["Cargo.toml", "Cargo.lock", ".config/hakari.toml"];

fn git_lines(arguments: &[&str]) -> Option<Vec<String>> {
    repo::output(&repo::path(&[]), "git", &strings(arguments))
        .ok()
        .map(|text| {
            text.lines()
                .map(str::to_owned)
                .filter(|line| !line.is_empty())
                .collect()
        })
}

fn base_commit() -> Option<String> {
    if let Ok(base) = std::env::var("ASTRAL_BASE")
        && !base.trim().is_empty()
        && base.trim().bytes().any(|byte| byte != b'0')
    {
        return Some(base.trim().to_owned());
    }
    git_lines(&["merge-base", "HEAD", "origin/main"])?
        .into_iter()
        .next()
}

pub fn changed_files() -> Option<Vec<String>> {
    if std::env::var("ASTRAL_FULL").as_deref() == Ok("1") {
        return None;
    }
    let base = base_commit()?;
    let mut files: BTreeSet<String> = git_lines(&["diff", "--name-only", &base])?
        .into_iter()
        .collect();
    files.extend(git_lines(&["ls-files", "--others", "--exclude-standard"])?);
    Some(files.into_iter().collect())
}

pub fn touches_manifests(files: &[String]) -> bool {
    files.iter().any(|file| {
        MANIFESTS
            .iter()
            .any(|manifest| file == manifest || file.ends_with(&format!("/{manifest}")))
    })
}

fn touches_whole_workspace(files: &[String]) -> bool {
    files.iter().any(|file| {
        WHOLE_WORKSPACE
            .iter()
            .any(|shared| file == shared || (shared.ends_with('/') && file.starts_with(shared)))
    })
}

struct Member {
    folder: String,
    dependencies: Vec<String>,
}

fn members() -> Result<BTreeMap<String, Member>, String> {
    let root = repo::path(&[]);
    let text = repo::output(
        &root,
        "cargo",
        &strings(&["metadata", "--no-deps", "--format-version", "1"]),
    )?;
    let metadata: Value =
        serde_json::from_str(&text).map_err(|error| format!("cargo metadata: {error}"))?;
    let root_text = format!("{}/", repo::text(&root));
    let mut members = BTreeMap::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        let manifest = package["manifest_path"].as_str().unwrap_or_default();
        let folder = manifest
            .strip_prefix(&root_text)
            .and_then(|relative| relative.strip_suffix("Cargo.toml"))
            .unwrap_or_default()
            .to_owned();
        let dependencies = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|dependency| dependency["path"].is_string())
            .filter_map(|dependency| dependency["name"].as_str().map(str::to_owned))
            .collect();
        members.insert(
            name.to_owned(),
            Member {
                folder,
                dependencies,
            },
        );
    }
    Ok(members)
}

fn with_dependents(
    changed: BTreeSet<String>,
    members: &BTreeMap<String, Member>,
) -> BTreeSet<String> {
    let mut selected = changed;
    loop {
        let before = selected.len();
        let dependents: Vec<String> = members
            .iter()
            .filter(|(_, member)| {
                member
                    .dependencies
                    .iter()
                    .any(|dependency| selected.contains(dependency))
            })
            .map(|(name, _)| name.clone())
            .collect();
        selected.extend(dependents);
        if selected.len() == before {
            return selected;
        }
    }
}

pub fn affected_packages(files: &[String]) -> Result<Option<Vec<String>>, String> {
    if touches_whole_workspace(files) {
        return Ok(None);
    }
    let members = members()?;
    let changed: BTreeSet<String> = members
        .iter()
        .filter(|(_, member)| {
            !member.folder.is_empty() && files.iter().any(|file| file.starts_with(&member.folder))
        })
        .map(|(name, _)| name.clone())
        .collect();
    Ok(Some(
        with_dependents(changed, &members).into_iter().collect(),
    ))
}
