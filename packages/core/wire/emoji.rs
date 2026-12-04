use super::fast_map::HashMap;
use super::tag::{Op, Tag};
use core::ffi::{CStr, c_char, c_int};
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::cursor::Cursor;
use super::decorate::number_property;
use super::format::{Span, batch_of, child, find_string, spans_of, type_is, wire_child_list, wire_creation, wire_scan};
use super::out::{AstralWireBuffer, Out};
use super::properties;

pub type EmojiResolver = unsafe extern "C" fn(*const c_char, *mut c_char, usize) -> c_int;

const MAX_URL: usize = 512;
const MAX_CODEPOINTS: usize = 128;
const MAX_DEPTH: u32 = 6;
const SCHEME: &[u8] = b"emoji://";
const REACTION_PREFIX: &[u8] = b"message.reaction:";
const UNICODE_MARKER: &[u8] = b":unicode:";
const GLYPH_CAPACITY: usize = 64;
const TRACKED_NODES: usize = 4096;
const TRACKED_BYTES: usize = 16 * 1024;
const REACTION_SIZE: f64 = 20.0;
const LONE_GLYPH_MIN_SIZE: f64 = 24.0;
const LONE_GLYPH_MAX_BYTES: usize = 32;
const VARIATION_SELECTOR: &[u8] = b"-fe0f";

type EmojiProperty = (u16, u8, Vec<u8>);
type TrackedGlyph = (Vec<u8>, f64);

static RESOLVER: AtomicUsize = AtomicUsize::new(0);
static TRACKED: Mutex<Option<HashMap<i32, Vec<EmojiProperty>>>> = Mutex::new(None);
static REACTIONS: Mutex<Option<HashMap<i32, TrackedGlyph>>> = Mutex::new(None);

fn remember<T>(map: &Mutex<Option<HashMap<i32, T>>>, id: i32, value: T) {
    let Ok(mut guard) = map.lock() else { return };
    let entries = guard.get_or_insert_with(HashMap::default);
    if entries.len() >= TRACKED_NODES && !entries.contains_key(&id) {
        entries.clear();
    }
    entries.insert(id, value);
}

fn forget<T>(map: &Mutex<Option<HashMap<i32, T>>>, id: i32) {
    if let Ok(mut guard) = map.lock()
        && let Some(entries) = guard.as_mut()
    {
        entries.remove(&id);
    }
}

fn emoji_properties(bytes: &[u8], span: &Span) -> (bool, Vec<EmojiProperty>) {
    let properties = properties::current();
    let mut cursor = Cursor::new(bytes, span.start + 5);
    if span.op == Op::Create {
        let type_length = cursor.read16() as usize;
        cursor.skip(type_length);
    }
    let count = cursor.read16();
    let (mut touched, mut found) = (false, Vec::new());
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        let at = cursor.offset();
        cursor.skip_value(tag, 0);
        if cursor.failed() || (property != properties.uri && property != properties.spans) {
            continue;
        }
        touched = true;
        let Some(value) = bytes.get(at..cursor.offset()) else { continue };
        if value.len() <= TRACKED_BYTES && crate::support::bytes::contains(value, SCHEME) {
            found.push((property, tag, value.to_vec()));
        }
    }
    (touched, found)
}

