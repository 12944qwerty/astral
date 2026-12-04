use std::path::{Path, PathBuf};

const PREVIOUS_SUFFIX: &str = ".previous";

pub fn previous_path(root: &Path, identifier: &str) -> PathBuf {
    root.join(format!(".{identifier}{PREVIOUS_SUFFIX}"))
}

fn kept_identifier(name: &str) -> Option<&str> {
    name.strip_prefix('.')?
        .strip_suffix(PREVIOUS_SUFFIX)
        .filter(|identifier| !identifier.is_empty())
}

fn kept(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut identifiers: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| kept_identifier(&entry.file_name().to_string_lossy()).map(str::to_owned))
        .collect();
    identifiers.sort();
    identifiers
}

pub fn replace_keeping_previous(root: &Path, identifier: &str, staging: &Path) -> Result<(), String> {
    let target = root.join(identifier);
    let previous = previous_path(root, identifier);
    let keep_earlier = previous.exists();
    let moved = if !target.exists() {
        Ok(())
    } else if keep_earlier {
        std::fs::remove_dir_all(&target)
    } else {
        std::fs::rename(&target, &previous)
    };
    if moved.is_err() {
        let _ = std::fs::remove_dir_all(staging);
        return Err("could not replace the installed package".to_owned());
    }
    if std::fs::rename(staging, &target).is_err() {
        if !keep_earlier {
            let _ = std::fs::rename(&previous, &target);
        }
        let _ = std::fs::remove_dir_all(staging);
        return Err("could not install the package".to_owned());
    }
    Ok(())
}

pub fn roll_back(root: &Path) -> Vec<String> {
    kept(root)
        .into_iter()
        .filter(|identifier| {
            let target = root.join(identifier);
            let _ = std::fs::remove_dir_all(&target);
            std::fs::rename(previous_path(root, identifier), &target).is_ok()
        })
        .collect()
}

pub fn settle(root: &Path) {
    for identifier in kept(root) {
        let _ = std::fs::remove_dir_all(previous_path(root, &identifier));
    }
}

pub fn forget(root: &Path, identifier: &str) {
    let _ = std::fs::remove_dir_all(previous_path(root, identifier));
}
