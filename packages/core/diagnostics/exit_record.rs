use core::ffi::{c_char, c_int};
use std::path::{Path, PathBuf};

use crate::support::bridge::path;
use crate::support::files::{remove, write_atomically};

const FILE: &str = "exit-record";
const CRASHED: &str = super::crash_capture::CRASHED;
pub const EXIT_UNKNOWN: c_int = 0;
pub const EXIT_CRASHED: c_int = 1;
pub const EXIT_ENDED: c_int = 2;

pub struct CapturedCrash {
    pub time: i64,
    pub signal: i64,
    pub description: String,
    pub trace: String,
}

pub struct PreviousExit {
    pub kind: c_int,
    pub crash: Option<CapturedCrash>,
}

pub fn file(state: &Path) -> PathBuf {
    state.join(FILE)
}

fn record(directory: *const c_char, length: usize) -> PathBuf {
    file(path(directory, length))
}

fn clear(record: &Path) -> bool {
    !record.exists() || remove(record)
}

pub fn parse_crash(text: &str) -> Option<CapturedCrash> {
    let mut lines = text.lines();
    if lines.next()? != CRASHED {
        return None;
    }
    let time = lines.next()?.trim().parse().ok()?;
    let signal = lines.next()?.trim().parse().ok()?;
    let description = lines.next().unwrap_or_default().to_owned();
    let trace = lines.collect::<Vec<_>>().join("\n");
    Some(CapturedCrash {
        time,
        signal,
        description,
        trace,
    })
}

pub fn take(state: &Path) -> PreviousExit {
    let record = file(state);
    let text = std::fs::read(&record)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    clear(&record);
    match text {
        None => PreviousExit {
            kind: EXIT_UNKNOWN,
            crash: None,
        },
        Some(text) if text.starts_with(CRASHED) => PreviousExit {
            kind: EXIT_CRASHED,
            crash: parse_crash(&text),
        },
        Some(_) => PreviousExit {
            kind: EXIT_ENDED,
            crash: None,
        },
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_exit_record_mark_ended(directory: *const c_char, length: usize) -> c_int {
    c_int::from(write_atomically(&record(directory, length), b"ended"))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_exit_record_clear(directory: *const c_char, length: usize) -> c_int {
    c_int::from(clear(&record(directory, length)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_exit_record_take(directory: *const c_char, length: usize, native_crash: c_int) -> c_int {
    let previous = take(path(directory, length));
    if native_crash != 0 { EXIT_CRASHED } else { previous.kind }
}