fn track_emoji_nodes(bytes: &[u8], spans: &[Span]) {
    for removed in super::children::removed_descendants() {
        forget(&TRACKED, removed);
        forget(&REACTIONS, removed);
    }
    for span in spans {
        if span.op == Op::Remove {
            for position in 0..span.child_count {
                let removed = child(bytes, span, position);
                forget(&TRACKED, removed);
                forget(&REACTIONS, removed);
            }
            continue;
        }
        if span.op != Op::Create && span.op != Op::Update {
            continue;
        }
        match emoji_properties(bytes, span) {
            (_, found) if !found.is_empty() => remember(&TRACKED, span.id, found),
            (true, _) => forget(&TRACKED, span.id),
            _ => {}
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_set_emoji_resolver(resolver: Option<EmojiResolver>) {
    RESOLVER.store(resolver.map_or(0, |function| function as usize), Ordering::Release);
}

fn resolver() -> Option<EmojiResolver> {
    let raw = RESOLVER.load(Ordering::Acquire);
    (raw != 0).then(|| unsafe { core::mem::transmute::<usize, EmojiResolver>(raw) })
}

fn resolve(codepoints: &[u8]) -> Option<Vec<u8>> {
    let resolver = resolver()?;
    let codepoints = CString::new(codepoints).ok()?;
    let mut url = [0 as c_char; MAX_URL];
    if unsafe { resolver(codepoints.as_ptr(), url.as_mut_ptr(), MAX_URL) } <= 0 {
        return None;
    }
    url[MAX_URL - 1] = 0;
    Some(unsafe { CStr::from_ptr(url.as_ptr()) }.to_bytes().to_vec())
}

fn resolve_uri(text: &[u8]) -> Option<Vec<u8>> {
    let codepoints = text.strip_prefix(SCHEME)?;
    if codepoints.is_empty() || codepoints.len() >= MAX_CODEPOINTS {
        return None;
    }
    resolve(codepoints)
}

fn copy_tagged(out: &mut Out, cursor: &mut Cursor, key: u16, depth: u32, replaced: &mut bool) -> bool {
    let tag = cursor.read8();
    out.put8(tag);
    copy_value(out, cursor, tag, key, depth, replaced)
}

fn copy_value(out: &mut Out, cursor: &mut Cursor, tag: u8, key: u16, depth: u32, replaced: &mut bool) -> bool {
    if depth > MAX_DEPTH || cursor.failed() {
        return false;
    }
    match Tag::parse(tag) {
        Some(Tag::String) => {
            let length = cursor.read32() as usize;
            let Some(text) = cursor.take(length) else { return false };
            match (key == properties::current().uri).then(|| resolve_uri(text)).flatten() {
                Some(url) => {
                    out.put_string(&url);
                    *replaced = true;
                }
                None => out.put_string(text),
            }
            true
        }
        Some(Tag::Array) => {
            let count = cursor.read32();
            out.put32(count);
            for _ in 0..count {
                if cursor.failed() {
                    break;
                }
                copy_tagged(out, cursor, 0, depth + 1, replaced);
            }
            !cursor.failed()
        }
        Some(Tag::Map) => {
            let count = cursor.read32();
            out.put32(count);
            for _ in 0..count {
                if cursor.failed() {
                    break;
                }
                let entry = cursor.read16();
                out.put16(entry);
                copy_tagged(out, cursor, entry, depth + 1, replaced);
            }
            !cursor.failed()
        }
        _ => {
            let start = cursor.offset();
            cursor.skip_value(tag, depth);
            if cursor.failed() {
                return false;
            }
            out.put(&cursor_bytes(cursor)[start..cursor.offset()]);
            true
        }
    }
}

fn cursor_bytes<'a>(cursor: &Cursor<'a>) -> &'a [u8] {
    cursor.bytes()
}

fn contains_emoji(bytes: &[u8], span: &Span) -> bool {
    bytes
        .get(span.start..span.end)
        .is_some_and(|node| crate::support::bytes::contains(node, SCHEME))
}

fn copy_node(bytes: &[u8], span: &Span, out: &mut Out) -> bool {
    let properties = properties::current();
    let mut cursor = Cursor::new(bytes, span.start + 5);
    if span.op == Op::Create {
        let type_length = cursor.read16() as usize;
        cursor.skip(type_length);
    }
    if cursor.failed() {
        return false;
    }
    out.put(&bytes[span.start..cursor.offset()]);
    let count = cursor.read16();
    out.put16(count);
    let mut replaced = false;
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        out.put16(property);
        out.put8(tag);
        if property == properties.uri || property == properties.spans {
            copy_value(out, &mut cursor, tag, property, 0, &mut replaced);
        } else {
            let at = cursor.offset();
            cursor.skip_value(tag, 0);
            if !cursor.failed() {
                out.put(&bytes[at..cursor.offset()]);
            }
        }
    }
    if !cursor.failed() && cursor.offset() < span.end {
        out.put(&bytes[cursor.offset()..span.end]);
    }
    !cursor.failed() && replaced
}

