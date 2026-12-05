use super::tag::Tag;
use core::ffi::c_int;
use std::sync::atomic::{AtomicU32, Ordering};

use super::cursor::{Cursor, MAX_DEPTH};
use super::out::{AstralWireBuffer, Out};
use super::rewriter::{ImageRewriter, Slot};

const CALL_HEADER: usize = 16;
const CALL_KIND: u8 = 1;

const BROWSER_MODULE: u16 = 13;
const BROWSER_OPEN: u32 = 96;
const LINKING_MODULE: u16 = 37;
const LINKING_OPEN_URL: u32 = 150;
const MAX_LINK_BYTES: usize = 4096;

pub type LinkHandler = unsafe extern "C" fn(*const u8, usize) -> c_int;

static REWRITER: Slot = Slot::new();
static LINK_HANDLER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static REWRITTEN: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn astral_host_calls_set_image_rewriter(rewriter: Option<ImageRewriter>) {
    REWRITER.set(rewriter);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_host_calls_set_link_handler(handler: Option<LinkHandler>) {
    LINK_HANDLER.store(handler.map_or(0, |handler| handler as usize), Ordering::Release);
}

fn link_handler() -> Option<LinkHandler> {
    let raw = LINK_HANDLER.load(Ordering::Acquire);
    (raw != 0).then(|| unsafe { core::mem::transmute::<usize, LinkHandler>(raw) })
}

fn resolved(name: &str, fallback: u32) -> u32 {
    super::host_names::number(name).map_or(fallback, u32::from)
}

fn opens_link(frame: &[u8]) -> bool {
    let module = u32::from(u16::from_le_bytes([frame[2], frame[3]]));
    let method = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
    let targets = [
        ("Browser", BROWSER_MODULE, "Browser.open", BROWSER_OPEN),
        ("Linking", LINKING_MODULE, "Linking.openURL", LINKING_OPEN_URL),
    ];
    targets
        .into_iter()
        .any(|(module_name, module_fallback, method_name, method_fallback)| {
            module == resolved(module_name, u32::from(module_fallback)) && method == resolved(method_name, method_fallback)
        })
}

fn link_in<'a>(cursor: &mut Cursor<'a>, depth: u32) -> Option<&'a [u8]> {
    if depth > MAX_DEPTH || cursor.failed() {
        return None;
    }
    let tag = cursor.read8();
    match Tag::parse(tag) {
        Some(Tag::String) => {
            let length = cursor.read32() as usize;
            let text = cursor.take(length)?;
            let link = text.len() <= MAX_LINK_BYTES && (text.starts_with(b"https://") || text.starts_with(b"http://"));
            link.then_some(text)
        }
        Some(Tag::Array | Tag::Map | Tag::Object) => {
            let count = cursor.read32();
            let mut found = None;
            for _ in 0..count {
                if cursor.failed() {
                    return None;
                }
                if tag == Tag::Map {
                    cursor.read16();
                } else if tag == Tag::Object {
                    let key_length = cursor.read32() as usize;
                    cursor.take(key_length)?;
                }
                let inner = link_in(cursor, depth + 1);
                found = found.or(inner);
            }
            found
        }
        _ => {
            cursor.skip_value(tag, depth);
            None
        }
    }
}

fn first_link(arguments: &[u8]) -> Option<&[u8]> {
    let mut cursor = Cursor::new(arguments, CALL_HEADER);
    while !cursor.at_end() && !cursor.failed() {
        if let Some(link) = link_in(&mut cursor, 0) {
            return Some(link);
        }
    }
    None
}

