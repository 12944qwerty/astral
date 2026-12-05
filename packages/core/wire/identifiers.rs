use super::fast_map::HashMap;
use super::tag::{Op, Tag};
use core::ffi::{c_char, c_int};
use std::sync::Mutex;

use super::cursor::Cursor;
use super::format::{MAX_SPANS, Span, child, find_string, scan, type_is};
use super::properties;

const MAX_IDENTIFIERS: usize = 2048;
const MAX_IDENTIFIER: usize = 112;
const ROUTABLE: [&[u8]; 5] = [
    b"astral.",
    b"settings.row.astral",
    b"expression.sticker:",
    b"expression.gif:",
    b"expression.emoji:",
];
const EVICTABLE: &[u8] = b"expression.";

pub const STICKER_BUTTON_PREFIX: &str = "message.sticker:";
const STICKER_PATH: &[u8] = b"/stickers/";
const STICKER_HOSTS: [&[u8]; 2] = [b"https://cdn.discordapp.com", b"https://media.discordapp.net"];

static NAMED: Mutex<Option<HashMap<i32, Vec<u8>>>> = Mutex::new(None);
static STICKER_MEDIA: Mutex<Option<HashMap<i32, u64>>> = Mutex::new(None);

fn routable(text: &[u8]) -> bool {
    ROUTABLE.iter().any(|prefix| text.starts_with(prefix))
}

pub(crate) fn accessibility_id<'a>(bytes: &'a [u8], span: &Span) -> Option<&'a [u8]> {
    let wanted = properties::current().accessibility_id;
    let mut cursor = Cursor::new(bytes, span.start + 5);
    if span.op == Op::Create {
        let length = cursor.read16() as usize;
        cursor.skip(length);
    }
    let count = cursor.read16();
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted && tag == Tag::String {
            let length = cursor.read32() as usize;
            return cursor.take(length);
        }
        cursor.skip_value(tag, 0);
    }
    None
}

pub fn sticker_of_url(url: &[u8]) -> Option<u64> {
    let rest = STICKER_HOSTS
        .iter()
        .find_map(|host| url.strip_prefix(*host))?
        .strip_prefix(STICKER_PATH)?;
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let id = core::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
    (digits > 0 && rest.get(digits) == Some(&b'.')).then_some(id)
}

pub(crate) fn sticker_media(bytes: &[u8], span: &Span) -> Option<u64> {
    let properties = properties::current();
    let url = if type_is(bytes, span, b"lottie") {
        find_string(bytes, span, properties.src)
    } else if type_is(bytes, span, b"image") {
        find_string(bytes, span, properties.uri)
    } else {
        None
    }?;
    sticker_of_url(url)
}

fn note_sticker_media(bytes: &[u8], span: &Span) {
    let Ok(mut media) = STICKER_MEDIA.lock() else { return };
    let media = media.get_or_insert_with(HashMap::default);
    match sticker_media(bytes, span) {
        Some(sticker) => {
            if media.len() >= MAX_IDENTIFIERS && !media.contains_key(&span.id) {
                media.clear();
            }
            media.insert(span.id, sticker);
        }
        None => {
            media.remove(&span.id);
        }
    }
}

fn sticker_button(bytes: &[u8], span: &Span) -> Option<Vec<u8>> {
    if span.child_count != 1 {
        return None;
    }
    let only = child(bytes, span, 0);
    let sticker = STICKER_MEDIA.lock().ok()?.as_ref()?.get(&only).copied()?;
    Some(format!("{STICKER_BUTTON_PREFIX}{sticker}").into_bytes())
}

static LAUNCH_PAD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
const LAUNCH_PAD_IDENTIFIER: &[u8] = b"launch-pad";

pub fn launch_pad() -> i32 {
    LAUNCH_PAD.load(core::sync::atomic::Ordering::Acquire)
}

pub fn note(bytes: &[u8]) {
    if bytes.first() != Some(&1) {
        return;
    }
    let mut spans = vec![Span::default(); MAX_SPANS];
    let Some(count) = scan(bytes, &mut spans) else { return };
    let Ok(mut named) = NAMED.lock() else { return };
    let named = named.get_or_insert_with(HashMap::default);
    for removed in super::children::removed_descendants() {
        named.remove(&removed);
    }
    for span in &spans[..count] {
        if span.op == Op::SetRoot {
            crate::app::toasts::note_root(span.id);
            continue;
        }
        if span.op == Op::SetChildren && span.id != 0 && span.id == crate::app::toasts::anchor_in_use() {
            crate::app::toasts::root_children_replaced();
            continue;
        }
        if span.op == Op::SetChildren && span.id != 0 && crate::app::overlays::hosts_in_use().contains(&span.id) {
            crate::app::overlays::host_children_replaced(span.id);
        }
        if span.op == Op::Remove {
            for position in 0..span.child_count {
                named.remove(&super::format::child(&bytes[..span.end], span, position));
            }
            continue;
        }
        if span.op == Op::SetChildren {
            if let Some(name) = sticker_button(&bytes[..span.end], span)
                && !named.get(&span.id).is_some_and(|current| routable(current))
            {
                named.insert(span.id, name);
            }
            continue;
        }
        if span.op != Op::Create && span.op != Op::Update {
            continue;
        }
        if span.op == Op::Create {
            note_sticker_media(&bytes[..span.end], span);
        }
        let Some(text) = accessibility_id(&bytes[..span.end], span) else {
            if span.op == Op::Create {
                named.remove(&span.id);
            }
            continue;
        };
        if text == LAUNCH_PAD_IDENTIFIER {
            LAUNCH_PAD.store(span.id, core::sync::atomic::Ordering::Release);
        }
        if routable(text) && text.len() < MAX_IDENTIFIER {
            if named.len() >= MAX_IDENTIFIERS
                && !named.contains_key(&span.id)
                && let Some(evicted) = evictable(named)
            {
                named.remove(&evicted);
            }
            named.insert(span.id, text.to_vec());
        } else {
            named.remove(&span.id);
        }
    }
}

fn evictable(named: &HashMap<i32, Vec<u8>>) -> Option<i32> {
    named
        .iter()
        .find(|(_, name)| name.starts_with(EVICTABLE))
        .or_else(|| named.iter().next())
        .map(|(id, _)| *id)
}

pub fn identifier(id: i32) -> Option<Vec<u8>> {
    NAMED.lock().ok()?.as_ref()?.get(&id).cloned()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_note_identifiers(bytes: *const u8, length: usize) {
    if bytes.is_null() || length == 0 {
        return;
    }
    note(unsafe { core::slice::from_raw_parts(bytes, length) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_identifier(id: i32, out: *mut c_char, capacity: usize) -> c_int {
    let Some(text) = identifier(id) else { return 0 };
    if out.is_null() || capacity == 0 || text.is_empty() {
        return 0;
    }
    let length = text.len().min(capacity - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), out.cast::<u8>(), length);
        *out.add(length) = 0;
    }
    1
}
