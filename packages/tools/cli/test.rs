use std::path::Path;

use crate::fingerprint;
use crate::flags::{Flags, environment};
use crate::lint;
use crate::repo::{self, strings};
use crate::signing;

const WIRE_CACHE: &str = "wire";
const WIRE_INPUTS: [&str; 5] = [
    "packages/core",
    "packages/workspace-hack",
    "packages/ios/tests/phoenix-wire-test.c",
    "packages/ios/tests/support",
    "Cargo.lock",
];

fn wire_fingerprint() -> Result<String, String> {
    let compiler = std::process::Command::new("clang")
        .arg("--version")
        .output()
        .map_err(|error| format!("clang: {error}"))?;
    fingerprint::of_files(&compiler.stdout, &WIRE_INPUTS)
}

pub fn test_wire(work: &Path) -> Result<(), String> {
    let fingerprint = wire_fingerprint()?;
    if fingerprint::passed(WIRE_CACHE, &fingerprint) {
        println!("wire harness: unchanged since its last pass");
        return Ok(());
    }
    run_wire(work)?;
    fingerprint::record(WIRE_CACHE, &fingerprint)
}

fn run_wire(work: &Path) -> Result<(), String> {
    let ios = repo::path(&["packages", "ios"]);
    let binary = repo::text(&work.join("phoenix-wire-test"));
    let mut arguments = strings(&[
        "-Wall",
        "-Wextra",
        "-Werror",
        "-g",
        "-fsanitize=address,undefined",
        "tests/phoenix-wire-test.c",
        "tests/support/wire-parser.c",
    ]);
    arguments.push(format!(
        "-I{}",
        repo::text(&repo::path(&["packages", "core", "wire"]))
    ));
    arguments.push(crate::fuzz::core_library(false)?);
    arguments.extend(strings(&["-lm", crate::fuzz::cxx_runtime(), "-o", &binary]));
    repo::run(&ios, "clang", &arguments)?;
    repo::run(&ios, &binary, &[])
}

fn pluto_runner_sources() -> Result<Vec<std::path::PathBuf>, String> {
    let mut sources = Vec::new();
    for directory in [
        repo::path(&["vendor", "pluto", "src"]),
        repo::path(&["vendor", "pluto", "src", "vendor", "Soup", "soup"]),
    ] {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let compiled = path.extension().is_some_and(|extension| extension == "cpp");
            if compiled && path.file_stem().is_some_and(|stem| stem != "luac") {
                sources.push(path);
            }
        }
    }
    sources.sort();
    Ok(sources)
}

fn compile_runner_object(source: &Path, object: &Path, optimization: &str) -> Result<(), String> {
    let status = std::process::Command::new("c++")
        .args(["-std=c++17", optimization, "-w", "-DLUA_USE_POSIX", "-c"])
        .arg(source)
        .arg("-o")
        .arg(object)
        .status()
        .map_err(|error| format!("c++ for {}: {error}", source.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("could not compile {}", source.display()))
    }
}

pub fn build_lua(_work: &Path) -> Result<String, String> {
    build_pluto("-O1")
}

pub fn build_pluto(optimization: &str) -> Result<String, String> {
    let pluto = repo::path(&["vendor", "pluto"]);
    let revision = repo::output(
        &pluto,
        "git",
        &strings(&["rev-parse", "--short=12", "HEAD"]),
    )?;
    let directory = repo::path(&["target", "pluto-runner"]);
    let level = optimization.trim_start_matches('-');
    let binary = directory.join(format!("pluto-{}-{level}", revision.trim()));
    if binary.exists() {
        return Ok(repo::text(&binary));
    }
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let sources = pluto_runner_sources()?;
    let objects: Vec<std::path::PathBuf> = (0..sources.len())
        .map(|index| directory.join(format!("runner-{level}-{index}.o")))
        .collect();
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let pairs: Vec<_> = sources.iter().zip(&objects).collect();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = pairs
            .chunks(pairs.len().div_ceil(workers))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|(source, object)| {
                            compile_runner_object(source, object, optimization).err()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    if let Some(failure) = failures.first() {
        return Err(failure.clone());
    }
    let mut arguments: Vec<String> = objects.iter().map(|object| repo::text(object)).collect();
    arguments.extend(strings(&["-o", &repo::text(&binary), "-lm", "-lresolv"]));
    if cfg!(target_os = "linux") {
        arguments.extend(strings(&["-ldl", "-lpthread"]));
    } else {
        arguments.push("-lreadline".into());
    }
    repo::run(&repo::path(&[]), "c++", &arguments)?;
    Ok(repo::text(&binary))
}

pub fn enum_table() -> String {
    let mut out = String::from("{\n");
    for (name, members) in astral_core::lua::enums::ALL {
        out.push_str(&format!("\t{name} = {{\n"));
        for (member, value) in *members {
            out.push_str(&format!("\t\t{member} = {value:?},\n"));
        }
        out.push_str("\t},\n");
    }
    for (name, members) in astral_core::lua::enums::ALL_NUMBERS {
        out.push_str(&format!("\t{name} = {{\n"));
        for (member, value) in *members {
            out.push_str(&format!("\t\t{member} = {value},\n"));
        }
        out.push_str("\t},\n");
    }
    out.push('}');
    out
}

fn enum_arguments(work: &Path) -> Result<[String; 2], String> {
    let path = work.join("enums.lua");
    std::fs::write(&path, format!("return {}\n", enum_table()))
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))?;
    let preamble = repo::path(&["packages", "tools", "support", "enum-preamble.lua"]);
    Ok([repo::text(&preamble), repo::text(&path)])
}

