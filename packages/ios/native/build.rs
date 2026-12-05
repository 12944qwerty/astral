use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

const MINIMUM_IOS: &str = "18.0";
const KINDS_ENUM: &str = "pub enum AstralRequestKind {";
const OBJC_MODULE: &str = "objc";
const SOURCE_EXTENSIONS: [&str; 5] = ["m", "mm", "c", "cpp", "S"];
const CXX_EXTENSIONS: [&str; 2] = ["mm", "cpp"];
const OBJC_EXTENSIONS: [&str; 2] = ["m", "mm"];
const FRAMEWORKS: [&str; 20] = [
    "Foundation",
    "UIKit",
    "CoreGraphics",
    "CoreText",
    "CoreMedia",
    "PhotosUI",
    "Photos",
    "UserNotifications",
    "AVFoundation",
    "AVKit",
    "Security",
    "MetricKit",
    "UniformTypeIdentifiers",
    "ImageIO",
    "AuthenticationServices",
    "WebKit",
    "Network",
    "QuartzCore",
    "QuickLook",
    "AVFAudio",
];
const WEAK_FRAMEWORKS: [&str; 1] = ["SafariServices"];

struct Clang {
    program: String,
    arguments: Vec<String>,
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn root() -> PathBuf {
    PathBuf::from("../../..")
}

fn clang() -> Clang {
    println!("cargo:rerun-if-env-changed=IOS_CLANG");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    match env::var("IOS_CLANG") {
        Ok(program) if !program.is_empty() => {
            let sdk = PathBuf::from(
                env::var("SDKROOT").expect("SDKROOT names the iPhoneOS SDK when IOS_CLANG is set"),
            );
            Clang {
                program,
                arguments: vec![
                    "-target".into(),
                    format!("arm64-apple-ios{MINIMUM_IOS}"),
                    "-isysroot".into(),
                    text(&sdk),
                    "-iframework".into(),
                    text(&sdk.join("System/Library/SubFrameworks")),
                ],
            }
        }
        _ => Clang {
            program: "xcrun".into(),
            arguments: vec![
                "-sdk".into(),
                "iphoneos".into(),
                "clang".into(),
                "-arch".into(),
                "arm64".into(),
                format!("-miphoneos-version-min={MINIMUM_IOS}"),
            ],
        },
    }
}

fn archiver() -> String {
    println!("cargo:rerun-if-env-changed=IOS_AR");
    env::var("IOS_AR")
        .ok()
        .filter(|archiver| !archiver.is_empty())
        .unwrap_or_else(|| "ar".into())
}

fn request_kinds_header(bridge: &str) -> String {
    let start = bridge
        .find(KINDS_ENUM)
        .expect("bridge.rs has no AstralRequestKind enum")
        + KINDS_ENUM.len();
    let end = start
        + bridge[start..]
            .find('}')
            .expect("AstralRequestKind has no end");
    let entries: Vec<String> = bridge[start..end]
        .lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|name| !name.is_empty())
        .map(|kind| format!("    X({kind})"))
        .collect();
    format!(
        "#ifndef ASTRAL_REQUEST_KINDS_H\n#define ASTRAL_REQUEST_KINDS_H\n\n#define ASTRAL_REQUEST_KINDS(X) \\\n{}\n\n#endif\n",
        entries.join(" \\\n")
    )
}

fn rust_sources() -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = fs::read_dir(".")
        .expect("packages/ios/native")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter(|path| path.file_name().is_some_and(|name| name != "build.rs"))
        .collect();
    sources.sort();
    sources
}

fn objective_exports() -> Vec<String> {
    println!("cargo:rerun-if-changed={OBJC_MODULE}");
    let Ok(entries) = fs::read_dir(OBJC_MODULE) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .flat_map(|source| {
            source
                .split("fn ")
                .skip(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|character| character.is_alphanumeric() || *character == '_')
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

fn write_headers(generated: &Path) {
    println!("cargo:rerun-if-changed=cbindgen.toml");
    let bridge = fs::read_to_string("bridge.rs").expect("bridge.rs");
    fs::write(
        generated.join("AstralRequestKinds.h"),
        request_kinds_header(&bridge),
    )
    .expect("AstralRequestKinds.h");
    let mut config = cbindgen::Config::from_file("cbindgen.toml").expect("cbindgen.toml");
    config.export.exclude.extend(objective_exports());
    let mut builder = cbindgen::Builder::new().with_config(config);
    for source in rust_sources() {
        builder = builder.with_src(source);
    }
    builder
        .generate()
        .expect("Astral.h bindings")
        .write_to_file(generated.join("Astral.h"));
}

fn objective_sources() -> Vec<PathBuf> {
    let directory = Path::new("../sources");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut sources: Vec<PathBuf> = fs::read_dir(directory)
        .expect("packages/ios/sources")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| SOURCE_EXTENSIONS.contains(&extension))
        })
        .collect();
    sources.sort();
    if env::var("HOST").is_ok_and(|host| host.contains("linux")) {
        sources.push(PathBuf::from("../linux/availability.c"));
    }
    sources
}

