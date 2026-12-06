use core::ffi::{c_char, c_int};
use core::ptr::null;

use astral_core::wire::abi::AstralLabelContext;
use astral_core::wire::decorate::{AstralDecorationContext, AstralTag, astral_wire_set_decorator};
use astral_core::wire::labels::astral_wire_set_relabeler;
use astral_core::wire::pages::{AstralRowSpec, astral_wire_set_category};
use astral_core::wire::theme::{astral_wire_set_palette, astral_wire_set_scales};

unsafe extern "C" fn moderator_tag(_context: *const AstralDecorationContext, tags: *mut AstralTag, capacity: usize) -> usize {
    if capacity == 0 {
        return 0;
    }
    let tag = unsafe { &mut *tags };
    *tag = unsafe { core::mem::zeroed() };
    for (slot, byte) in tag.text.iter_mut().zip(b"MOD\0") {
        *slot = *byte as c_char;
    }
    tag.background = 0xFF4E_7FFF;
    tag.foreground = 0xFFFF_FFFF;
    1
}

unsafe extern "C" fn user_label(
    _context: *const AstralLabelContext,
    text: *const c_char,
    length: usize,
    out: *mut c_char,
    capacity: usize,
) -> c_int {
    let text = unsafe { core::slice::from_raw_parts(text.cast::<u8>(), length) };
    let label = [text, b" (@user)"].concat();
    if label.len() >= capacity {
        return 0;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(label.as_ptr(), out.cast::<u8>(), label.len());
        *out.add(label.len()) = 0;
    }
    c_int::try_from(label.len()).unwrap_or(0)
}

fn row(key: &core::ffi::CStr, title: &core::ffi::CStr, icon: Option<&core::ffi::CStr>) -> AstralRowSpec {
    AstralRowSpec {
        key: key.as_ptr(),
        title: title.as_ptr(),
        icon: icon.map_or(null(), core::ffi::CStr::as_ptr),
        ..unsafe { core::mem::zeroed() }
    }
}

pub fn set_up_rewriter() {
    let rows = [
        row(c"general", c"astral", Some(c"res://astral_logo")),
        row(c"plugins", c"Plugins", None),
    ];
    let from = [0xFF00_0000u32, 0xFFFF_FFFF];
    let to = [0xFF10_1020u32, 0xFFEE_EEFF];
    unsafe {
        astral_wire_set_category(c"astral".as_ptr(), rows.as_ptr(), rows.len());
        astral_wire_set_palette(from.as_ptr(), to.as_ptr(), from.len());
    }
    astral_wire_set_decorator(Some(moderator_tag));
    astral_wire_set_relabeler(Some(user_label));
    astral_wire_set_scales(1.1, 1.05);
}
