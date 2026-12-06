use core::ffi::{c_char, c_int};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use crate::support::bridge::{AstralRustString, path};

static LATEST: Mutex<Option<(i64, Vec<u8>)>> = Mutex::new(None);
static CHECKED_AT: AtomicI64 = AtomicI64::new(i64::MIN);
static LOW: AtomicBool = AtomicBool::new(false);

pub const LOW_STORAGE_BYTES: u64 = 256 * 1024 * 1024;
const RECHECK_MS: i64 = 30_000;

pub fn free_bytes(directory: &Path) -> Option<u64> {
    let mut name = directory.as_os_str().as_bytes().to_vec();
    name.push(0);
    let mut stats: libc::statvfs = unsafe { core::mem::zeroed() };
    if unsafe { libc::statvfs(name.as_ptr().cast(), &mut stats) } != 0 {
        return None;
    }
    Some(widened(stats.f_bavail).saturating_mul(widened(stats.f_frsize)))
}

fn widened(count: impl Into<u64>) -> u64 {
    count.into()
}

pub fn is_low(free: Option<u64>) -> bool {
    free.is_some_and(|free| free < LOW_STORAGE_BYTES)
}

pub fn has_room(directory: &Path, now: i64) -> bool {
    let checked = CHECKED_AT.load(Ordering::Relaxed);
    if checked == i64::MIN || now.saturating_sub(checked) >= RECHECK_MS {
        LOW.store(is_low(free_bytes(directory)), Ordering::Relaxed);
        CHECKED_AT.store(now, Ordering::Relaxed);
    }
    !LOW.load(Ordering::Relaxed)
}

pub fn latest_failure() -> Option<(i64, String)> {
    LATEST
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .map(|(at, file)| (at, String::from_utf8_lossy(&file).into_owned()))
}

pub fn is_out_of_space(error: i32) -> bool {
    error == libc::ENOSPC || error == libc::EDQUOT
}

pub fn note_write_failure(error: i32, path: &Path, at: i64) {
    if !is_out_of_space(error) {
        return;
    }
    let file = path.file_name().map_or_else(Vec::new, |name| name.as_bytes().to_vec());
    *LATEST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((at, file));
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_is_out_of_space(error: c_int) -> c_int {
    c_int::from(is_out_of_space(error))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_note_write_failure(error: c_int, data: *const c_char, length: usize, at: i64) {
    note_write_failure(error, path(data, length), at);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_disk_full_note(at: *mut i64, file: *mut AstralRustString) -> c_int {
    let latest = LATEST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let Some((when, name)) = latest else { return 0 };
    if let Some(at) = unsafe { at.as_mut() } {
        *at = when;
    }
    if let Some(file) = unsafe { file.as_mut() } {
        *file = AstralRustString::new(name);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_clear_disk_full_note() {
    *LATEST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}
