use crate::flags::Flags;
use crate::release_notes;
use crate::repo;
use crate::version_bump::{Level, next, replace_first_value};

const CRATES: [&[&str]; 5] = [
    &["packages", "core", "Cargo.toml"],
    &["packages", "tools", "Cargo.toml"],
    &["packages", "ios", "native", "Cargo.toml"],
    &["packages", "android", "native", "Cargo.toml"],
    &["packages", "crash-intake", "Cargo.toml"],
];

fn git(arguments: &[&str]) -> Result<String, String> {
    repo::output(
        &repo::path(&[]),
        "git",
        &arguments
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect::<Vec<_>>(),
    )
}

pub fn last_release() -> Option<String> {
    git(&["tag", "--list", "v[0-9]*", "--sort=-v:refname"])
        .ok()?
        .lines()
        .find(|tag| !tag.contains('-'))
        .map(str::to_owned)
}

fn breaking_or_feature(subject: &str) -> bool {
    let head = subject.split_once(": ").map_or("", |(head, _)| head);
    head.ends_with('!') || release_notes::parse(subject).is_some_and(|change| change.kind == "feat")
}

pub fn level_for(subjects: &[String]) -> Level {
    if subjects.iter().any(|subject| breaking_or_feature(subject)) {
        Level::Minor
    } else {
        Level::Patch
    }
}

fn subjects_since(tag: &str) -> Result<Vec<String>, String> {
    Ok(
        git(&["log", "--no-merges", "--format=%s", &format!("{tag}..HEAD")])?
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

fn set_value(parts: &[&str], from_section: &str, key: &str, version: &str) -> Result<(), String> {
    let path = repo::path(parts);
    let text = format!("\n{}", repo::read(&path)?);
    let from = text
        .find(from_section)
        .ok_or_else(|| format!("{}: no {from_section}", path.display()))?;
    let updated = replace_first_value(&text, from, key, version)
        .ok_or_else(|| format!("{}: no {key} after {from_section}", path.display()))?;
    std::fs::write(&path, &updated[1..]).map_err(|error| format!("{}: {error}", path.display()))
}

fn set_control_version(version: &str) -> Result<(), String> {
    let path = repo::path(&["packages", "ios", "control"]);
    let text = repo::read(&path)?;
    let updated: Vec<String> = text
        .lines()
        .map(|line| {
            if line.starts_with("Version: ") {
                format!("Version: {version}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    std::fs::write(&path, updated.join("\n") + "\n")
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn write_version(version: &str) -> Result<(), String> {
    std::fs::write(repo::path(&["version.txt"]), format!("{version}\n"))
        .map_err(|error| format!("version.txt: {error}"))?;
    set_value(
        &["packages", "catalog", "index.toml"],
        "\n[astral]",
        "version",
        version,
    )?;
    set_control_version(version)?;
    for parts in CRATES {
        set_value(parts, "\n[package]", "version", version)?;
    }
    repo::run(
        &repo::path(&[]),
        "cargo",
        &[
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--no-deps",
        ]
        .map(str::to_owned),
    )
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("release")
        .boolean("minor")
        .boolean("patch")
        .boolean("dry-run")
        .parse(arguments)?;
    let current = repo::read(&repo::path(&["version.txt"]))?.trim().to_owned();
    let previous = last_release();
    let subjects = match &previous {
        Some(tag) => subjects_since(tag)?,
        None => Vec::new(),
    };
    let level = match Level::from_flags(flags.flag("minor"), flags.flag("patch"))? {
        Some(level) => level,
        None if previous.is_none() => Level::Minor,
        None => level_for(&subjects),
    };
    let version = next(&current, level)?;
    println!(
        "astral {current} -> {version} ({level:?}, since {})",
        previous.as_deref().unwrap_or("the start")
    );
    println!("\n{}", release_notes::notes(&subjects));
    if flags.flag("dry-run") {
        return Ok(());
    }
    write_version(&version)?;
    crate::signing::run(&[])?;
    println!(
        "\nmerge the version change, then tag it: git tag v{version} <merge commit> && git push origin v{version}"
    );
    Ok(())
}
