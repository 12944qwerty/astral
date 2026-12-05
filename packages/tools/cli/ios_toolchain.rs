use std::path::{Path, PathBuf};

use crate::flags::environment;
use crate::repo::{self, strings};

const UPSTREAM_CLANG: &str = "/usr/bin/clang-21";

pub struct Clang {
    pub program: String,
    pub arguments: Vec<String>,
    pub platform_sources: Vec<String>,
}

fn toolchain_directory() -> Result<PathBuf, String> {
    let directory = environment("IOS_TOOLCHAIN");
    if directory.is_empty() {
        return Err(
            "set IOS_TOOLCHAIN to a directory with the iOS toolchain and SDKs (astral prepare-ios)"
                .into(),
        );
    }
    Ok(PathBuf::from(directory))
}

fn sdk_version(path: &Path) -> Option<Vec<u32>> {
    let name = path.file_name()?.to_str()?;
    let version = name.strip_prefix("iPhoneOS")?.strip_suffix(".sdk")?;
    version.split('.').map(|part| part.parse().ok()).collect()
}

pub fn sdk() -> Result<PathBuf, String> {
    let directory = toolchain_directory()?.join("sdks");
    let entries = std::fs::read_dir(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter_map(|path| sdk_version(&path).map(|version| (version, path)))
        .max_by(|left, right| left.0.cmp(&right.0))
        .map(|(_, path)| path)
        .ok_or_else(|| format!("no iPhoneOS SDK in {}", directory.display()))
}

pub fn toolchain_bin() -> Result<PathBuf, String> {
    Ok(toolchain_directory()?
        .join("toolchain")
        .join("linux")
        .join("iphone")
        .join("bin"))
}

pub fn clang(minimum_ios: &str) -> Result<Clang, String> {
    if cfg!(target_os = "macos") {
        return Ok(Clang {
            program: "xcrun".into(),
            arguments: strings(&[
                "-sdk",
                "iphoneos",
                "clang",
                "-arch",
                "arm64",
                &format!("-miphoneos-version-min={minimum_ios}"),
            ]),
            platform_sources: Vec::new(),
        });
    }
    let sdk = sdk()?;
    let bin = toolchain_bin()?;
    let program = Some(environment("IOS_CLANG"))
        .filter(|clang| !clang.is_empty())
        .or_else(|| {
            Path::new(UPSTREAM_CLANG)
                .exists()
                .then(|| UPSTREAM_CLANG.to_owned())
        })
        .unwrap_or_else(|| repo::text(&bin.join("clang")));
    Ok(Clang {
        program,
        arguments: strings(&[
            "-fuse-ld=lld",
            "-target",
            &format!("arm64-apple-ios{minimum_ios}"),
            "-isysroot",
            &repo::text(&sdk),
            "-iframework",
            &repo::text(&sdk.join("System/Library/SubFrameworks")),
        ]),
        platform_sources: vec![repo::text(&repo::path(&[
            "packages",
            "ios",
            "linux",
            "availability.c",
        ]))],
    })
}

pub fn sign_ad_hoc(path: &Path, entitlements: Option<&Path>) -> Result<(), String> {
    let flag = entitlements.map_or_else(
        || "-S".to_owned(),
        |entitlements| format!("-S{}", repo::text(entitlements)),
    );
    repo::run(
        path.parent().unwrap_or(path),
        "ldid",
        &[flag, repo::text(path)],
    )
    .map_err(|error| format!("signing {} failed: {error}", path.display()))
}
