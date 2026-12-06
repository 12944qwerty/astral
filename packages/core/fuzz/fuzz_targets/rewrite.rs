#![no_main]

use astral_core::wire::out::AstralWireBuffer;
use astral_core::wire::rewrite::{astral_settings_rewrite, astral_wire_buffer_free};
use libfuzzer_sys::fuzz_target;

#[path = "../../tests/support/rewriter_setup.rs"]
mod rewriter_setup;

fn set_up_once() {
    static SET_UP: std::sync::Once = std::sync::Once::new();
    SET_UP.call_once(rewriter_setup::set_up_rewriter);
}

fuzz_target!(|data: &[u8]| {
    set_up_once();
    let mut buffer = AstralWireBuffer { bytes: core::ptr::null_mut(), length: 0 };
    if unsafe { astral_settings_rewrite(data.as_ptr(), data.len(), &mut buffer) } != 0 {
        unsafe { astral_wire_buffer_free(&mut buffer) };
    }
});