#[unsafe(export_name = "wireEmojiBatch")]
pub unsafe extern "C" fn wire_emoji_batch(
    bytes: *const u8,
    length: usize,
    spans: *mut Span,
    count: *mut usize,
    new_length: *mut usize,
) -> *mut u8 {
    if resolver().is_none() || bytes.is_null() || spans.is_null() || count.is_null() || new_length.is_null() {
        return core::ptr::null_mut();
    }
    let data = unsafe { core::slice::from_raw_parts(bytes, length) };
    let scanned = unsafe { core::slice::from_raw_parts(spans, *count) };
    track_emoji_nodes(data, scanned);
    let candidate = |span: &&Span| (span.op == Op::Create || span.op == Op::Update) && contains_emoji(data, span);
    if !scanned.iter().any(|span| candidate(&span)) {
        return core::ptr::null_mut();
    }
    let mut out = Out::default();
    let mut copied = 0;
    let mut replaced = false;
    for span in scanned.iter().filter(candidate) {
        out.put(&data[copied..span.start]);
        let mut node = Out::default();
        if copy_node(&data[..span.end], span, &mut node) && node.failed == 0 {
            out.put(unsafe { core::slice::from_raw_parts(node.bytes, node.length) });
            replaced = true;
        } else {
            out.put(&data[span.start..span.end]);
        }
        node.discard();
        copied = span.end;
    }
    out.put(&data[copied..]);
    let mut checked = 0;
    if !replaced || out.failed != 0 || unsafe { wire_scan(out.bytes, out.length, spans, &mut checked) } != 0 {
        out.discard();
        if replaced {
            unsafe { wire_scan(bytes, length, spans, count) };
        }
        return core::ptr::null_mut();
    }
    unsafe {
        *count = checked;
        *new_length = out.length;
    }
    out.bytes
}

fn reaction_codepoints<'a>(bytes: &'a [u8], span: &Span) -> Option<&'a [u8]> {
    let identifier = find_string(bytes, span, properties::current().accessibility_id)?;
    let rest = identifier.strip_prefix(REACTION_PREFIX)?;
    if rest.is_empty() {
        return None;
    }
    let at = crate::support::bytes::find(rest, UNICODE_MARKER)?;
    let points = &rest[at + UNICODE_MARKER.len()..];
    (!points.is_empty() && points.len() < MAX_CODEPOINTS).then_some(points)
}

fn glyph_text(bytes: *const u8, spans: &[Span], id: i32, depth: u32) -> i32 {
    if depth >= 3 {
        return 0;
    }
    let Some(list) = (unsafe { wire_child_list(bytes, spans.as_ptr(), spans.len(), id).as_ref() }) else {
        return 0;
    };
    if list.child_count == 0 {
        return 0;
    }
    let first = child(batch_of(bytes, list), list, 0);
    if let Some(creation) = unsafe { wire_creation(spans.as_ptr(), spans.len(), first).as_ref() }
        && type_is(batch_of(bytes, creation), creation, b"text")
    {
        return first;
    }
    glyph_text(bytes, spans, first, depth + 1)
}

pub fn glyph(codepoints: &[u8], capacity: usize) -> Vec<u8> {
    let mut glyph = Vec::new();
    for part in codepoints.split(|byte| *byte == b'-') {
        if glyph.len() + 4 >= capacity {
            break;
        }
        let Some(point) = core::str::from_utf8(part).ok().and_then(|hex| u32::from_str_radix(hex, 16).ok()) else {
            break;
        };
        match point {
            0..0x80 => glyph.push(point as u8),
            0x80..0x800 => glyph.extend_from_slice(&[0xC0 | (point >> 6) as u8, 0x80 | (point & 0x3F) as u8]),
            0x800..0x10000 => glyph.extend_from_slice(&[
                0xE0 | (point >> 12) as u8,
                0x80 | ((point >> 6) & 0x3F) as u8,
                0x80 | (point & 0x3F) as u8,
            ]),
            _ => glyph.extend_from_slice(&[
                0xF0 | (point >> 18) as u8,
                0x80 | ((point >> 12) & 0x3F) as u8,
                0x80 | ((point >> 6) & 0x3F) as u8,
                0x80 | (point & 0x3F) as u8,
            ]),
        }
    }
    glyph
}

