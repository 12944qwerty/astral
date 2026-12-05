use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::repo;

const KEPT_PER_SOURCE: usize = 3;
const OBJECT_EXTENSIONS: [&str; 2] = ["o", "Td"];

struct Build {
    hash: String,
    modified: SystemTime,
}

fn split_object(name: &str) -> Option<(&str, &str)> {
    let (rest, extension) = name.rsplit_once('.')?;
    if !OBJECT_EXTENSIONS.contains(&extension) {
        return None;
    }
    let (source, hash) = rest.rsplit_once('.')?;
    let hashed = hash.len() == 8 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    hashed.then_some((source, hash))
}

fn object_folders(root: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut has_objects = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if !path
                .extension()
                .is_some_and(|extension| extension == "dSYM")
            {
                object_folders(&path, found);
            }
        } else if entry.file_name().to_str().and_then(split_object).is_some() {
            has_objects = true;
        }
    }
    if has_objects {
        found.push(root.to_owned());
    }
}

fn stale_hashes(folder: &Path) -> BTreeMap<String, Vec<String>> {
    let mut builds: BTreeMap<String, Vec<Build>> = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some((source, hash)) = name.to_str().and_then(split_object) else {
            continue;
        };
        if !name.to_str().is_some_and(|name| name.ends_with(".o")) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        builds.entry(source.to_owned()).or_default().push(Build {
            hash: hash.to_owned(),
            modified,
        });
    }
    builds
        .into_iter()
        .map(|(source, mut versions)| {
            versions.sort_by_key(|build| std::cmp::Reverse(build.modified));
            let stale = versions
                .into_iter()
                .skip(KEPT_PER_SOURCE)
                .map(|build| build.hash)
                .collect();
            (source, stale)
        })
        .collect()
}

pub fn prune(theos: &Path) -> (usize, u64) {
    let mut folders = Vec::new();
    object_folders(&theos.join("obj"), &mut folders);
    let mut removed = 0;
    let mut bytes = 0;
    for folder in folders {
        for (source, hashes) in stale_hashes(&folder) {
            for hash in hashes {
                for extension in OBJECT_EXTENSIONS {
                    let path = folder.join(format!("{source}.{hash}.{extension}"));
                    let size = std::fs::metadata(&path).map_or(0, |metadata| metadata.len());
                    if std::fs::remove_file(&path).is_ok() {
                        removed += 1;
                        bytes += size;
                    }
                }
            }
        }
    }
    (removed, bytes)
}

pub fn run(_arguments: &[String]) -> Result<(), String> {
    let (removed, bytes) = prune(&repo::path(&["packages", "ios", ".theos"]));
    if removed > 0 {
        println!(
            "prune-theos: removed {removed} stale objects ({} MiB)",
            bytes / (1024 * 1024)
        );
    }
    Ok(())
}
