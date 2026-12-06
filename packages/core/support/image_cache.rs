use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::diagnostics::disk_full;
use crate::support::bridge::epoch_ms;
use crate::support::crypto::{hex, sha256};
use crate::support::files::{read_text, write_atomically};

const SHA256_HEX_LENGTH: usize = 64;

pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PINS_PER_OWNER: usize = 512;
const PINS_FILE: &str = "pins.toml";

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static PINS: Mutex<Option<BTreeMap<String, BTreeSet<String>>>> = Mutex::new(None);
static IN_FLIGHT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn configure(directory: &Path) {
    let _ = std::fs::create_dir_all(directory);
    let _ = DIRECTORY.set(directory.to_path_buf());
}

pub fn directory() -> Option<&'static PathBuf> {
    DIRECTORY.get()
}

pub fn key(url: &str) -> String {
    hex(&sha256(url.as_bytes()))
}

pub fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

pub fn read(url: &str) -> Option<Vec<u8>> {
    let path = directory()?.join(key(url));
    let bytes = read_text(&path)?;
    let _ = std::fs::File::options()
        .append(true)
        .open(&path)
        .and_then(|file| file.set_modified(std::time::SystemTime::now()));
    Some(bytes)
}

pub fn contains(url: &str) -> bool {
    directory().is_some_and(|directory| directory.join(key(url)).is_file())
}

fn pins() -> MutexGuard<'static, Option<BTreeMap<String, BTreeSet<String>>>> {
    let mut guard = PINS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        let loaded = directory()
            .and_then(|directory| read_text(&directory.join(PINS_FILE)))
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        *guard = Some(loaded);
    }
    guard
}

fn save_pins(pinned: &BTreeMap<String, BTreeSet<String>>) {
    let Some(directory) = directory() else { return };
    if let Ok(text) = toml::to_string(pinned) {
        let _ = write_atomically(&directory.join(PINS_FILE), text.as_bytes());
    }
}

fn pinned_keys() -> BTreeSet<String> {
    pins().as_ref().map(|pinned| pinned.keys().cloned().collect()).unwrap_or_default()
}

pub fn pin(owner: &str, url: &str) -> bool {
    let mut guard = pins();
    let pinned = guard.get_or_insert_with(BTreeMap::new);
    let owned = pinned.values().filter(|owners| owners.contains(owner)).count();
    let key = key(url);
    if owned >= MAX_PINS_PER_OWNER && !pinned.get(&key).is_some_and(|owners| owners.contains(owner)) {
        return false;
    }
    if pinned.entry(key).or_default().insert(owner.to_owned()) {
        save_pins(pinned);
    }
    true
}

pub fn unpin(owner: &str, url: &str) {
    let mut guard = pins();
    let pinned = guard.get_or_insert_with(BTreeMap::new);
    let key = key(url);
    let Some(owners) = pinned.get_mut(&key) else { return };
    if !owners.remove(owner) {
        return;
    }
    if owners.is_empty() {
        pinned.remove(&key);
    }
    save_pins(pinned);
}

pub fn forget_owner(owner: &str) {
    let mut guard = pins();
    let pinned = guard.get_or_insert_with(BTreeMap::new);
    let before = pinned.len();
    let mut changed = false;
    pinned.retain(|_, owners| {
        changed |= owners.remove(owner);
        !owners.is_empty()
    });
    if changed || pinned.len() != before {
        save_pins(pinned);
    }
}

fn trim(directory: &Path) {
    let pinned = pinned_keys();
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_name().len() == SHA256_HEX_LENGTH)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= MAX_CACHE_BYTES {
            break;
        }
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if pinned.contains(&name) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

pub fn store(url: &str, bytes: &[u8]) -> bool {
    let Some(directory) = directory() else { return false };
    if !is_image(bytes) || bytes.len() as u64 > MAX_IMAGE_BYTES {
        return false;
    }
    if !disk_full::has_room(directory, epoch_ms()) {
        return false;
    }
    if !write_atomically(&directory.join(key(url)), bytes) {
        return false;
    }
    trim(directory);
    true
}

fn claim(url: &str) -> bool {
    let mut guard = IN_FLIGHT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.get_or_insert_with(HashSet::new).insert(url.to_owned())
}

fn release(url: &str) {
    let mut guard = IN_FLIGHT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(urls) = guard.as_mut() {
        urls.remove(url);
    }
}

pub fn prefetch(urls: Vec<String>, fetch: fn(&str, u64) -> Option<Vec<u8>>) {
    let wanted: Vec<String> = urls.into_iter().filter(|url| !contains(url) && claim(url)).collect();
    if wanted.is_empty() {
        return;
    }
    crate::support::executor::spawn(move || {
        for url in wanted {
            if let Some(bytes) = fetch(&url, MAX_IMAGE_BYTES) {
                store(&url, &bytes);
            }
            release(&url);
        }
    });
}
