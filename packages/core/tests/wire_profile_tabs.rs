use core::ffi::c_int;

use astral_core::wire::format::{MAX_SPANS, Span, wire_scan};
use astral_core::wire::out::{AstralWireBuffer, Out};
use astral_core::wire::profile_tabs::{
    Registered, astral_wire_refresh_profile_tabs, native_pressed, press, set_registered, wire_profile_tabs,
};
use astral_core::wire::properties::current;

const ROW: i32 = 10;
const TAB: i32 = 11;
const TEXT: i32 = 12;
const INDICATOR: i32 = 13;
const PAGES_PARENT: i32 = 20;
const PAGES: i32 = 21;

fn bytes_of(out: Out) -> Vec<u8> {
    let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
    out.discard();
    bytes
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

fn profile_batch() -> Vec<u8> {
    let properties = current();
    let mut out = Out::batch();
    out.create(ROW, b"view", 0);
    out.create(TAB, b"view", 3);
    out.prop_string(properties.role, b"tab");
    out.prop_string(properties.accessibility_label, b"Main");
    out.prop_bool(properties.accessibility_selected, true);
    out.create(TEXT, b"text", 2);
    out.prop_string(properties.text, b"Main");
    out.prop_long(properties.color, 0xFFFB_FBFB);
    out.create(INDICATOR, b"stack", 0);
    out.create(PAGES_PARENT, b"view", 0);
    out.create(PAGES, b"hscroll", 1);
    out.prop_string(properties.accessibility_id, b"profile-tab-pages");
    out.put_children(TAB, &[TEXT]);
    out.put_children(ROW, &[TAB, INDICATOR]);
    out.put_children(PAGES_PARENT, &[PAGES]);
    bytes_of(out)
}

fn rewritten(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut spans = vec![Span::default(); MAX_SPANS];
    let mut count = 0;
    assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
    let mut out = Out::default();
    let mut changed: c_int = 0;
    unsafe { wire_profile_tabs(bytes.as_ptr(), spans.as_ptr(), count, &mut out, &mut changed, bytes.len()) };
    let result = (changed != 0).then(|| unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec());
    out.discard();
    result
}

fn refreshed() -> Option<Vec<u8>> {
    let mut buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    if unsafe { astral_wire_refresh_profile_tabs(&mut buffer) } == 0 {
        return None;
    }
    let bytes = unsafe { core::slice::from_raw_parts(buffer.bytes, buffer.length) }.to_vec();
    unsafe { astral_core::wire::rewrite::astral_wire_buffer_free(&mut buffer) };
    Some(bytes)
}

#[test]
fn adds_a_registered_tab_and_swaps_the_pages_when_it_is_pressed() {
    set_registered(vec![Registered {
        identifier: 900,
        label: "Demo".into(),
    }]);
    let _ = refreshed();
    let output = rewritten(&profile_batch()).expect("the profile batch gains a tab");
    assert!(contains(&output, b"astral.profile-tab.900"));
    assert!(contains(&output, b"Demo"));
    assert!(refreshed().is_none());
    assert!(!press("astral.profile-tab.901"));
    assert!(press("astral.profile-tab.900"));
    let selected = refreshed().expect("selecting the tab redraws the profile");
    assert!(contains(&selected, &PAGES.to_le_bytes()));
    assert!(native_pressed(TAB));
    assert!(refreshed().is_some());
    assert!(!native_pressed(TAB));
}
