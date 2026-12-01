use std::path::Path;
use std::process::Command;

use crate::repo;

const KINDS_ENUM: &str = "pub enum AstralRequestKind {";
pub const CBINDGEN_VERSION: &str = "0.29.4";
const CBINDGEN_INSTALL: &str = "cargo install cbindgen --version 0.29.4 --locked";

pub fn request_kinds(bridge: &str) -> Result<Vec<String>, String> {
    let start = bridge
        .find(KINDS_ENUM)
        .ok_or("bridge.rs has no AstralRequestKind enum")?
        + KINDS_ENUM.len();
    let end = start
        + bridge[start..]
            .find('}')
            .ok_or("AstralRequestKind has no end")?;
    Ok(bridge[start..end]
        .lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

pub fn kinds_header(kinds: &[String]) -> String {
    let entries: Vec<String> = kinds.iter().map(|kind| format!("    X({kind})")).collect();
    format!(
        "#ifndef ASTRAL_REQUEST_KINDS_H\n#define ASTRAL_REQUEST_KINDS_H\n\n#define ASTRAL_REQUEST_KINDS(X) \\\n{}\n\n#endif\n",
        entries.join(" \\\n")
    )
}

fn write_if_changed(path: &Path, contents: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(());
    }
    std::fs::write(path, contents)
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))
}

fn check_cbindgen() -> Result<(), String> {
    let output = Command::new("cbindgen")
        .arg("--version")
        .output()
        .map_err(|error| format!("Failed to run cbindgen ({CBINDGEN_INSTALL}): {error}"))?;
    let version = String::from_utf8_lossy(&output.stdout);
    version
        .split_whitespace()
        .any(|word| word == CBINDGEN_VERSION)
        .then_some(())
        .ok_or_else(|| {
            format!(
                "cbindgen {CBINDGEN_VERSION} is needed, found {}: {CBINDGEN_INSTALL}",
                version.trim()
            )
        })
}

fn write_bindings(native: &Path, header: &Path) -> Result<(), String> {
    check_cbindgen()?;
    let status = Command::new("cbindgen")
        .arg("--quiet")
        .arg("--config")
        .arg(native.join("cbindgen.toml"))
        .arg("--output")
        .arg(header)
        .arg(native)
        .status()
        .map_err(|error| {
            format!("Failed to run cbindgen (cargo install cbindgen --locked): {error}")
        })?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cbindgen failed: {status}"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    if !arguments.is_empty() {
        return Err("usage: astral headers".into());
    }
    let root = repo::root()?;
    let native = root.join("packages/ios/native");
    let generated = root.join("packages/ios/.theos/generated");
    std::fs::create_dir_all(&generated).map_err(|error| error.to_string())?;
    let bridge =
        std::fs::read_to_string(native.join("bridge.rs")).map_err(|error| error.to_string())?;
    write_if_changed(
        &generated.join("AstralRequestKinds.h"),
        &kinds_header(&request_kinds(&bridge)?),
    )?;
    write_bindings(&native, &generated.join("Astral.h"))
}
