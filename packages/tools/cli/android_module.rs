use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use crate::files;
use crate::flags::environment;
use crate::repo::{self, strings};

const PACKAGE: &str = "app.astral.android";
const MIN_SDK: &str = "28";
const TARGET_SDK: &str = "36";
const PLATFORM: &str = "android-37";
const JVM_TARGET: &str = "17";
const KOTLIN_VERSION: &str = "2.4.21";
const NATIVE_LIBRARY: &str = "libastral.so";
const DEBUG_KEY_ALIAS: &str = "androiddebugkey";
const DEBUG_KEY_PASSWORD: &str = "android";
const ARSC_ALIGNMENT: u16 = 4;

struct Download {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
}

const KOTLIN: Download = Download {
    file: "kotlin-compiler-2.4.21.zip",
    url: "https://github.com/JetBrains/kotlin/releases/download/v2.4.21/kotlin-compiler-2.4.21.zip",
    sha256: "7cc140e76daf416a0424a5557f99afd7ca89ebd463ea1101261e3e01c33e75cd",
};

const R8: Download = Download {
    file: "r8-9.5.34.jar",
    url: "https://dl.google.com/android/maven2/com/android/tools/r8/9.5.34/r8-9.5.34.jar",
    sha256: "4707833a0187bc2715a0f7da0193954a27e411bfdf2f4ebdd320d35fdb630a35",
};

const XPOSED_API: Download = Download {
    file: "libxposed-api-102.0.0.aar",
    url: "https://repo1.maven.org/maven2/io/github/libxposed/api/102.0.0/api-102.0.0.aar",
    sha256: "423484a6e1807e7a423c4b88fcd8176d104318259d91791877fed88fe91479d0",
};

pub struct Toolchain {
    java: PathBuf,
    kotlin_home: PathBuf,
    r8: PathBuf,
    xposed_api: PathBuf,
    android_jar: PathBuf,
    tools: PathBuf,
}

pub fn tools_cache() -> PathBuf {
    let explicit = environment("ASTRAL_TOOLS_CACHE");
    if !explicit.is_empty() {
        return PathBuf::from(explicit);
    }
    let xdg = environment("XDG_CACHE_HOME");
    let base = if xdg.is_empty() {
        PathBuf::from(environment("HOME")).join(".cache")
    } else {
        PathBuf::from(xdg)
    };
    base.join("astral").join("tools")
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn fetched(download: &Download, tools: &Path) -> Result<PathBuf, String> {
    let target = tools.join(download.file);
    if target.is_file() && sha256_file(&target)? == download.sha256 {
        return Ok(target);
    }
    std::fs::create_dir_all(tools).map_err(|error| error.to_string())?;
    eprintln!("downloading {}", download.url);
    let response = ureq::get(download.url)
        .call()
        .map_err(|error| format!("{}: {error}", download.url))?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", download.url))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    if digest != download.sha256 {
        return Err(format!(
            "{} has SHA-256 {digest}, expected {}",
            download.file, download.sha256
        ));
    }
    let partial = tools.join(format!("{}.partial", download.file));
    std::fs::write(&partial, &bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&partial, &target).map_err(|error| error.to_string())?;
    Ok(target)
}

fn kotlin_home(tools: &Path) -> Result<PathBuf, String> {
    let home = tools
        .join(format!("kotlinc-{KOTLIN_VERSION}"))
        .join("kotlinc");
    if home.join("lib/kotlin-compiler.jar").is_file() {
        return Ok(home);
    }
    let archive = fetched(&KOTLIN, tools)?;
    let extracted = tools.join(format!("kotlinc-{KOTLIN_VERSION}"));
    if extracted.exists() {
        std::fs::remove_dir_all(&extracted).map_err(|error| error.to_string())?;
    }
    files::unzip(&archive, &extracted)?;
    Ok(home)
}

