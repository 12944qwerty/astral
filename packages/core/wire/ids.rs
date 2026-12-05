use core::ffi::{CStr, c_char, c_int};
use std::sync::atomic::{AtomicU64, Ordering};

use std::sync::LazyLock;

use memchr::memmem::Finder;

const MIN_SNOWFLAKE_DIGITS: usize = 15;

static AVATAR_MARKERS: LazyLock<[Finder<'static>; 2]> = LazyLock::new(|| [Finder::new(b"/avatars/"), Finder::new(b"/users/")]);

static CURRENT_CHANNEL: AtomicU64 = AtomicU64::new(0);
static PRESSED_CHANNEL: AtomicU64 = AtomicU64::new(0);

pub fn parse_id(text: &[u8]) -> u64 {
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    if digits < MIN_SNOWFLAKE_DIGITS {
        return 0;
    }
    text[..digits]
        .iter()
        .fold(0u64, |value, digit| value.wrapping_mul(10).wrapping_add(u64::from(digit - b'0')))
}

pub fn avatar_user(text: &[u8]) -> u64 {
    AVATAR_MARKERS
        .iter()
        .flat_map(|marker| {
            marker
                .find_iter(text)
                .map(move |index| parse_id(&text[index + marker.needle().len()..]))
        })
        .find(|user| *user != 0)
        .unwrap_or(0)
}

pub fn prefixed(text: &[u8], prefix: &[u8]) -> Option<u64> {
    if text.len() <= prefix.len() || !text.starts_with(prefix) {
        return None;
    }
    let id = parse_id(&text[prefix.len()..]);
    (id != 0).then_some(id)
}

pub fn current_channel() -> u64 {
    CURRENT_CHANNEL.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_current_channel() -> u64 {
    current_channel()
}

pub fn pressed_channel() -> u64 {
    PRESSED_CHANNEL.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_note_pressed_identifier(text: *const u8, length: usize) {
    if text.is_null() {
        return;
    }
    let identifier = unsafe { core::slice::from_raw_parts(text, length) };
    if let Some(channel) = identifier.strip_prefix(b"navigation.channel:").map(parse_id).filter(|id| *id != 0) {
        PRESSED_CHANNEL.store(channel, Ordering::Relaxed);
    }
    if identifier.starts_with(crate::wire::identifiers::STICKER_BUTTON_PREFIX.as_bytes()) {
        crate::app::remember_press(&String::from_utf8_lossy(identifier));
    }
}

#[unsafe(export_name = "wireSetCurrentChannel")]
pub extern "C" fn wire_set_current_channel(channel: u64) {
    CURRENT_CHANNEL.store(channel, Ordering::Relaxed);
}

#[unsafe(export_name = "wireAvatarUser")]
pub unsafe extern "C" fn wire_avatar_user(text: *const u8, length: usize) -> u64 {
    if text.is_null() {
        return 0;
    }
    avatar_user(unsafe { core::slice::from_raw_parts(text, length) })
}

#[unsafe(export_name = "wirePrefixed")]
pub unsafe extern "C" fn wire_prefixed(text: *const u8, length: usize, prefix: *const c_char, suffix: *mut u64) -> c_int {
    if text.is_null() || prefix.is_null() || suffix.is_null() {
        return 0;
    }
    let text = unsafe { core::slice::from_raw_parts(text, length) };
    let id = prefixed(text, unsafe { CStr::from_ptr(prefix) }.to_bytes()).unwrap_or(0);
    unsafe { *suffix = id };
    c_int::from(id != 0)
}