#[unsafe(export_name = "wireGlyphOf")]
pub unsafe extern "C" fn wire_glyph_of(codepoints: *const c_char, out: *mut c_char, capacity: usize) {
    if out.is_null() || capacity == 0 {
        return;
    }
    let points = if codepoints.is_null() {
        &[][..]
    } else {
        unsafe { CStr::from_ptr(codepoints) }.to_bytes()
    };
    let encoded = glyph(points, capacity);
    let length = encoded.len().min(capacity - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(encoded.as_ptr(), out.cast::<u8>(), length);
        *out.add(length) = 0;
    }
}

fn put_reaction_image(out: &mut Out, text: i32, glyph: &[u8], url: &[u8], size: f64) {
    let properties = properties::current();
    out.update(text, 1);
    out.put16(properties.spans);
    out.put_tag(Tag::Array);
    out.put32(1);
    out.put_tag(Tag::Map);
    out.put32(2);
    out.prop_string(properties.text, glyph);
    out.put16(properties.image);
    out.put_tag(Tag::Map);
    out.put32(2);
    out.prop_string(properties.uri, url);
    out.prop_number(properties.size, size);
}

#[unsafe(export_name = "wireReactionEmoji")]
pub unsafe extern "C" fn wire_reaction_emoji(
    bytes: *const u8,
    pointer: *const Span,
    count: usize,
    out: *mut Out,
    changed: *mut c_int,
    length: usize,
) {
    if resolver().is_none() {
        return;
    }
    let (Some(out), Some(changed)) = (unsafe { out.as_mut() }, unsafe { changed.as_mut() }) else {
        return;
    };
    let spans = spans_of(pointer, count);
    for span in spans.iter().filter(|span| span.op == Op::Create) {
        let Some(codepoints) = reaction_codepoints(batch_of(bytes, span), span) else {
            continue;
        };
        let text = glyph_text(bytes, spans, span.id, 0);
        if text == 0 {
            continue;
        }
        remember(&REACTIONS, text, (codepoints.to_vec(), REACTION_SIZE));
        let Some(url) = resolve(codepoints) else { continue };
        if *changed == 0 {
            out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
        }
        *changed = 1;
        put_reaction_image(out, text, &glyph(codepoints, GLYPH_CAPACITY), &url, REACTION_SIZE);
    }
    for span in spans.iter().filter(|span| span.op == Op::Create) {
        let Some((codepoints, size)) = lone_glyph(batch_of(bytes, span), span) else {
            continue;
        };
        remember(&REACTIONS, span.id, (codepoints.clone(), size));
        let Some((_, url)) = resolve_glyph(&codepoints) else { continue };
        if *changed == 0 {
            out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
        }
        *changed = 1;
        put_reaction_image(out, span.id, &glyph(&codepoints, GLYPH_CAPACITY), &url, size);
    }
}

fn is_emoji_scalar(point: u32) -> bool {
    matches!(point, 0x20E3 | 0x2190..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF)
}

fn is_emoji_joiner(character: char) -> bool {
    matches!(character, '\u{200D}' | '\u{FE0F}' | '\u{E0020}'..='\u{E007F}' | '0'..='9' | '#' | '*')
}

fn glyph_codepoints(text: &[u8]) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > LONE_GLYPH_MAX_BYTES {
        return None;
    }
    let text = core::str::from_utf8(text).ok()?;
    let mut emoji = false;
    let mut points = Vec::new();
    for character in text.chars() {
        let point = character as u32;
        if is_emoji_scalar(point) {
            emoji = true;
        } else if !is_emoji_joiner(character) {
            return None;
        }
        points.push(format!("{point:x}"));
    }
    emoji.then(|| points.join("-").into_bytes())
}

fn lone_glyph(bytes: &[u8], span: &Span) -> Option<TrackedGlyph> {
    let properties = properties::current();
    if !type_is(bytes, span, b"text") || find_string(bytes, span, properties.accessibility_id).is_some() {
        return None;
    }
    let size = number_property(bytes, span, properties.font_size)?;
    if size < LONE_GLYPH_MIN_SIZE {
        return None;
    }
    Some((glyph_codepoints(find_string(bytes, span, properties.text)?)?, size))
}

