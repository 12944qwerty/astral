use crate::changes;
use crate::fingerprint;
use crate::flags::Flags;
use crate::repo::{self, strings};
use crate::workflows;

pub const PLUTO_PATHS: [&str; 4] = [
    "packages/addons/plugins",
    "packages/addons/internal",
    "packages/core/lua",
    "packages/core/tests",
];
const SDK_PATH: &str = "packages/sdk";
const LUALS_CACHE: &str = "luals";
const LUALS_INPUTS: [&str; 3] = ["*.lua", ".luarc.json", "packages/sdk/res-images.txt"];
const PLUTO_COMPILE_CHECK: &str = r#"local failures = 0
for index = 1, #arg do
    local handle = assert(io.open(arg[index], "rb"))
    local source = handle:read("a")
    handle:close()
    local chunk, problem = load(source, "@" .. arg[index], "t")
    if not chunk then
        failures = failures + 1
        io.stderr:write(problem, "\n")
    end
end
os.exit(failures == 0)
"#;
const NATIVE_PATTERNS: [&str; 5] = [
    "packages/*.c",
    "packages/*.h",
    "packages/*.m",
    "packages/*.mm",
    "packages/*.cpp",
];
pub fn taplo(arguments: &[String]) -> Result<(), String> {
    repo::run_with_env(
        &repo::path(&[]),
        &[("RUST_LOG", "warn")],
        "taplo",
        arguments,
    )
}

fn clang_format(arguments: &[&str]) -> Result<(), String> {
    let files = repo::tracked_files(&NATIVE_PATTERNS)?;
    if files.is_empty() {
        return Ok(());
    }
    let mut all = strings(arguments);
    all.extend(files);
    repo::run(&repo::path(&[]), "clang-format", &all)
}

const BLAZE_INCOMPLETE: i32 = 3;
const RUSTC_DECIDES_BORROWS: &str = "error[borrows]";

fn blaze_check(root: &std::path::Path) -> Result<(), String> {
    let output = std::process::Command::new("blaze")
        .args(["check", "."])
        .current_dir(root)
        .output()
        .map_err(|error| format!("Failed to run blaze check: {error}"))?;
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let reported_errors = report.lines().any(|line| {
        line.split_whitespace().nth(1).is_some_and(|severity| {
            severity.starts_with("error[") && severity != RUSTC_DECIDES_BORROWS
        })
    });
    match output.status.code() {
        Some(0 | BLAZE_INCOMPLETE) => Ok(()),
        _ if !reported_errors => {
            eprintln!(
                "blaze check reported only borrow errors or could not run every build script; clippy decides"
            );
            Ok(())
        }
        _ => {
            eprint!("{report}");
            Err(format!("blaze check failed: {}", output.status))
        }
    }
}

pub fn blaze_ready() -> bool {
    std::env::var("ASTRAL_BLAZE").as_deref() != Ok("0") && repo::has_command("blaze")
}

pub fn lint_rust() -> Result<(), String> {
    let root = repo::path(&[]);
    repo::run(&root, "cargo", &strings(&["fmt", "--all", "--check"]))?;
    if blaze_ready() {
        blaze_check(&root)?;
    }
    let changed = changes::changed_files();
    let manifests_changed = changed.as_deref().is_none_or(changes::touches_manifests);
    if manifests_changed && repo::has_command("cargo-hakari") {
        repo::run(&root, "cargo", &strings(&["hakari", "generate", "--diff"]))?;
    }
    let scope = match changed.as_deref() {
        Some(files) => changes::affected_packages(files)?,
        None => None,
    };
    clippy(&root, scope.as_deref())
}

fn clippy(root: &std::path::Path, packages: Option<&[String]>) -> Result<(), String> {
    let mut arguments = strings(&["clippy", "--quiet", "--all-targets"]);
    match packages {
        Some([]) => {
            println!("clippy: no Rust crate changed");
            return Ok(());
        }
        Some(names) => {
            println!("clippy: {}", names.join(", "));
            for name in names {
                arguments.extend(strings(&["--package", name]));
            }
        }
        None => arguments.push("--workspace".to_owned()),
    }
    arguments.extend(strings(&["--", "-D", "warnings"]));
    repo::run(root, "cargo", &arguments)
}

pub const CRANELIFT_TOOLCHAIN: &str = "nightly-2026-10-27";
const NIGHTLY_RUSTFLAGS: &str = "-Zthreads=8 -Zshare-generics=y";
const DEPENDENCIES_ON_LLVM: &str = "profile.dev.package.\"*\".codegen-backend=\"llvm\"";

pub fn cranelift_ready() -> bool {
    std::env::var("ASTRAL_CRANELIFT").as_deref() != Ok("0")
        && repo::output(
            &repo::path(&[]),
            "rustup",
            &strings(&[
                "component",
                "list",
                "--installed",
                "--toolchain",
                CRANELIFT_TOOLCHAIN,
            ]),
        )
        .is_ok_and(|installed| installed.contains("rustc-codegen-cranelift"))
}

pub fn test_rust() -> Result<(), String> {
    let root = repo::path(&[]);
    let cranelift = cranelift_ready();
    let target = repo::text(&root.join("target").join("cranelift"));
    let environment: Vec<(&str, &str)> = if cranelift {
        vec![
            ("CARGO_UNSTABLE_CODEGEN_BACKEND", "true"),
            ("CARGO_PROFILE_DEV_CODEGEN_BACKEND", "cranelift"),
            ("CARGO_TARGET_DIR", &target),
            ("RUSTFLAGS", NIGHTLY_RUSTFLAGS),
        ]
    } else {
        Vec::new()
    };
    let mut arguments = Vec::new();
    if cranelift {
        arguments.push(format!("+{CRANELIFT_TOOLCHAIN}"));
    }
    if !repo::has_command("cargo-nextest") {
        return Err(
            "the Rust tests share one binary per crate and need cargo-nextest to run each test in its own process: cargo install cargo-nextest --locked"
                .into(),
        );
    }
    arguments.extend(strings(&[
        "nextest",
        "run",
        "--workspace",
        "--no-fail-fast",
        "--status-level",
        "fail",
    ]));
    if cranelift {
        arguments.extend(["--config".to_owned(), DEPENDENCIES_ON_LLVM.to_owned()]);
    }
    if let Some(partition) = test_partition() {
        arguments.extend(["--partition".to_owned(), format!("hash:{partition}")]);
    }
    repo::run_with_env(&root, &environment, "cargo", &arguments)
}

