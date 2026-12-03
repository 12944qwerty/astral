use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const VENDOR: &str = "../../../vendor";

fn tool(name: &str, fallback: &str) -> String {
    env::var(name).unwrap_or_else(|_| fallback.to_owned())
}

fn start_compile(
    compiler: &str,
    source: &Path,
    object: &Path,
    flags: &[&str],
) -> std::process::Child {
    println!("cargo:rerun-if-changed={}", source.display());
    Command::new(compiler)
        .args(["-c", "-O2", "-fPIC", "-w", "-fvisibility=hidden"])
        .args(flags)
        .arg(source)
        .arg("-o")
        .arg(object)
        .spawn()
        .unwrap_or_else(|error| panic!("{compiler} for {}: {error}", source.display()))
}

fn finish_compile(source: &Path, mut compile: std::process::Child) {
    let status = compile
        .wait()
        .unwrap_or_else(|error| panic!("compiling {}: {error}", source.display()));
    assert!(status.success(), "could not compile {}", source.display());
}

const PLUTO_FLAGS: [&str; 3] = ["-std=c++17", "-DLUA_USE_POSIX", "-DLUA_USE_LONGJMP"];

fn pluto_sources() -> Vec<PathBuf> {
    let root = Path::new(VENDOR).join("..");
    let list = root.join("packages/core/lua/pluto/sources.txt");
    println!("cargo:rerun-if-changed={}", list.display());
    std::fs::read_to_string(&list)
        .expect("pluto sources.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| root.join(line))
        .collect()
}

fn compile_pluto(compiler: &str, output: &Path) -> Vec<PathBuf> {
    let include = Path::new(VENDOR).join("pluto/src");
    let include_flag = format!("-I{}", include.display());
    let sources = pluto_sources();
    let objects: Vec<PathBuf> = (0..sources.len())
        .map(|index| output.join(format!("pluto-{index}.o")))
        .collect();
    let mut flags = PLUTO_FLAGS.to_vec();
    flags.push(&include_flag);
    let compiles: Vec<_> = sources
        .iter()
        .zip(&objects)
        .map(|(source, object)| (source, start_compile(compiler, source, object, &flags)))
        .collect();
    for (source, compile) in compiles {
        finish_compile(source, compile);
    }
    objects
}

fn main() {
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=CXX");
    println!("cargo:rerun-if-env-changed=AR");
    println!("cargo:rerun-if-env-changed=ASTRAL_VERSION");
    println!("cargo:rerun-if-env-changed=ASTRAL_COMMIT");
    let output = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let compiler = tool("CC", "cc");
    let archiver = tool("AR", "ar");
    let cxx = env::var("CXX").unwrap_or_else(|_| {
        env::var("CC").map_or_else(|_| "c++".to_owned(), |compiler| format!("{compiler}++"))
    });
    let objects = compile_pluto(&cxx, &output);
    let archive = output.join("libastral_vendor.a");
    let _ = std::fs::remove_file(&archive);
    let status = Command::new(&archiver)
        .arg("rcs")
        .arg(&archive)
        .args(&objects)
        .status()
        .unwrap_or_else(|error| panic!("{archiver}: {error}"));
    assert!(status.success(), "could not archive Pluto");
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-lib=static=astral_vendor");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        let builtins = Command::new(&compiler)
            .arg("--print-libgcc-file-name")
            .output()
            .expect("locate compiler runtime");
        assert!(
            builtins.status.success(),
            "could not locate compiler runtime"
        );
        let builtins = String::from_utf8(builtins.stdout).expect("compiler runtime path");
        println!("cargo:rustc-link-arg={}", builtins.trim());
        println!("cargo:rustc-link-lib=log");
        println!("cargo:rustc-link-lib=static=c++_static");
        println!("cargo:rustc-link-lib=static=c++abi");
        println!("cargo:rustc-link-arg=-Wl,-z,max-page-size=16384");
    }
    println!(
        "cargo:rustc-env=ASTRAL_VERSION={}",
        tool("ASTRAL_VERSION", env!("CARGO_PKG_VERSION"))
    );
    println!(
        "cargo:rustc-env=ASTRAL_COMMIT={}",
        tool("ASTRAL_COMMIT", "unknown")
    );
}
