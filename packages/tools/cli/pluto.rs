use crate::flags::Flags;
use crate::repo::{self, strings};
use std::path::Path;

const SUBMODULE: [&str; 2] = ["vendor", "pluto"];

fn git(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    repo::output(directory, "git", &strings(arguments)).map(|text| text.trim().to_owned())
}

fn release_tags(pluto: &Path) -> Result<Vec<String>, String> {
    let listed = git(pluto, &["tag", "--list", "--sort=-v:refname"])?;
    Ok(listed
        .lines()
        .map(str::trim)
        .filter(|tag| is_release(tag))
        .map(str::to_owned)
        .collect())
}

const SEMVER_PARTS: usize = 3;

pub fn is_release(tag: &str) -> bool {
    let parts: Vec<&str> = tag.trim_start_matches('v').split('.').collect();
    parts.len() == SEMVER_PARTS
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn current_tag(pluto: &Path) -> String {
    git(pluto, &["describe", "--tags", "--exact-match"]).unwrap_or_else(|_| "untagged".into())
}

fn verify() -> Result<(), String> {
    let work = repo::scratch()?;
    crate::test::test_lua(&work.0)?;
    let running = crate::stand_in::run_stand_in(&work.0.join("stand-in"), "")?;
    println!("stand-in Phoenix: {running} plugins ran without errors");
    crate::lint::check_pluto(&crate::lint::pluto_files()?)
}

fn update(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("pluto update")
        .string("tag", "")
        .boolean("check")
        .parse(arguments)?;
    let pluto = repo::path(&SUBMODULE);
    git(&pluto, &["fetch", "--tags", "--quiet", "origin"])?;
    let wanted = match flags.get("tag") {
        tag if !tag.is_empty() => tag,
        _ => release_tags(&pluto)?
            .into_iter()
            .next()
            .ok_or("Pluto has no release tags")?,
    };
    let before = current_tag(&pluto);
    if before == wanted {
        println!("Pluto is already on {wanted}");
    } else if flags.flag("check") {
        return Err(format!(
            "Pluto {wanted} is out; vendor/pluto is on {before}"
        ));
    } else {
        git(&pluto, &["checkout", "--quiet", &wanted])?;
        println!("Pluto {before} -> {wanted}");
    }
    if flags.flag("check") {
        return Ok(());
    }
    verify()?;
    println!("Pluto {wanted} passes every plugin test, the stand-in and the compile check");
    Ok(())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    match arguments.split_first() {
        Some((command, rest)) if command == "update" => update(rest),
        _ => Err("usage: pluto update [--tag <tag>] [--check]".into()),
    }
}
