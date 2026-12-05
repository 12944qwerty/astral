use core::ffi::{c_char, c_int};

use astral_core::wire::children::{wire_discord_children, wire_expand_child_edits};
use astral_core::wire::emoji::{astral_wire_set_emoji_resolver, glyph, wire_emoji_batch};
use astral_core::wire::format::{MAX_SPANS, Span, wire_scan};
use astral_core::wire::out::Out;
use astral_core::wire::properties::current;
use astral_core::wire::view_tree;

unsafe extern "C" {
    fn free(pointer: *mut core::ffi::c_void);
}

unsafe extern "C" fn twemoji(codepoints: *const c_char, url: *mut c_char, capacity: usize) -> c_int {
    let points = unsafe { core::ffi::CStr::from_ptr(codepoints) }.to_bytes();
    let resolved = format!("https://emoji.example/{}.png\0", core::str::from_utf8(points).unwrap());
    if resolved.len() > capacity {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(resolved.as_ptr(), url.cast::<u8>(), resolved.len()) };
    1
}

fn bytes_of(out: Out) -> Vec<u8> {
    let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
    out.discard();
    bytes
}

fn scanned(bytes: &[u8]) -> (Vec<Span>, usize) {
    let mut spans = vec![Span::default(); MAX_SPANS];
    let mut count = 0;
    assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
    (spans, count)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[test]
fn encodes_codepoints_as_utf8() {
    assert_eq!(glyph(b"1f600", 64), "😀".as_bytes());
    assert_eq!(glyph(b"2764-fe0f", 64), "❤️".as_bytes());
    assert_eq!(glyph(b"41", 64), b"A");
    assert!(glyph(b"1f600-1f600-1f600", 6).len() <= 6);
}

#[test]
fn replaces_emoji_uris_with_resolved_images() {
    astral_wire_set_emoji_resolver(Some(twemoji));
    let mut out = Out::batch();
    out.put8(1);
    out.put(&81i32.to_le_bytes());
    out.put16(5);
    out.put(b"image");
    out.put16(1);
    out.prop_string(current().uri, b"emoji://1f600");
    let bytes = bytes_of(out);
    let (mut spans, mut count) = scanned(&bytes);
    let mut length = 0;
    let rewritten = unsafe { wire_emoji_batch(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count, &mut length) };
    assert!(!rewritten.is_null());
    let result = unsafe { core::slice::from_raw_parts(rewritten, length) }.to_vec();
    unsafe { free(rewritten.cast()) };
    assert!(contains(&result, b"https://emoji.example/1f600.png"));
    assert_eq!(count, 1);
}

#[test]
fn expands_child_edits_against_remembered_lists() {
    let mut out = Out::batch();
    out.put8(3);
    out.put(&91i32.to_le_bytes());
    out.put32(3);
    for id in [1i32, 2, 3] {
        out.put(&id.to_le_bytes());
    }
    out.put8(10);
    out.put(&91i32.to_le_bytes());
    out.put32(1);
    out.put32(1);
    out.put32(1);
    out.put32(1);
    out.put(&9i32.to_le_bytes());
    let bytes = bytes_of(out);
    let (mut spans, mut count) = scanned(&bytes);
    let mut length = 0;
    let rewritten = unsafe { wire_expand_child_edits(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count, &mut length) };
    assert!(!rewritten.is_null());
    unsafe { free(rewritten.cast()) };
    let mut children: *const i32 = core::ptr::null();
    let total = unsafe { wire_discord_children(91, &mut children) };
    assert_eq!(unsafe { core::slice::from_raw_parts(children, total as usize) }, &[1, 9, 3]);
}

fn note_batch(bytes: &[u8]) {
    let (mut spans, mut count) = scanned(bytes);
    let mut length = 0;
    let rewritten = unsafe { wire_expand_child_edits(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count, &mut length) };
    if !rewritten.is_null() {
        unsafe { free(rewritten.cast()) };
    }
}

#[test]
fn mirrors_the_view_tree_with_identifiers_labels_and_texts() {
    let properties = current();
    let mut out = Out::batch();
    out.create(501, b"view", 1);
    out.prop_string(properties.accessibility_id, b"composer-row");
    out.create(502, b"stack", 1);
    out.prop_string(properties.accessibility_label, b"Attach");
    out.create(503, b"text", 1);
    out.prop_string(properties.text, b"hello");
    out.put_children(501, &[502, 503]);
    note_batch(&bytes_of(out));
    let mut update = Out::batch();
    update.update(503, 1);
    update.prop_string(properties.text, b"hello again");
    note_batch(&bytes_of(update));

    let row = view_tree::node(501).expect("row");
    assert_eq!(row["type"], "view");
    assert_eq!(row["identifier"], "composer-row");
    assert_eq!(row["children"], serde_json::json!([502, 503]));
    let text = view_tree::node(503).expect("text");
    assert_eq!((text["parent"].as_i64(), text["text"].as_str()), (Some(501), Some("hello again")));
    let dumped = view_tree::dump(Some(501)).expect("dump");
    assert_eq!(dumped["children"][0]["label"], "Attach");

    let mut removal = Out::batch();
    removal.remove(&[501]);
    note_batch(&bytes_of(removal));
    assert!(view_tree::node(502).is_none());
    assert!(view_tree::node(501).is_none());
}
