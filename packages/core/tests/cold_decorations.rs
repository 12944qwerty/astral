use std::sync::atomic::{AtomicBool, Ordering};

use astral_core::lua::host::hooks;
use astral_core::wire::decorate::{AstralDecorationContext, AstralTag, astral_wire_refresh_author_tags, astral_wire_set_decorator};
use astral_core::wire::out::{AstralWireBuffer, Out};
use astral_core::wire::properties::current;
use astral_core::wire::rewrite::{astral_settings_rewrite, astral_wire_buffer_free};

static BUSY: AtomicBool = AtomicBool::new(true);

unsafe extern "C" fn owner(_context: *const AstralDecorationContext, tags: *mut AstralTag, capacity: usize) -> usize {
    assert!(capacity > 0);
    if BUSY.swap(false, Ordering::Relaxed) {
        return hooks::busy(0);
    }
    let tag = unsafe { &mut *tags };
    hooks::write_text(&mut tag.text, "OWNER");
    tag.background = 0xffed_4245;
    tag.foreground = 0xffff_ffff;
    1
}

fn create(out: &mut Out, node: i32, kind: &[u8], identifier: Option<&[u8]>) {
    out.create(node, kind, u16::from(identifier.is_some()));
    if let Some(identifier) = identifier {
        out.prop_string(current().accessibility_id, identifier);
    }
}

#[test]
fn retry_adds_tags_when_first_draw_cannot_lock_the_plugin_host() {
    astral_wire_set_decorator(Some(owner));
    let mut input = Out::batch();
    create(&mut input, 701, b"view", None);
    create(&mut input, 702, b"text", Some(b"message.author:100000000000000003"));
    input.put_children(701, &[702]);
    let mut output = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    assert_eq!(unsafe { astral_settings_rewrite(input.bytes, input.length, &mut output) }, 0);
    input.discard();
    assert_eq!(unsafe { astral_wire_refresh_author_tags(&mut output) }, 1);
    let bytes = unsafe { core::slice::from_raw_parts(output.bytes, output.length) };
    assert!(bytes.windows(5).any(|window| window == b"OWNER"));
    unsafe { astral_wire_buffer_free(&mut output) };
    astral_wire_set_decorator(None);
}