fn xposed_classes(tools: &Path) -> Result<PathBuf, String> {
    let target = tools.join("libxposed-api-102.0.0.jar");
    if target.is_file() {
        return Ok(target);
    }
    let archive = fetched(&XPOSED_API, tools)?;
    let file = std::fs::File::open(&archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut entry = zip
        .by_name("classes.jar")
        .map_err(|error| format!("{}: {error}", archive.display()))?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
    Ok(target)
}

pub fn sdk_root() -> Result<PathBuf, String> {
    [
        environment("ANDROID_HOME"),
        environment("ANDROID_SDK_ROOT"),
        format!("{}/Library/Android/sdk", environment("HOME")),
    ]
    .into_iter()
    .filter(|root| !root.is_empty())
    .map(PathBuf::from)
    .find(|root| root.join("platforms").is_dir())
    .ok_or_else(|| "no Android SDK; set ANDROID_HOME".to_owned())
}

fn android_jar() -> Result<PathBuf, String> {
    let platforms = sdk_root()?.join("platforms");
    let mut candidates = files::glob(&platforms.join(format!("{PLATFORM}*/android.jar")));
    candidates.sort();
    candidates
        .pop()
        .ok_or_else(|| format!("{PLATFORM} is not installed in {}", platforms.display()))
}

pub fn prefetch(tools: &Path) -> Result<(), String> {
    kotlin_home(tools)?;
    fetched(&R8, tools)?;
    xposed_classes(tools)?;
    Ok(())
}

pub fn toolchain(java: &Path) -> Result<Toolchain, String> {
    let tools = tools_cache();
    Ok(Toolchain {
        java: java.join("bin/java"),
        kotlin_home: kotlin_home(&tools)?,
        r8: fetched(&R8, &tools)?,
        xposed_api: xposed_classes(&tools)?,
        android_jar: android_jar()?,
        tools,
    })
}

fn stdlib(toolchain: &Toolchain) -> PathBuf {
    toolchain.kotlin_home.join("lib/kotlin-stdlib.jar")
}

fn kotlin_sources(module: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    files::walk(&module.join("src/main/kotlin"), &|_| false, &mut |path| {
        if path.extension().is_some_and(|extension| extension == "kt") {
            sources.push(path.to_path_buf());
        }
    });
    sources.sort();
    sources
}

fn sources_digest(sources: &[PathBuf]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(KOTLIN_VERSION);
    hasher.update(XPOSED_API.sha256);
    for source in sources {
        hasher.update(source.to_string_lossy().as_bytes());
        hasher.update(std::fs::read(source).map_err(|error| error.to_string())?);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn compile_kotlin(toolchain: &Toolchain, module: &Path, work: &Path) -> Result<PathBuf, String> {
    let sources = kotlin_sources(module);
    let classes = work.join("classes.jar");
    let stamp = work.join("classes.sha256");
    let digest = sources_digest(&sources)?;
    if classes.is_file() && std::fs::read_to_string(&stamp).is_ok_and(|saved| saved == digest) {
        return Ok(classes);
    }
    let home = repo::text(&toolchain.kotlin_home);
    let classpath = [
        repo::text(&toolchain.android_jar),
        repo::text(&toolchain.xposed_api),
        repo::text(&stdlib(toolchain)),
    ]
    .join(":");
    let mut arguments = strings(&[
        "-Xmx2g",
        &format!("-Dkotlin.home={home}"),
        "-cp",
        &format!("{home}/lib/kotlin-preloader.jar"),
        "org.jetbrains.kotlin.preloading.Preloader",
        "-cp",
        &format!("{home}/lib/kotlin-compiler.jar"),
        "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
        "-jvm-target",
        JVM_TARGET,
        "-no-stdlib",
        "-no-reflect",
        "-nowarn",
        "-cp",
        &classpath,
        "-d",
        &repo::text(&classes),
    ]);
    arguments.extend(sources.iter().map(|source| repo::text(source)));
    repo::run(work, &repo::text(&toolchain.java), &arguments)?;
    std::fs::write(&stamp, digest).map_err(|error| error.to_string())?;
    Ok(classes)
}

fn dex(
    toolchain: &Toolchain,
    inputs: &[PathBuf],
    classpath: &[PathBuf],
    output: &Path,
    release: bool,
) -> Result<PathBuf, String> {
    if output.exists() {
        std::fs::remove_dir_all(output).map_err(|error| error.to_string())?;
    }
    std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
    let mut arguments = strings(&[
        "-cp",
        &repo::text(&toolchain.r8),
        "com.android.tools.r8.D8",
        if release { "--release" } else { "--debug" },
        "--min-api",
        MIN_SDK,
        "--lib",
        &repo::text(&toolchain.android_jar),
        "--output",
        &repo::text(output),
    ]);
    for path in classpath {
        arguments.push("--classpath".into());
        arguments.push(repo::text(path));
    }
    arguments.extend(inputs.iter().map(|input| repo::text(input)));
    repo::run(output, &repo::text(&toolchain.java), &arguments)?;
    Ok(output.join("classes.dex"))
}

fn stdlib_dex(toolchain: &Toolchain) -> Result<PathBuf, String> {
    let directory = toolchain
        .tools
        .join(format!("kotlin-stdlib-{KOTLIN_VERSION}-dex"));
    let dexed = directory.join("classes.dex");
    if dexed.is_file() {
        return Ok(dexed);
    }
    dex(toolchain, &[stdlib(toolchain)], &[], &directory, true)
}

fn link_manifest(module: &Path, work: &Path, android_jar: &Path) -> Result<PathBuf, String> {
    let version = repo::read(&repo::path(&["version.txt"]))?.trim().to_owned();
    let linked = work.join("linked.apk");
    repo::run(
        work,
        &crate::android::build_tool("aapt2")?,
        &strings(&[
            "link",
            "-o",
            &repo::text(&linked),
            "--manifest",
            &repo::text(&module.join("src/main/AndroidManifest.xml")),
            "-I",
            &repo::text(android_jar),
            "--rename-manifest-package",
            PACKAGE,
            "--min-sdk-version",
            MIN_SDK,
            "--target-sdk-version",
            TARGET_SDK,
            "--version-code",
            "1",
            "--version-name",
            &version,
            "--debug-mode",
        ]),
    )?;
    Ok(linked)
}

struct Package {
    writer: zip::ZipWriter<std::fs::File>,
}

impl Package {
    fn create(path: &Path) -> Result<Self, String> {
        let file =
            std::fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self {
            writer: zip::ZipWriter::new(file),
        })
    }

    fn add(&mut self, name: &str, bytes: &[u8], stored: Option<u16>) -> Result<(), String> {
        let options = match stored {
            Some(alignment) => SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .with_alignment(alignment),
            None => SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        };
        self.writer
            .start_file(name, options)
            .map_err(|error| format!("{name}: {error}"))?;
        self.writer
            .write_all(bytes)
            .map_err(|error| format!("{name}: {error}"))
    }

    fn add_file(&mut self, name: &str, path: &Path, stored: Option<u16>) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        self.add(name, &bytes, stored)
    }

    fn add_tree(&mut self, prefix: &str, root: &Path) -> Result<(), String> {
        let mut entries = Vec::new();
        files::walk(root, &|_| false, &mut |path| {
            if path.is_file() {
                entries.push(path.to_path_buf());
            }
        });
        entries.sort();
        for path in entries {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            self.add_file(&format!("{prefix}{relative}"), &path, None)?;
        }
        Ok(())
    }

    fn add_archive_entries(
        &mut self,
        archive: &Path,
        keep: &dyn Fn(&str) -> Option<Option<u16>>,
    ) -> Result<(), String> {
        let file = std::fs::File::open(archive).map_err(|error| error.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
            let name = entry
                .name()
                .map(|name| name.to_string())
                .unwrap_or_default();
            if entry.is_dir() {
                continue;
            }
            let Some(stored) = keep(&name) else { continue };
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            self.add(&name, &bytes, stored)?;
        }
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        self.writer
            .finish()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn debug_keystore(java: &Path) -> Result<PathBuf, String> {
    let directory = PathBuf::from(environment("HOME")).join(".android");
    let keystore = directory.join("debug.keystore");
    if keystore.is_file() {
        return Ok(keystore);
    }
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    repo::run(
        &directory,
        &repo::text(&java.join("bin/keytool")),
        &strings(&[
            "-genkeypair",
            "-keystore",
            &repo::text(&keystore),
            "-storepass",
            DEBUG_KEY_PASSWORD,
            "-alias",
            DEBUG_KEY_ALIAS,
            "-keypass",
            DEBUG_KEY_PASSWORD,
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            "-dname",
            "CN=Android Debug,O=Android,C=US",
        ]),
    )?;
    Ok(keystore)
}

fn sign(java: &Path, unsigned: &Path, signed: &Path, work: &Path) -> Result<(), String> {
    let aligned = work.join("aligned.apk");
    repo::run(
        work,
        &crate::android::build_tool("zipalign")?,
        &strings(&[
            "-f",
            "-P",
            "16",
            "4",
            &repo::text(unsigned),
            &repo::text(&aligned),
        ]),
    )?;
    let password = format!("pass:{DEBUG_KEY_PASSWORD}");
    let java_home = repo::text(java);
    repo::run_with_env(
        work,
        &[("JAVA_HOME", java_home.as_str())],
        &crate::android::build_tool("apksigner")?,
        &strings(&[
            "sign",
            "--ks",
            &repo::text(&debug_keystore(java)?),
            "--ks-pass",
            &password,
            "--ks-key-alias",
            DEBUG_KEY_ALIAS,
            "--key-pass",
            &password,
            "--out",
            &repo::text(signed),
            &repo::text(&aligned),
        ]),
    )
}

fn stdlib_resource(name: &str) -> Option<Option<u16>> {
    (name.starts_with("kotlin/") && name.ends_with(".kotlin_builtins")).then_some(None)
}

fn linked_entry(name: &str) -> Option<Option<u16>> {
    match name {
        "AndroidManifest.xml" => Some(None),
        "resources.arsc" => Some(Some(ARSC_ALIGNMENT)),
        _ => None,
    }
}

pub fn build(java: &Path, natives: &[(String, PathBuf)], output: &Path) -> Result<PathBuf, String> {
    let toolchain = toolchain(java)?;
    let module = repo::path(&["packages", "android", "module"]);
    let work = repo::path(&["packages", "android", "build", "module"]);
    std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    let classes = compile_kotlin(&toolchain, &module, &work)?;
    let app_dex = dex(
        &toolchain,
        &[classes],
        &[stdlib(&toolchain), toolchain.xposed_api.clone()],
        &work.join("dex"),
        false,
    )?;
    let library_dex = stdlib_dex(&toolchain)?;
    let linked = link_manifest(&module, &work, &toolchain.android_jar)?;
    let assets = work.join("assets/astral");
    crate::stage::stage_resources(&assets)?;
    let unsigned = work.join("unsigned.apk");
    let mut package = Package::create(&unsigned)?;
    package.add_archive_entries(&linked, &linked_entry)?;
    package.add_file("classes.dex", &app_dex, None)?;
    package.add_file("classes2.dex", &library_dex, None)?;
    package.add_tree("", &module.join("src/main/resources"))?;
    package.add_archive_entries(&stdlib(&toolchain), &stdlib_resource)?;
    for (abi, library) in natives {
        package.add_file(&format!("lib/{abi}/{NATIVE_LIBRARY}"), library, None)?;
    }
    package.add_tree("assets/astral/", &assets)?;
    package.finish()?;
    std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
    let signed = output.join("astral-module.apk");
    sign(java, &unsigned, &signed, &work)?;
    Ok(signed)
}
