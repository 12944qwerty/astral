use std::path::{Path, PathBuf};

pub const QUOTA: u64 = 16 << 20;
const MAX_NAME: usize = 128;
const MAX_FILES: usize = 256;

pub enum Written {
    Saved,
    OverQuota,
    TooMany,
    Failed,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub fn folder(root: &Path, plugin: &str) -> PathBuf {
    root.join(plugin)
}

fn entries(root: &Path, plugin: &str) -> Vec<(String, u64)> {
    let Ok(listing) = std::fs::read_dir(folder(root, plugin)) else {
        return Vec::new();
    };
    let mut found: Vec<(String, u64)> = listing
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            valid_name(&name).then(|| (name, entry.metadata().map_or(0, |metadata| metadata.len())))
        })
        .collect();
    found.sort();
    found
}

pub fn list(root: &Path, plugin: &str) -> Vec<(String, u64)> {
    entries(root, plugin)
}

pub fn used(root: &Path, plugin: &str) -> u64 {
    entries(root, plugin).iter().map(|(_, size)| size).sum()
}

pub fn read(root: &Path, plugin: &str, name: &str) -> Option<Vec<u8>> {
    std::fs::read(folder(root, plugin).join(name)).ok()
}

pub fn write(root: &Path, plugin: &str, name: &str, data: &[u8]) -> Written {
    let existing = entries(root, plugin);
    let replaced = existing.iter().find(|(file, _)| file == name).map(|(_, size)| *size);
    if replaced.is_none() && existing.len() >= MAX_FILES {
        return Written::TooMany;
    }
    let others: u64 = existing.iter().map(|(_, size)| size).sum::<u64>() - replaced.unwrap_or(0);
    if others + data.len() as u64 > QUOTA {
        return Written::OverQuota;
    }
    let directory = folder(root, plugin);
    let staged = directory.join(format!(".{name}.partial"));
    let saved = std::fs::create_dir_all(&directory).is_ok()
        && std::fs::write(&staged, data).is_ok()
        && std::fs::rename(&staged, directory.join(name)).is_ok();
    if saved {
        Written::Saved
    } else {
        let _ = std::fs::remove_file(staged);
        Written::Failed
    }
}

pub fn remove(root: &Path, plugin: &str, name: &str) -> bool {
    std::fs::remove_file(folder(root, plugin).join(name)).is_ok()
}

pub fn remove_all(root: &Path, plugin: &str) {
    let _ = std::fs::remove_dir_all(folder(root, plugin));
}