fn pluto_sources() -> Vec<PathBuf> {
    let list = root().join("packages/core/lua/pluto/sources.txt");
    println!("cargo:rerun-if-changed={}", list.display());
    fs::read_to_string(&list)
        .expect("pluto sources.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| root().join(line))
        .collect()
}

fn defines() -> Vec<String> {
    let version = fs::read_to_string(root().join("version.txt"))
        .expect("version.txt")
        .trim()
        .to_owned();
    let key = fs::read_to_string(root().join("keys/plugin-signing.pub"))
        .expect("plugin-signing.pub")
        .trim()
        .to_owned();
    println!("cargo:rerun-if-env-changed=ASTRAL_COMMIT");
    println!("cargo:rerun-if-env-changed=ASTRAL_PACKAGE_VERSION");
    let commit = env::var("ASTRAL_COMMIT").unwrap_or_else(|_| "unknown".into());
    let package = env::var("ASTRAL_PACKAGE_VERSION").unwrap_or_else(|_| version.clone());
    println!("cargo:rustc-env=ASTRAL_VERSION={version}");
    println!("cargo:rustc-env=ASTRAL_COMMIT={commit}");
    println!("cargo:rustc-env=ASTRAL_PACKAGE_VERSION={package}");
    vec![
        format!("-DASTRAL_VERSION=\"{version}\""),
        format!("-DASTRAL_COMMIT=\"{commit}\""),
        format!("-DASTRAL_SIGNING_KEY=\"{key}\""),
        format!("-DASTRAL_PACKAGE_VERSION=\"{package}\""),
        "-DLUA_USE_LONGJMP".into(),
    ]
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
}

fn start_compile(
    clang: &Clang,
    source: &Path,
    object: &Path,
    shared: &[String],
    pluto: bool,
) -> Child {
    println!("cargo:rerun-if-changed={}", source.display());
    let kind = extension(source);
    let mut command = Command::new(&clang.program);
    command
        .args(&clang.arguments)
        .args(["-c", "-Os", "-g", "-fPIC"])
        .args(shared);
    if OBJC_EXTENSIONS.contains(&kind) {
        command.arg("-fobjc-arc");
    }
    if CXX_EXTENSIONS.contains(&kind) || pluto {
        command.args(["-std=c++20", "-fno-cxx-modules"]);
    }
    if pluto {
        command.arg("-w");
    }
    command
        .arg(source)
        .arg("-o")
        .arg(object)
        .spawn()
        .unwrap_or_else(|error| panic!("{} for {}: {error}", clang.program, source.display()))
}

fn compile_native(generated: &Path, output: &Path) -> PathBuf {
    let clang = clang();
    let mut shared = vec![
        "-I../sources".to_owned(),
        format!("-I{}", text(&root().join("packages/core/wire"))),
        format!("-I{}", text(generated)),
        format!("-I{}", text(&root().join("vendor/pluto/src"))),
    ];
    shared.extend(defines());
    let sources: Vec<(PathBuf, bool)> = objective_sources()
        .into_iter()
        .map(|source| (source, false))
        .chain(pluto_sources().into_iter().map(|source| (source, true)))
        .collect();
    let objects: Vec<PathBuf> = (0..sources.len())
        .map(|index| output.join(format!("native-{index}.o")))
        .collect();
    let compiles: Vec<(&PathBuf, Child)> = sources
        .iter()
        .zip(&objects)
        .map(|((source, pluto), object)| {
            (
                source,
                start_compile(&clang, source, object, &shared, *pluto),
            )
        })
        .collect();
    for (source, mut compile) in compiles {
        let status = compile
            .wait()
            .unwrap_or_else(|error| panic!("compiling {}: {error}", source.display()));
        assert!(status.success(), "could not compile {}", source.display());
    }
    let archive = output.join("libastral_native.a");
    let _ = fs::remove_file(&archive);
    let status = Command::new(archiver())
        .arg("rcs")
        .arg(&archive)
        .args(&objects)
        .status()
        .expect("ar for the native archive");
    assert!(status.success(), "could not archive the native objects");
    archive
}

fn compiler_runtime(clang: &Clang) -> Option<PathBuf> {
    let output = Command::new(&clang.program)
        .args(&clang.arguments)
        .arg("-print-libgcc-file-name")
        .output()
        .ok()?;
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    path.is_file().then_some(path)
}

fn link(archive: &Path, runtime: Option<PathBuf>) {
    println!(
        "cargo:rustc-cdylib-link-arg=-Wl,-force_load,{}",
        text(archive)
    );
    println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/astral.dylib");
    for framework in FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    for framework in WEAK_FRAMEWORKS {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-weak_framework,{framework}");
    }
    println!("cargo:rustc-link-lib=objc");
    println!("cargo:rustc-link-lib=c++");
    if let Some(runtime) = runtime {
        println!("cargo:rustc-cdylib-link-arg={}", text(&runtime));
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return;
    }
    let output = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let generated = output.join("generated");
    fs::create_dir_all(&generated).expect("generated header directory");
    write_headers(&generated);
    let archive = compile_native(&generated, &output);
    link(&archive, compiler_runtime(&clang()));
}