fn without_variation_selector(codepoints: &[u8]) -> Vec<u8> {
    let mut stripped = Vec::with_capacity(codepoints.len());
    let mut rest = codepoints;
    while !rest.is_empty() {
        if rest.starts_with(VARIATION_SELECTOR) {
            rest = &rest[VARIATION_SELECTOR.len()..];
            continue;
        }
        stripped.push(rest[0]);
        rest = &rest[1..];
    }
    stripped
}

fn resolve_glyph(codepoints: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if let Some(url) = resolve(codepoints) {
        return Some((codepoints.to_vec(), url));
    }
    let stripped = without_variation_selector(codepoints);
    if stripped == codepoints {
        return None;
    }
    resolve(&stripped).map(|url| (stripped, url))
}

fn put_plain_reaction(out: &mut Out, text: i32, glyph: &[u8]) {
    let properties = properties::current();
    out.update(text, 2);
    out.prop_unset(properties.spans);
    out.prop_string(properties.text, glyph);
}

fn replay_emoji_nodes(out: &mut Out) -> usize {
    let Ok(guard) = TRACKED.lock() else { return 0 };
    let mut updates = 0;
    for (id, tracked) in guard.iter().flatten() {
        out.update(*id, tracked.len() as u16);
        for (property, tag, value) in tracked {
            out.put16(*property);
            out.put8(*tag);
            let mut cursor = Cursor::new(value, 0);
            let mut replaced = false;
            copy_value(out, &mut cursor, *tag, *property, 0, &mut replaced);
        }
        updates += 1;
    }
    updates
}

fn replay_reactions(out: &mut Out) -> usize {
    let Ok(guard) = REACTIONS.lock() else { return 0 };
    let mut updates = 0;
    for (text, (codepoints, size)) in guard.iter().flatten() {
        let glyph = glyph(codepoints, GLYPH_CAPACITY);
        match resolve_glyph(codepoints) {
            Some((_, url)) => put_reaction_image(out, *text, &glyph, &url, *size),
            None => put_plain_reaction(out, *text, &glyph),
        }
        updates += 1;
    }
    updates
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_refresh_emoji(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    let mut out = Out::batch();
    let nodes = replay_emoji_nodes(&mut out);
    let reactions = replay_reactions(&mut out);
    let updates = nodes + reactions;
    if updates == 0 {
        out.discard();
        return 0;
    }
    if out.finish(buffer) { updates as c_int } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::{REACTIONS, TRACKED, forget, glyph_codepoints, replay_emoji_nodes, track_emoji_nodes, without_variation_selector};
    use crate::wire::format::{MAX_SPANS, Span, wire_scan};
    use crate::wire::out::Out;
    use crate::wire::properties;

    #[test]
    fn replays_tracked_emoji_with_their_original_codepoints() {
        let uri = properties::current().uri;
        let mut batch = Out::batch();
        batch.create(9_001, b"image", 1);
        batch.prop_string(uri, b"emoji://1f4af");
        let bytes = unsafe { core::slice::from_raw_parts(batch.bytes, batch.length) }.to_vec();
        batch.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        track_emoji_nodes(&bytes, &spans);
        let mut out = Out::batch();
        assert!(replay_emoji_nodes(&mut out) >= 1);
        let replayed = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        assert!(replayed.windows(13).any(|window| window == b"emoji://1f4af"));
        forget(&TRACKED, 9_001);
        forget(&REACTIONS, 9_001);
    }

    #[test]
    fn reads_codepoints_of_a_lone_emoji_glyph() {
        assert_eq!(glyph_codepoints("😀".as_bytes()).as_deref(), Some(&b"1f600"[..]));
        assert_eq!(glyph_codepoints("❤️".as_bytes()).as_deref(), Some(&b"2764-fe0f"[..]));
        assert_eq!(glyph_codepoints("1️⃣".as_bytes()).as_deref(), Some(&b"31-fe0f-20e3"[..]));
        assert_eq!(glyph_codepoints(b"hi"), None);
        assert_eq!(glyph_codepoints(b"12"), None);
        assert_eq!(glyph_codepoints("😀 ok".as_bytes()), None);
        assert_eq!(without_variation_selector(b"2764-fe0f"), b"2764".to_vec());
    }
}
