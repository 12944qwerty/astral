use std::path::Path;

use crate::files;
use crate::flags::{Flags, environment};
use crate::headers::CBINDGEN_VERSION;
use crate::repo::{self, strings};

fn remote_head(repository: &str) -> Result<String, String> {
    repo::output(
        &repo::path(&[]),
        "git",
        &strings(&["ls-remote", repository, "HEAD"]),
    )?
    .split_whitespace()
    .next()
    .map(str::to_owned)
    .ok_or_else(|| format!("no HEAD for {repository}"))
}

const TOOLCHAIN_RELEASE: &str = "main-update_3-eabca92";
const TOOLCHAIN_DIGESTS: [(&str, &str); 2] = [
    (
        "x86_64",
        "cc9fbc7f8a3f9336f926cd4fb7cc2233a17b2ba40504cc8c0ff3211bd9df27e3",
    ),
    (
        "aarch64",
        "bf81b94ba8d1f37673ad0a8630fbbd6be3816ef5fbd52cf33360995855aef063",
    ),
];
const LDID_RELEASE: &str = "v2.1.5-procursus8";
const LDID_DIGESTS: [(&str, &str); 2] = [
    (
        "x86_64",
        "d7d8c8b06ec913b2778e3e2e0306b5383e83fafe994a3f8acf25f4a525e2a9e9",
    ),
    (
        "aarch64",
        "8878c8fb918b4047df94e703346913ba92d5901054095e3d5b7dfa192f9a624e",
    ),
];

fn machine() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    }
}