pub fn test_lua(work: &Path) -> Result<(), String> {
    let root = repo::path(&[]);
    let lua = build_lua(work)?;
    let [preamble, enums] = enum_arguments(work)?;
    let prelude = repo::text(&repo::path(&["packages", "core", "lua", "prelude.lua"]));
    repo::run(
        &root,
        &lua,
        &[
            preamble.clone(),
            enums.clone(),
            repo::text(&repo::path(&[
                "packages",
                "core",
                "tests",
                "prelude-test.lua",
            ])),
            prelude.clone(),
        ],
    )?;
    let mut folders = repo::plugin_folders()?;
    folders.extend(repo::internal_plugin_folders()?);
    for folder in folders {
        let manifest = signing::read_manifest(&folder)?;
        let Ok(entries) = std::fs::read_dir(folder.join("tests")) else {
            continue;
        };
        let mut tests: Vec<_> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "lua"))
            .collect();
        tests.sort();
        for test in tests {
            repo::run(
                &root,
                &lua,
                &[
                    preamble.clone(),
                    enums.clone(),
                    repo::text(&test),
                    repo::text(&folder.join(&manifest.main)),
                    prelude.clone(),
                ],
            )?;
        }
    }
    Ok(())
}

pub fn test_signatures() -> Result<(), String> {
    let key = signing::public_key()?;
    let folders = repo::plugin_folders()?;
    for folder in &folders {
        signing::verify_plugin(folder, &key)?;
        signing::verify_bytecode(folder)?;
    }
    for folder in repo::internal_plugin_folders()? {
        signing::verify_bytecode(&folder)?;
    }
    for folder in repo::pack_folders()? {
        signing::verify_pack(&folder, &key)?;
    }
    signing::verify_catalog(&key)
}

fn test_locator(work: &Path, phoenix: &str) -> Result<(), String> {
    let binary = repo::text(&work.join("locate-test"));
    let sources = repo::path(&["packages", "ios"]);
    let mut arguments = strings(&["-Wall", "-Wextra", "-Werror", "-O1", "tests/locate-test.c"]);
    arguments.push(format!(
        "-I{}",
        repo::text(&repo::path(&["packages", "core", "wire"]))
    ));
    arguments.extend([
        crate::fuzz::core_library(false)?,
        "-o".into(),
        binary.clone(),
    ]);
    repo::run(&sources, "clang", &arguments)?;
    repo::run(&sources, &binary, &[phoenix.to_owned()])
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("test")
        .string("phoenix", &environment("ASTRAL_PHOENIX_BINARY"))
        .string("only", "")
        .parse(arguments)?;
    let parts = lint::wanted_parts(&flags.get("only"))?;
    let work = repo::scratch()?;
    if parts.contains(&"rust") {
        lint::test_rust()?;
    }
    if parts.contains(&"native") {
        test_wire(&work.0)?;
        let phoenix = flags.get("phoenix");
        if !phoenix.is_empty() {
            test_locator(&work.0, &phoenix)?;
        }
    }
    if parts.contains(&"lua") {
        test_lua(&work.0)?;
        let running = crate::stand_in::run_stand_in(&work.0.join("stand-in"), "")?;
        println!("stand-in Phoenix: {running} plugins ran without errors");
        test_signatures()?;
        crate::readme::test()?;
        crate::catalog::test()?;
    }
    Ok(())
}
