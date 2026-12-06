use std::sync::Once;

use astral_core::wire::out::AstralWireBuffer;
use astral_core::wire::rewrite::{astral_settings_rewrite, astral_wire_buffer_free};

#[allow(dead_code)]
#[path = "../tests/support/batch.rs"]
mod batch;
#[path = "../tests/support/rewriter_setup.rs"]
mod rewriter_setup;

use batch::Batch;

fn main() {
    divan::main();
}

fn rewrite(bytes: &[u8]) {
    let mut buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    if unsafe { astral_settings_rewrite(bytes.as_ptr(), bytes.len(), &mut buffer) } != 0 {
        unsafe { astral_wire_buffer_free(&mut buffer) };
    }
}

fn themed() {
    static SET_UP: Once = Once::new();
    SET_UP.call_once(rewriter_setup::set_up_rewriter);
}

#[divan::bench]
fn overview_themed(bencher: divan::Bencher) {
    themed();
    let batch = Batch::overview();
    bencher
        .counter(divan::counter::BytesCount::new(batch.0.len()))
        .bench(|| rewrite(divan::black_box(&batch.0)));
}

#[divan::bench(args = [8, 300])]
fn chat_rows(bencher: divan::Bencher, rows: i32) {
    themed();
    let batch = Batch::chat(rows);
    bencher
        .counter(divan::counter::BytesCount::new(batch.0.len()))
        .bench(|| rewrite(divan::black_box(&batch.0)));
}
