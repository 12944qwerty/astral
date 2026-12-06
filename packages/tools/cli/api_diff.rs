use std::collections::BTreeSet;

use crate::flags::Flags;
use crate::repo::{self, strings};

const LIBRARY: &str = "packages/sdk/library/astral.lua";
const PERMISSIONS: &str = "packages/sdk/permissions.toml";
const VERSION_SOURCE: &str = "packages/core/lua/mod.rs";
const VERSION_MARKER: &str = "ApiVersion::new(";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ApiChanges {
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

fn function_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix("function ")?;
    let name = &rest[..rest.find('(')?];
    Some(format!("function {name}"))
}

fn enum_members(library: &str) -> Vec<String> {
    let mut members = Vec::new();
    let mut current: Option<&str> = None;
    for line in library.lines() {
        if let Some(name) = line.strip_prefix("---@enum ") {
            current = Some(name.trim());
            continue;
        }
        let Some(name) = current else { continue };
        let trimmed = line.trim();
        if trimmed.starts_with('}') {
            current = None;
        } else if let Some((member, _)) = trimmed.split_once(" = ")
            && !trimmed.starts_with("local ")
        {
            members.push(format!("enum {name}.{member}"));
        }
    }
    members
}

fn permission_entries(permissions: &str) -> Vec<String> {
    permissions
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .filter(|(key, _)| key.starts_with('"'))
        .map(|(key, value)| format!("permission {} = {}", key.trim_matches('"'), value.trim()))
        .collect()
}

pub fn surface(library: &str, permissions: &str) -> BTreeSet<String> {
    library
        .lines()
        .filter_map(function_name)
        .chain(enum_members(library))
        .chain(permission_entries(permissions))
        .collect()
}

const SEMVER_PARTS: usize = 3;

pub fn api_version(source: &str) -> Option<String> {
    let start = source.find(VERSION_MARKER)? + VERSION_MARKER.len();
    let arguments = &source[start..start + source[start..].find(')')?];
    let parts: Vec<&str> = arguments.split(',').map(str::trim).collect();
    (parts.len() == SEMVER_PARTS).then(|| parts.join("."))
}

pub fn changes(base: &BTreeSet<String>, head: &BTreeSet<String>) -> ApiChanges {
    ApiChanges {
        removed: base.difference(head).cloned().collect(),
        added: head.difference(base).cloned().collect(),
    }
}

pub fn verdict(changes: &ApiChanges, base_version: &str, head_version: &str) -> Result<(), String> {
    if base_version != head_version || (changes.removed.is_empty() && changes.added.is_empty()) {
        return Ok(());
    }
    let listed = changes
        .removed
        .iter()
        .map(|item| format!("  - {item}"))
        .chain(changes.added.iter().map(|item| format!("  + {item}")))
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!(
        "the SDK changed since the base but API_VERSION is still {head_version}; bump it in {VERSION_SOURCE}:\n{listed}"
    ))
}

fn git(arguments: &[&str]) -> Result<String, String> {
    repo::output(&repo::path(&[]), "git", &strings(arguments))
}

fn release_version(tag: &str) -> Option<Vec<u32>> {
    tag.strip_prefix('v')?
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

fn latest_release() -> Result<String, String> {
    let listed = git(&["ls-remote", "--tags", "--refs", "origin", "v*"])?;
    listed
        .lines()
        .filter_map(|line| line.split_once("refs/tags/").map(|(_, tag)| tag.trim()))
        .filter_map(|tag| release_version(tag).map(|version| (version, tag.to_owned())))
        .max()
        .map(|(_, tag)| tag)
        .ok_or_else(|| "origin has no release tags".into())
}

fn ensure_available(reference: &str) -> Result<(), String> {
    if git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{reference}^{{commit}}"),
    ])
    .is_ok()
    {
        return Ok(());
    }
    git(&["fetch", "--quiet", "--depth=1", "origin", "tag", reference]).map(|_| ())
}

fn file_at(reference: &str, path: &str) -> Result<String, String> {
    git(&["show", &format!("{reference}:{path}")])
}

fn version_of(source: &str, label: &str) -> Result<String, String> {
    api_version(source).ok_or_else(|| format!("Failed to read API_VERSION at {label}"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("api diff").string("base", "").parse(arguments)?;
    match arguments.first().map(String::as_str) {
        Some("diff") => {}
        _ => return Err("usage: api diff [--base <ref>]".into()),
    }
    let base = match flags.get("base") {
        reference if !reference.is_empty() => reference,
        _ => latest_release()?,
    };
    ensure_available(&base)?;
    let base_surface = surface(&file_at(&base, LIBRARY)?, &file_at(&base, PERMISSIONS)?);
    let head_surface = surface(
        &repo::read(&repo::path(&[LIBRARY]))?,
        &repo::read(&repo::path(&[PERMISSIONS]))?,
    );
    let found = changes(&base_surface, &head_surface);
    let base_version = version_of(&file_at(&base, VERSION_SOURCE)?, &base)?;
    let head_version = version_of(&repo::read(&repo::path(&[VERSION_SOURCE]))?, "HEAD")?;
    verdict(&found, &base_version, &head_version)?;
    println!(
        "API {base_version} ({base}) -> {head_version}: {} removed, {} added",
        found.removed.len(),
        found.added.len()
    );
    Ok(())
}