fn test_partition() -> Option<String> {
    let partition = std::env::var("ASTRAL_TEST_PARTITION").ok()?;
    let (shard, total) = partition.split_once('/')?;
    let valid = shard.parse::<u32>().is_ok_and(|shard| shard > 0)
        && total.parse::<u32>().is_ok_and(|total| total > 0);
    valid.then_some(partition)
}

fn luals_fingerprint() -> Result<String, String> {
    let version = std::process::Command::new("lua-language-server")
        .arg("--version")
        .output()
        .map_err(|error| format!("lua-language-server: {error}"))?;
    fingerprint::of_files(&version.stdout, &LUALS_INPUTS)
}

pub fn typecheck_lua() -> Result<(), String> {
    let fingerprint = luals_fingerprint()?;
    if fingerprint::passed(LUALS_CACHE, &fingerprint) {
        return Ok(());
    }
    run_luals()?;
    fingerprint::record(LUALS_CACHE, &fingerprint)
}

fn run_luals() -> Result<(), String> {
    let logs = repo::scratch()?;
    let result = std::process::Command::new("lua-language-server")
        .arg(format!("--check={}", repo::text(&repo::root()?)))
        .arg(format!(
            "--configpath={}",
            repo::text(&repo::path(&[".luarc.json"]))
        ))
        .arg("--checklevel=Warning")
        .arg(format!("--logpath={}", repo::text(&logs.0)))
        .output()
        .map_err(|error| format!("lua-language-server: {error}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    )
    .replace('\r', "\n");
    if text.contains("no problems found") {
        return Ok(());
    }
    let mut findings: Vec<String> = text
        .lines()
        .filter(|line| line.contains("[Warning]") || line.contains("[Error]"))
        .map(|line| line.trim().to_owned())
        .collect();
    if findings.is_empty() {
        findings.push(text.trim().to_owned());
    }
    Err(format!("lua-language-server:\n{}", findings.join("\n")))
}

pub const PARTS: [&str; 3] = ["rust", "lua", "native"];

pub fn wanted_parts(only: &str) -> Result<Vec<&'static str>, String> {
    if only.is_empty() {
        return Ok(PARTS.to_vec());
    }
    let parts: Vec<&'static str> = PARTS
        .iter()
        .copied()
        .filter(|part| only.split(',').any(|wanted| wanted == *part))
        .collect();
    if parts.len() != only.split(',').count() {
        return Err(format!("--only takes {}", PARTS.join(", ")));
    }
    Ok(parts)
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("lint").string("only", "").parse(arguments)?;
    let parts = wanted_parts(&flags.get("only"))?;
    if parts.contains(&"lua") {
        lint_lua()?;
    }
    if parts.contains(&"native") {
        clang_format(&["--dry-run", "-Werror"])?;
    }
    if parts.contains(&"rust") {
        lint_rust()?;
        crate::rust_magic::check_all()?;
        crate::jni_bindings::check()?;
        crate::android_module::check_stub()?;
    }
    Ok(())
}

pub fn pluto_files() -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for directory in PLUTO_PATHS {
        collect_lua(&repo::path(&[directory]), &mut files)?;
    }
    files.sort();
    Ok(files)
}

fn collect_lua(directory: &std::path::Path, files: &mut Vec<String>) -> Result<(), String> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lua(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "lua") {
            files.push(repo::text(&path));
        }
    }
    Ok(())
}

pub fn check_pluto(files: &[String]) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    let scratch = repo::scratch()?;
    let runner = crate::test::build_lua(&scratch.0)?;
    let script = scratch.0.join("pluto-compile-check.lua");
    std::fs::write(&script, PLUTO_COMPILE_CHECK)
        .map_err(|error| format!("{}: {error}", script.display()))?;
    let output = std::process::Command::new(&runner)
        .arg(&script)
        .args(files)
        .current_dir(repo::path(&[]))
        .output()
        .map_err(|error| format!("{runner}: {error}"))?;
    let report = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if output.status.success() && report.is_empty() {
        return Ok(());
    }
    Err(format!("pluto:\n{report}"))
}

fn lint_lua() -> Result<(), String> {
    let root = repo::path(&[]);
    repo::run(&root, "stylua", &strings(&["--check", SDK_PATH]))?;
    taplo(&strings(&["lint"]))?;
    taplo(&strings(&["format", "--check"]))?;
    check_pluto(&pluto_files()?)?;
    typecheck_lua()?;
    crate::lua_enums::check_plugins()?;
    crate::lua_permissions::check_plugins()?;
    crate::lua_icons::check_plugins()?;
    crate::lua_enums::sync_sdk(true)?;
    workflows::lint_all()
}

pub fn format(_: &[String]) -> Result<(), String> {
    let root = repo::path(&[]);
    repo::run(&root, "stylua", &strings(&[SDK_PATH]))?;
    taplo(&strings(&["format"]))?;
    clang_format(&["-i"])?;
    repo::run(&repo::path(&[]), "cargo", &strings(&["fmt", "--all"]))?;
    workflows::format_all()
}