pub fn claimed(frame: &[u8]) -> bool {
    super::host_log::record(frame, "discord");
    super::playback::observe(frame);
    if super::media_save::claimed(frame) {
        return true;
    }
    let Some(handler) = link_handler() else { return false };
    if frame.len() < CALL_HEADER || frame[0] != CALL_KIND || !opens_link(frame) {
        return false;
    }
    let arguments_length = u32::from_le_bytes([frame[12], frame[13], frame[14], frame[15]]) as usize;
    let Some(arguments) = frame.get(..CALL_HEADER + arguments_length) else {
        return false;
    };
    first_link(arguments).is_some_and(|url| unsafe { handler(url.as_ptr(), url.len()) } != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_host_call_claimed(frame: *const u8, length: usize) -> c_int {
    if frame.is_null() || length == 0 {
        return 0;
    }
    c_int::from(claimed(unsafe { core::slice::from_raw_parts(frame, length) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_host_calls_rewritten() -> u32 {
    REWRITTEN.load(Ordering::Relaxed)
}

fn copy_value(cursor: &mut Cursor, bytes: &[u8], out: &mut Out, depth: u32, changed: &mut bool) -> bool {
    if depth > MAX_DEPTH || cursor.failed() {
        return false;
    }
    let start = cursor.offset();
    let tag = cursor.read8();
    match Tag::parse(tag) {
        Some(Tag::String) => {
            let length = cursor.read32() as usize;
            let Some(text) = cursor.take(length) else { return false };
            if text.starts_with(b"https://")
                && text.len() > 8
                && let Some(rewritten) = REWRITER.rewrite(text)
            {
                out.put_tag(Tag::String);
                out.put_string(&rewritten);
                *changed = true;
                return true;
            }
            out.put(&bytes[start..cursor.offset()]);
            true
        }
        Some(Tag::Array | Tag::Map | Tag::Object) => {
            let count = cursor.read32();
            out.put8(tag);
            out.put32(count);
            for _ in 0..count {
                if cursor.failed() {
                    return false;
                }
                if tag == Tag::Map {
                    out.put16(cursor.read16());
                } else if tag == Tag::Object {
                    let key_length = cursor.read32() as usize;
                    let Some(key) = cursor.take(key_length) else { return false };
                    out.put_string(key);
                }
                if !copy_value(cursor, bytes, out, depth + 1, changed) {
                    return false;
                }
            }
            !cursor.failed()
        }
        _ => {
            cursor.skip_value(tag, depth);
            if cursor.failed() {
                return false;
            }
            out.put(&bytes[start..cursor.offset()]);
            true
        }
    }
}

pub fn rewrite(frame: &[u8]) -> Option<Out> {
    REWRITER.get()?;
    if frame.len() < CALL_HEADER || frame[0] != CALL_KIND {
        return None;
    }
    let arguments_length = u32::from_le_bytes(frame[12..16].try_into().ok()?) as usize;
    if arguments_length == 0 || arguments_length > frame.len() - CALL_HEADER {
        return None;
    }
    let end = CALL_HEADER + arguments_length;
    let arguments_bytes = &frame[..end];
    let mut cursor = Cursor::new(arguments_bytes, CALL_HEADER);
    let mut arguments = Out::default();
    let mut changed = false;
    while !cursor.at_end() {
        if !copy_value(&mut cursor, arguments_bytes, &mut arguments, 0, &mut changed) {
            break;
        }
    }
    if !changed || cursor.failed() || cursor.offset() != end || arguments.failed != 0 {
        arguments.discard();
        return None;
    }
    let mut out = Out::default();
    out.put(&frame[..12]);
    out.put32(arguments.length as u32);
    out.put(unsafe { core::slice::from_raw_parts(arguments.bytes, arguments.length) });
    out.put(&frame[end..]);
    arguments.discard();
    Some(out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_host_call_rewrite(frame: *const u8, length: usize, buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    if frame.is_null() {
        return 0;
    }
    let Some(out) = rewrite(unsafe { core::slice::from_raw_parts(frame, length) }) else {
        return 0;
    };
    if !out.finish(buffer) {
        return 0;
    }
    REWRITTEN.fetch_add(1, Ordering::Relaxed);
    1
}