fn digest_for(digests: &[(&str, &'static str)]) -> Result<&'static str, String> {
    digests
        .iter()
        .find(|(arch, _)| *arch == machine())
        .map(|(_, digest)| *digest)
        .ok_or_else(|| format!("no pinned download for {}", machine()))
}

fn download_verified(url: &str, digest: &str, destination: &Path) -> Result<(), String> {
    repo::run(
        &repo::path(&[]),
        "curl",
        &strings(&["-fsSL", "--retry", "3", "-o", &repo::text(destination), url]),
    )?;
    let sum = repo::output(&repo::path(&[]), "sha256sum", &[repo::text(destination)])?;
    if sum.split_whitespace().next() != Some(digest) {
        return Err(format!("{url} does not match its pinned SHA-256"));
    }
    Ok(())
}

fn install_linux_toolchain(theos: &Path) -> Result<(), String> {
    let toolchain = theos.join("toolchain");
    let stamp = toolchain.join(".astral-release");
    let clang = toolchain.join("linux/iphone/bin/clang");
    if clang.exists()
        && std::fs::read_to_string(&stamp).is_ok_and(|text| text.trim() == TOOLCHAIN_RELEASE)
    {
        return Ok(());
    }
    let work = repo::scratch()?;
    let archive = work.0.join("iOSToolchain.tar.xz");
    let url = format!(
        "https://github.com/L1ghtmann/llvm-project/releases/download/{TOOLCHAIN_RELEASE}/iOSToolchain-{}.tar.xz",
        machine()
    );
    download_verified(&url, digest_for(&TOOLCHAIN_DIGESTS)?, &archive)?;
    let _ = std::fs::remove_dir_all(toolchain.join("linux"));
    std::fs::create_dir_all(&toolchain).map_err(|error| error.to_string())?;
    repo::run(
        &toolchain,
        "tar",
        &strings(&["-xJf", &repo::text(&archive), "-C", &repo::text(&toolchain)]),
    )?;
    if !clang.exists() {
        return Err(format!(
            "the iOS toolchain did not unpack to {}",
            clang.display()
        ));
    }
    std::fs::write(stamp, format!("{TOOLCHAIN_RELEASE}\n")).map_err(|error| error.to_string())
}

fn install_linux_ldid(theos: &Path) -> Result<(), String> {
    let root = theos.join("ldid");
    let binary = root.join("bin/ldid");
    let stamp = root.join(".astral-release");
    if !(binary.exists()
        && std::fs::read_to_string(&stamp).is_ok_and(|text| text.trim() == LDID_RELEASE))
    {
        std::fs::create_dir_all(root.join("bin")).map_err(|error| error.to_string())?;
        let url = format!(
            "https://github.com/ProcursusTeam/ldid/releases/download/{LDID_RELEASE}/ldid_linux_{}",
            machine()
        );
        download_verified(&url, digest_for(&LDID_DIGESTS)?, &binary)?;
        repo::run(&root, "chmod", &strings(&["+x", &repo::text(&binary)]))?;
        std::fs::write(stamp, format!("{LDID_RELEASE}\n")).map_err(|error| error.to_string())?;
    }
    add_to_github_path(&root.join("bin"))
}

fn add_to_github_path(directory: &Path) -> Result<(), String> {
    let Ok(github_path) = std::env::var("GITHUB_PATH") else {
        return Ok(());
    };
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&github_path)
        .map_err(|error| format!("Failed to open GITHUB_PATH {github_path}: {error}"))?;
    std::io::Write::write_all(&mut file, format!("{}\n", directory.display()).as_bytes())
        .map_err(|error| error.to_string())
}

fn update_theos(theos: &Path, head: &str) -> Result<(), String> {
    if !theos.exists() {
        return repo::run(
            &repo::path(&[]),
            "git",
            &strings(&[
                "clone",
                "--recursive",
                "https://github.com/theos/theos",
                &repo::text(theos),
            ]),
        );
    }
    if repo::output(theos, "git", &strings(&["rev-parse", "HEAD"]))?.trim() == head {
        return Ok(());
    }
    repo::run(
        theos,
        "git",
        &strings(&["pull", "--ff-only", "--recurse-submodules"]),
    )?;
    repo::run(
        theos,
        "git",
        &strings(&["submodule", "update", "--init", "--recursive"]),
    )
}

const IOS_SDK_REPOSITORY: &str = "https://github.com/xybp888/iOS-SDKs";
const IOS_SDK_COMMIT: &str = "4a48e5409f8ea6ac422c44d91b86fa0f8ae010ff";
const IOS_SDK: &str = "iPhoneOS27.1.sdk";

const STUB_ARCHITECTURE_REVISION: &str = "arm64-stubs";
const UNREADABLE_STUB_ARCHITECTURE: &str = "arm64e.x1-ios";
const LINKED_STUB_ARCHITECTURE: &str = "arm64-ios";

fn declare_arm64_stubs(directory: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            declare_arm64_stubs(&path)?;
            continue;
        }
        if !kind.is_file() || path.extension().is_none_or(|extension| extension != "tbd") {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if text.contains(UNREADABLE_STUB_ARCHITECTURE) {
            std::fs::write(
                &path,
                text.replace(UNREADABLE_STUB_ARCHITECTURE, LINKED_STUB_ARCHITECTURE),
            )
            .map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    Ok(())
}

fn install_ios_sdk(theos: &Path) -> Result<(), String> {
    let sdks = theos.join("sdks");
    let revision = sdks.join(".revision");
    let pinned = format!("{IOS_SDK_COMMIT} {IOS_SDK} {STUB_ARCHITECTURE_REVISION}");
    if std::fs::read_to_string(&revision).is_ok_and(|text| text.trim() == pinned) {
        return Ok(());
    }
    let work = repo::scratch()?;
    let clone = work.0.join("ios-sdks");
    std::fs::create_dir_all(&clone).map_err(|error| error.to_string())?;
    for step in [
        vec!["init", "--quiet"],
        vec!["remote", "add", "origin", IOS_SDK_REPOSITORY],
        vec![
            "sparse-checkout",
            "set",
            "--no-cone",
            &format!("/{IOS_SDK}/"),
        ],
        vec![
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "--filter=blob:none",
            "origin",
            IOS_SDK_COMMIT,
        ],
        vec!["checkout", "--quiet", "FETCH_HEAD"],
    ] {
        repo::run(&clone, "git", &strings(&step))?;
    }
    std::fs::create_dir_all(&sdks).map_err(|error| error.to_string())?;
    for sdk in files::glob(&sdks.join("*.sdk")) {
        std::fs::remove_dir_all(&sdk).map_err(|error| error.to_string())?;
    }
    std::fs::rename(clone.join(IOS_SDK), sdks.join(IOS_SDK)).map_err(|error| error.to_string())?;
    declare_arm64_stubs(&sdks.join(IOS_SDK))?;
    std::fs::write(revision, format!("{pinned}\n")).map_err(|error| error.to_string())
}

fn install_cbindgen(theos: &Path) -> Result<(), String> {
    let root = theos.join("cbindgen");
    let binary = root.join("bin/cbindgen");
    let installed = repo::output(
        &repo::path(&[]),
        &binary.to_string_lossy(),
        &strings(&["--version"]),
    )
    .unwrap_or_default();
    if !installed
        .split_whitespace()
        .any(|word| word == CBINDGEN_VERSION)
    {
        repo::run(
            &repo::path(&[]),
            "cargo",
            &strings(&[
                "install",
                "cbindgen",
                "--version",
                CBINDGEN_VERSION,
                "--locked",
                "--root",
                &root.to_string_lossy(),
            ]),
        )?;
    }
    let Ok(github_path) = std::env::var("GITHUB_PATH") else {
        return Ok(());
    };
    let line = format!("{}\n", root.join("bin").display());
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&github_path)
        .map_err(|error| format!("Failed to open GITHUB_PATH {github_path}: {error}"))?;
    std::io::Write::write_all(&mut file, line.as_bytes()).map_err(|error| error.to_string())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("prepare-theos")
        .string("theos", &environment("THEOS"))
        .parse(arguments)?;
    let theos = flags.get("theos");
    if theos.is_empty() {
        return Err("set --theos or THEOS to the Theos checkout".into());
    }
    let theos_head = remote_head("https://github.com/theos/theos")?;
    if cfg!(target_os = "macos") {
        repo::run(
            &repo::path(&[]),
            "brew",
            &strings(&["install", "ldid", "make"]),
        )?;
    }
    update_theos(Path::new(&theos), &theos_head)?;
    if !cfg!(target_os = "macos") {
        install_linux_toolchain(Path::new(&theos))?;
        install_linux_ldid(Path::new(&theos))?;
    }
    install_ios_sdk(Path::new(&theos))?;
    install_cbindgen(Path::new(&theos))
}
