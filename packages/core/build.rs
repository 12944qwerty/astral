use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn properties(header: &str) -> Vec<(String, u16)> {
    header
        .lines()
        .filter_map(|line| {
            let entry = line.trim().strip_prefix("X(")?;
            let (name, rest) = entry.split_once(',')?;
            let fallback = rest.trim().split(')').next()?.trim().parse().ok()?;
            Some((name.trim().to_string(), fallback))
        })
        .collect()
}

const KEYWORDS: [&str; 4] = ["loop", "type", "move", "match"];

fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for character in name.chars() {
        if character.is_ascii_uppercase() {
            out.push('_');
            out.push(character.to_ascii_lowercase());
        } else {
            out.push(character);
        }
    }
    if KEYWORDS.contains(&out.as_str()) {
        out.insert_str(0, "r#");
    }
    out
}

fn generated(properties: &[(String, u16)]) -> String {
    let fields: String = properties
        .iter()
        .map(|(name, _)| format!("    pub {}: u16,\n", snake_case(name)))
        .collect();
    let fallbacks: String = properties
        .iter()
        .map(|(name, fallback)| format!("    {}: {fallback},\n", snake_case(name)))
        .collect();
    let names: String = properties.iter().map(|(name, _)| format!("    \"{name}\",\n")).collect();
    let setters: String = properties
        .iter()
        .enumerate()
        .map(|(index, (name, _))| format!("        {index} => self.{} = value,\n", snake_case(name)))
        .collect();
    let getters: String = properties
        .iter()
        .enumerate()
        .map(|(index, (name, _))| format!("        {index} => Some(self.{}),\n", snake_case(name)))
        .collect();
    format!(
        "#[repr(C)]\n#[derive(Clone, Copy)]\npub struct AstralWireProperties {{\n{fields}}}\n\n\
         pub const FALLBACK: AstralWireProperties = AstralWireProperties {{\n{fallbacks}}};\n\n\
         pub const NAMES: [&str; {count}] = [\n{names}];\n\n\
         impl AstralWireProperties {{\n    pub fn set(&mut self, index: usize, value: u16) {{\n        match index {{\n{setters}        _ => {{}}\n        }}\n    }}\n\n    pub fn get(&self, index: usize) -> Option<u16> {{\n        match index {{\n{getters}        _ => None,\n        }}\n    }}\n}}\n",
        count = properties.len()
    )
}

fn main() {
    let header = PathBuf::from("wire/PhoenixProperties.h");
    println!("cargo:rerun-if-changed={}", header.display());
    let text = fs::read_to_string(&header).expect("PhoenixProperties.h");
    let properties = properties(&text);
    assert!(!properties.is_empty(), "no ViewWire properties in PhoenixProperties.h");
    let output = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("properties.rs");
    fs::write(output, generated(&properties)).expect("write properties.rs");
    link_lua_for_host();
}

const PLUTO_FLAGS: [&str; 6] = ["-std=c++17", "-O1", "-w", "-DLUA_USE_POSIX", "-DLUA_USE_LONGJMP", "-fPIC"];

fn pluto_sources(root: &Path) -> Vec<PathBuf> {
    let list = root.join("packages/core/lua/pluto/sources.txt");
    println!("cargo:rerun-if-changed={}", list.display());
    fs::read_to_string(&list)
        .expect("pluto sources.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| root.join(line))
        .collect()
}

fn start_pluto(source: &Path, object: &Path, include: &Path) -> std::process::Child {
    println!("cargo:rerun-if-changed={}", source.display());
    Command::new("c++")
        .args(PLUTO_FLAGS)
        .arg("-I")
        .arg(include)
        .arg("-c")
        .arg(source)
        .arg("-o")
        .arg(object)
        .spawn()
        .expect("c++ for Pluto")
}

fn link_lua_for_host() {
    if env::var("TARGET").ok() != env::var("HOST").ok() {
        return;
    }
    let root = PathBuf::from("../..");
    let include = root.join("vendor/pluto/src");
    let directory = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let sources = pluto_sources(&root);
    let objects: Vec<PathBuf> = sources
        .iter()
        .enumerate()
        .map(|(index, _)| directory.join(format!("pluto-{index}.o")))
        .collect();
    let compiles: Vec<_> = sources
        .iter()
        .zip(&objects)
        .map(|(source, object)| (source, start_pluto(source, object, &include)))
        .collect();
    for (source, mut compile) in compiles {
        let status = compile.wait().expect("c++ for Pluto");
        assert!(status.success(), "could not compile {}", source.display());
    }
    let archive = directory.join("liblua_host.a");
    let _ = fs::remove_file(&archive);
    let status = Command::new("ar")
        .arg("rcs")
        .arg(&archive)
        .args(&objects)
        .status()
        .expect("ar for liblua_host.a");
    assert!(status.success(), "could not archive Pluto");
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static=lua_host");
    let runtime = if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        "c++"
    } else {
        "stdc++"
    };
    println!("cargo:rustc-link-lib={runtime}");
}
