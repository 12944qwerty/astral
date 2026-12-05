use std::path::{Path, PathBuf};
use std::process::Command;

use crate::flags::{Flags, environment};
use crate::repo;

const PROFILE_FILE: &str = "astral-core.profdata";
const TRAINING_TESTS: &[&str] = &[
    "wire_rewrites",
    "wire_state",
    "wire_edit_children",
    "wire_mentions",
    "lua_host",
    "rich",
];

pub fn profile_path() -> Option<PathBuf> {
    let explicit = environment("ASTRAL_PGO_PROFILE");
    let path = if explicit.is_empty() {
        repo::path(&["target", "pgo", PROFILE_FILE])
    } else {
        PathBuf::from(explicit)
    };
    path.is_file().then_some(path)
}

pub fn release_rustflags() -> Option<String> {
    if repo::rust_profile() != "release" {
        return None;
    }
    profile_path().map(|profile| {
        format!(
            "-Cprofile-use={} -Cllvm-args=-no-pgo-warn-mismatch",
            profile.display()
        )
    })
}

fn sysroot_tool(name: &str) -> Result<PathBuf, String> {
    let output = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .map_err(|error| format!("rustc: {error}"))?;
    let host = Command::new("rustc")
        .args(["--print", "host-tuple"])
        .output()
        .map_err(|error| format!("rustc: {error}"))?;
    let sysroot = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let host = String::from_utf8_lossy(&host.stdout).trim().to_owned();
    let tool = Path::new(&sysroot)
        .join("lib/rustlib")
        .join(host)
        .join("bin")
        .join(name);
    if tool.is_file() {
        return Ok(tool);
    }
    let status = Command::new("rustup")
        .args(["component", "add", "llvm-tools"])
        .status()
        .map_err(|error| format!("rustup: {error}"))?;
    if status.success() && tool.is_file() {
        Ok(tool)
    } else {
        Err(format!(
            "{} is missing; run rustup component add llvm-tools",
            tool.display()
        ))
    }
}

fn train_module(raw: &Path, target: &Path, module: &str) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(repo::path(&[]))
        .env("RUSTFLAGS", format!("-Cprofile-generate={}", raw.display()))
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_PROFILE_RELEASE_LTO", "off")
        .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16")
        .args([
            "test",
            "--quiet",
            "--release",
            "-p",
            "astral-core",
            "--test",
            "core",
            "--",
        ])
        .arg(format!("{module}::"))
        .arg("--test-threads=1")
        .status()
        .map_err(|error| format!("cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the instrumented astral-core {module} tests failed"
        ))
    }
}

fn train(raw: &Path, target: &Path) -> Result<(), String> {
    if raw.exists() {
        std::fs::remove_dir_all(raw).map_err(|error| error.to_string())?;
    }
    std::fs::create_dir_all(raw).map_err(|error| error.to_string())?;
    TRAINING_TESTS
        .iter()
        .try_for_each(|module| train_module(raw, target, module))
}

fn merge(raw: &Path, output: &Path) -> Result<(), String> {
    let profiles: Vec<PathBuf> = std::fs::read_dir(raw)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "profraw")
        })
        .collect();
    if profiles.is_empty() {
        return Err(format!("no profiles were written to {}", raw.display()));
    }
    let status = Command::new(sysroot_tool("llvm-profdata")?)
        .arg("merge")
        .arg("-o")
        .arg(output)
        .args(&profiles)
        .status()
        .map_err(|error| format!("llvm-profdata: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("llvm-profdata could not merge the profiles".into())
    }
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let default = repo::text(&repo::path(&["target", "pgo", PROFILE_FILE]));
    let flags = Flags::new("pgo")
        .string("output", &default)
        .parse(arguments)?;
    let work = repo::path(&["target", "pgo"]);
    let raw = work.join("raw");
    train(&raw, &work.join("build"))?;
    let output = PathBuf::from(flags.get("output"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    merge(&raw, &output)?;
    println!("{}", output.display());
    Ok(())
}
