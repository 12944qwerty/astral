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
const JAVA_RELEASE: &str = "11";
const STUB_DEX: [&str; 4] = ["packages", "android", "module", "classes.dex"];
const STUB_DIGEST: [&str; 4] = ["packages", "android", "module", "classes.dex.sha256"];
const NATIVE_LIBRARY: &str = "libastral.so";
const ARSC_ALIGNMENT: u16 = 4;

struct Download {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
}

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

struct Toolchain {
    java_home: PathBuf,
    r8: PathBuf,
    xposed_api: PathBuf,
    android_jar: PathBuf,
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
    fetched(&R8, tools)?;
    xposed_classes(tools)?;
    Ok(())
}

fn toolchain(java_home: &Path) -> Result<Toolchain, String> {
    let tools = tools_cache();
    Ok(Toolchain {
        java_home: java_home.to_path_buf(),
        r8: fetched(&R8, &tools)?,
        xposed_api: xposed_classes(&tools)?,
        android_jar: android_jar()?,
    })
}

impl Toolchain {
    fn tool(&self, name: &str) -> String {
        repo::text(&self.java_home.join("bin").join(name))
    }
}

fn java_sources(module: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    files::walk(&module.join("src/main/java"), &|_| false, &mut |path| {
        if path
            .extension()
            .is_some_and(|extension| extension == "java")
        {
            sources.push(path.to_path_buf());
        }
    });
    sources.sort();
    sources
}

fn sources_digest(module: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(R8.sha256);
    hasher.update(XPOSED_API.sha256);
    hasher.update(JAVA_RELEASE);
    for source in java_sources(module) {
        let relative = source.strip_prefix(module).unwrap_or(&source);
        hasher.update(relative.to_string_lossy().replace('\\', "/").as_bytes());
        hasher.update(std::fs::read(&source).map_err(|error| error.to_string())?);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn module_directory() -> PathBuf {
    repo::path(&["packages", "android", "module"])
}

pub fn check_stub() -> Result<(), String> {
    let saved = std::fs::read_to_string(repo::path(&STUB_DIGEST)).unwrap_or_default();
    if repo::path(&STUB_DEX).is_file() && saved.trim() == sources_digest(&module_directory())? {
        return Ok(());
    }
    Err(
        "packages/android/module/classes.dex is stale: run cargo astral android stub (needs a JDK)"
            .into(),
    )
}

fn compile_java(
    toolchain: &Toolchain,
    sources: &[PathBuf],
    work: &Path,
) -> Result<PathBuf, String> {
    let classes = work.join("classes");
    if classes.exists() {
        std::fs::remove_dir_all(&classes).map_err(|error| error.to_string())?;
    }
    let classpath = [
        repo::text(&toolchain.android_jar),
        repo::text(&toolchain.xposed_api),
    ]
    .join(":");
    let mut arguments = strings(&[
        "--release",
        JAVA_RELEASE,
        "-nowarn",
        "-encoding",
        "UTF-8",
        "-cp",
        &classpath,
        "-d",
        &repo::text(&classes),
    ]);
    arguments.extend(sources.iter().map(|source| repo::text(source)));
    repo::run(work, &toolchain.tool("javac"), &arguments)?;
    let mut compiled = Vec::new();
    files::walk(&classes, &|_| false, &mut |path| {
        if path
            .extension()
            .is_some_and(|extension| extension == "class")
        {
            compiled.push(path.to_path_buf());
        }
    });
    compiled.sort();
    let list = work.join("classes.list");
    let lines: Vec<String> = compiled.iter().map(|path| repo::text(path)).collect();
    std::fs::write(&list, lines.join("\n")).map_err(|error| error.to_string())?;
    Ok(list)
}

fn dex(toolchain: &Toolchain, list: &Path, output: &Path) -> Result<PathBuf, String> {
    if output.exists() {
        std::fs::remove_dir_all(output).map_err(|error| error.to_string())?;
    }
    std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
    let arguments = strings(&[
        "-cp",
        &repo::text(&toolchain.r8),
        "com.android.tools.r8.D8",
        "--release",
        "--min-api",
        MIN_SDK,
        "--lib",
        &repo::text(&toolchain.android_jar),
        "--classpath",
        &repo::text(&toolchain.xposed_api),
        "--output",
        &repo::text(output),
        &format!("@{}", repo::text(list)),
    ]);
    repo::run(output, &toolchain.tool("java"), &arguments)?;
    Ok(output.join("classes.dex"))
}

pub fn build_stub(java_home: &Path) -> Result<PathBuf, String> {
    let toolchain = toolchain(java_home)?;
    let module = module_directory();
    let work = repo::path(&["packages", "android", "build", "stub"]);
    std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    let list = compile_java(&toolchain, &java_sources(&module), &work)?;
    let dexed = dex(&toolchain, &list, &work.join("dex"))?;
    let target = repo::path(&STUB_DEX);
    std::fs::copy(&dexed, &target).map_err(|error| format!("{}: {error}", target.display()))?;
    std::fs::write(
        repo::path(&STUB_DIGEST),
        format!("{}\n", sources_digest(&module)?),
    )
    .map_err(|error| error.to_string())?;
    Ok(target)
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

fn sign(unsigned: &Path, signed: &Path, work: &Path) -> Result<(), String> {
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
    let bytes =
        std::fs::read(&aligned).map_err(|error| format!("{}: {error}", aligned.display()))?;
    let key = crate::apk_signing::debug_key()?;
    std::fs::write(signed, crate::apk_signing::sign_v2(&bytes, &key)?)
        .map_err(|error| format!("{}: {error}", signed.display()))
}

fn linked_entry(name: &str) -> Option<Option<u16>> {
    match name {
        "AndroidManifest.xml" => Some(None),
        "resources.arsc" => Some(Some(ARSC_ALIGNMENT)),
        _ => None,
    }
}

pub fn build(natives: &[(String, PathBuf)], output: &Path) -> Result<PathBuf, String> {
    check_stub()?;
    let module = module_directory();
    let work = repo::path(&["packages", "android", "build", "module"]);
    std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    let linked = link_manifest(&module, &work, &android_jar()?)?;
    let assets = work.join("assets/astral");
    crate::stage::stage_resources(&assets)?;
    let unsigned = work.join("unsigned.apk");
    let mut package = Package::create(&unsigned)?;
    package.add_archive_entries(&linked, &linked_entry)?;
    package.add_file("classes.dex", &repo::path(&STUB_DEX), None)?;
    package.add_tree("", &module.join("src/main/resources"))?;
    for (abi, library) in natives {
        package.add_file(&format!("lib/{abi}/{NATIVE_LIBRARY}"), library, None)?;
    }
    package.add_tree("assets/astral/", &assets)?;
    package.finish()?;
    std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
    let signed = output.join("astral-module.apk");
    sign(&unsigned, &signed, &work)?;
    Ok(signed)
}
