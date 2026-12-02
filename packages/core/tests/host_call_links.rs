use std::sync::Mutex;

use astral_core::wire::host_calls::{astral_host_calls_set_link_handler, claimed};
use astral_core::wire::out::Out;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "C" fn claim_spotify(url: *const u8, length: usize) -> core::ffi::c_int {
    let url = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(url, length) }).into_owned();
    let wanted = url.starts_with("https://open.spotify.com/");
    SEEN.lock().unwrap().push(url);
    core::ffi::c_int::from(wanted)
}

fn frame(module: u16, method: u32, url: &str) -> Vec<u8> {
    let mut arguments = Out::default();
    arguments.put8(8);
    arguments.put32(2);
    arguments.put16(1);
    arguments.put8(3);
    arguments.put32(7);
    arguments.put16(2);
    arguments.put8(6);
    arguments.put_string(url.as_bytes());
    let arguments = unsafe { core::slice::from_raw_parts(arguments.bytes, arguments.length) }.to_vec();
    let mut frame = vec![1u8, 0];
    frame.extend_from_slice(&module.to_le_bytes());
    frame.extend_from_slice(&method.to_le_bytes());
    frame.extend_from_slice(&9u32.to_le_bytes());
    frame.extend_from_slice(&(arguments.len() as u32).to_le_bytes());
    frame.extend_from_slice(&arguments);
    frame
}

#[test]
fn link_opening_host_calls_ask_plugins_first() {
    astral_host_calls_set_link_handler(Some(claim_spotify));
    assert!(claimed(&frame(13, 96, "https://open.spotify.com/track/1")));
    assert!(claimed(&frame(37, 150, "https://open.spotify.com/album/2")));
    assert!(!claimed(&frame(13, 96, "https://example.com/")));
    assert!(!claimed(&frame(22, 382, "https://open.spotify.com/track/1")));
    let seen = SEEN.lock().unwrap();
    assert_eq!(seen.len(), 3);
    astral_host_calls_set_link_handler(None);
}
