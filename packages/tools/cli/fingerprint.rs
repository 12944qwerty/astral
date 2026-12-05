use sha2::{Digest, Sha256};

use crate::repo;

pub fn of_files(seed: &[u8], patterns: &[&str]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(seed);
    let mut files = repo::tracked_files(patterns)?;
    files.sort();
    for file in files {
        let Ok(contents) = std::fs::read(repo::path(&[&file])) else {
            continue;
        };
        hasher.update(file.as_bytes());
        hasher.update((contents.len() as u64).to_le_bytes());
        hasher.update(&contents);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn marker(cache: &str, fingerprint: &str) -> std::path::PathBuf {
    repo::path(&["target", "astral-cache", cache]).join(fingerprint)
}

pub fn passed(cache: &str, fingerprint: &str) -> bool {
    marker(cache, fingerprint).is_file()
}

pub fn record(cache: &str, fingerprint: &str) -> Result<(), String> {
    let marker = marker(cache, fingerprint);
    if let Some(folder) = marker.parent() {
        let _ = std::fs::remove_dir_all(folder);
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    std::fs::write(&marker, b"").map_err(|error| format!("{}: {error}", marker.display()))
}
