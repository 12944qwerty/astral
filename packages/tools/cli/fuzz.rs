use std::path::PathBuf;

use crate::files;
use crate::flags::Flags;
use crate::repo::{self, strings};

pub fn core_library(release: bool) -> Result<String, String> {
    let mut arguments = strings(&["build", "--quiet", "-p", "astral-core"]);
    if release {
        arguments.push("--release".into());
    }
    repo::run(&repo::path(&[]), "cargo", &arguments)?;
    Ok(repo::text(&repo::path(&[
        "target",
        if release { "release" } else { "debug" },
        "libastral_core.a",
    ])))
}

pub fn cxx_runtime() -> &'static str {
    if cfg!(target_os = "macos") {
        "-lc++"
    } else {
        "-lstdc++"
    }
}

const FUZZ_TOOLCHAIN: &str = "+nightly-2026-10-27";

pub fn fuzz(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("fuzz")
        .string("seconds", "60")
        .string("corpus", "")
        .parse(arguments)?;
    let work = repo::scratch()?;
    let crate_root = repo::path(&["packages", "core", "fuzz"]);
    let corpus = if flags.get("corpus").is_empty() {
        let corpus = work.0.join("corpus");
        std::fs::create_dir_all(&corpus).map_err(|error| error.to_string())?;
        for seed in files::glob(&crate_root.join("corpus").join("rewrite").join("*")) {
            files::copy(&seed, &corpus.join(seed.file_name().unwrap_or_default()))?;
        }
        corpus
    } else {
        PathBuf::from(flags.get("corpus"))
    };
    let artifacts = work.0.join("artifacts");
    std::fs::create_dir_all(&artifacts).map_err(|error| error.to_string())?;
    let result = repo::run(
        &crate_root,
        "cargo",
        &[
            FUZZ_TOOLCHAIN.to_owned(),
            "fuzz".into(),
            "run".into(),
            "rewrite".into(),
            repo::text(&corpus),
            "--".into(),
            format!("-max_total_time={}", flags.get("seconds")),
            format!("-artifact_prefix={}/", repo::text(&artifacts)),
            "-print_final_stats=1".into(),
        ],
    );
    let crashes = files::glob(&artifacts.join("*"));
    if !crashes.is_empty() {
        let kept = repo::path(&["fuzz-crashes"]);
        for crash in &crashes {
            let _ = files::copy(crash, &kept.join(crash.file_name().unwrap_or_default()));
        }
        let names: Vec<String> = crashes.iter().map(|crash| repo::text(crash)).collect();
        return Err(format!(
            "the rewriter crashed on {} input(s), saved in fuzz-crashes/: {}",
            crashes.len(),
            names.join(", ")
        ));
    }
    result
}

pub fn bench(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("bench").parse(arguments)?;
    let mut arguments = strings(&[
        "bench",
        "--quiet",
        "-p",
        "astral-core",
        "--bench",
        "rewrite",
        "--",
    ]);
    arguments.extend(flags.rest);
    repo::run(&repo::path(&[]), "cargo", &arguments)
}

pub fn replay(arguments: &[String]) -> Result<(), String> {
    let usage = || {
        "usage: astral replay [--out <directory>] <plugin folder>... <capture directory or .bin batches>".to_owned()
    };
    let (mut plugins, mut batches) = (Vec::new(), Vec::new());
    let mut output = None;
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        if argument == "--out" {
            output = arguments.next().map(PathBuf::from);
            continue;
        }
        let path = PathBuf::from(argument);
        if path.is_dir() && path.join("manifest.toml").exists() {
            plugins.push(argument.clone());
        } else if path.is_dir() {
            batches.extend(
                files::glob(&path.join("*.bin"))
                    .iter()
                    .map(|batch| repo::text(batch)),
            );
        } else if argument.ends_with(".bin") {
            batches.push(argument.clone());
        } else if !path.exists() {
            return Err(format!("{argument}: no such file or directory"));
        }
    }
    if plugins.is_empty() || batches.is_empty() {
        return Err(usage());
    }
    batches.sort();
    replay_batches(&plugins, &batches, output.as_deref())
}

const SETTINGS_RECHECK_MS: u64 = 500;

fn plugin_root(plugins: &[String]) -> Result<repo::Scratch, String> {
    let work = repo::scratch()?;
    let root = work.0.join("plugins");
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    for (index, plugin) in plugins.iter().enumerate() {
        let source = std::fs::canonicalize(plugin).map_err(|error| format!("{plugin}: {error}"))?;
        std::os::unix::fs::symlink(&source, root.join(index.to_string()))
            .map_err(|error| error.to_string())?;
    }
    Ok(work)
}

fn replay_batches(
    plugins: &[String],
    batches: &[String],
    output: Option<&std::path::Path>,
) -> Result<(), String> {
    if let Some(output) = output {
        std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
    }
    use astral_core::lua::host::{self as lua_host, Config};
    let work = plugin_root(plugins)?;
    let settings = repo::text(&work.0.join("settings.toml"));
    let handle = unsafe {
        astral_core::settings::store::astral_settings_open(
            settings.as_ptr().cast(),
            settings.len(),
            SETTINGS_RECHECK_MS,
        )
    };
    if let Some(mut store) = unsafe { astral_core::settings::store::store(handle) } {
        store.set("astral", "developer-mode", serde_json::Value::Bool(true));
        store.save();
    }
    lua_host::start(
        vec![repo::text(&work.0.join("plugins"))],
        handle,
        true,
        Config {
            storage_path: repo::text(&work.0.join("storage.sqlite")),
            ..Config::default()
        },
    );
    astral_core::app::install_decorators();
    let (mut replayed, mut rewritten) = (0usize, 0usize);
    for batch in batches {
        let bytes = std::fs::read(batch).map_err(|error| format!("{batch}: {error}"))?;
        if bytes.is_empty() {
            continue;
        }
        replayed += 1;
        let changed = astral_core::app::rewrite(&bytes);
        if changed.is_some() {
            rewritten += 1;
        }
        if let Some(output) = output {
            let name = PathBuf::from(batch)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            std::fs::write(output.join(&name), &bytes).map_err(|error| error.to_string())?;
            if let Some(changed) = &changed {
                std::fs::write(output.join(format!("{name}.out")), changed)
                    .map_err(|error| error.to_string())?;
            }
            astral_core::app::request_decoration_refresh();
            let refreshed = astral_core::app::pending_updates();
            if !refreshed.is_empty() {
                std::fs::write(output.join(format!("{name}.refresh")), refreshed)
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    let stats = astral_core::wire::decorate::astral_wire_stats();
    println!(
        "replayed {replayed} batches ({rewritten} rewritten): {} authors, {} tagged",
        stats.authors, stats.tagged
    );
    let failures: Vec<String> = lua_host::plugins_json()
        .as_array()
        .into_iter()
        .flatten()
        .filter(|plugin| {
            plugin["failed"].as_bool() == Some(true)
                || !plugin["running"].as_bool().unwrap_or(false)
        })
        .map(|plugin| {
            format!(
                "{}: {}",
                plugin["id"].as_str().unwrap_or_default(),
                plugin["error"].as_str().unwrap_or("not running")
            )
        })
        .collect();
    lua_host::stop();
    for failure in &failures {
        println!("error {failure}");
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} plugin(s) failed during the replay",
            failures.len()
        ))
    }
}
