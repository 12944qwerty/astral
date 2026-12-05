use astral_core::wire::host_names;
use astral_core::wire::host_send::{self, HostValue};

#[test]
fn encodes_a_call_frame_like_phoenix_guest() {
    let frame = host_send::encode_call(
        40,
        154,
        &HostValue::Fields(vec![(7, HostValue::Text("hi".into())), (9, HostValue::Bool(true))]),
        &[],
    );
    assert_eq!(&frame[..12], &[1, 0, 40, 0, 154, 0, 0, 0, 0, 0, 0, 0]);
    let arguments_length = u32::from_le_bytes(frame[12..16].try_into().unwrap()) as usize;
    assert_eq!(arguments_length, frame.len() - 16);
    assert_eq!(&frame[16..21], &[8, 2, 0, 0, 0]);
    assert_eq!(&frame[21..23], &7u16.to_le_bytes());
    assert_eq!(&frame[23..30], &[6, 2, 0, 0, 0, b'h', b'i']);
    assert_eq!(&frame[30..], &[9, 0, 2]);
}

#[test]
fn resolves_names_and_drops_conflicts() {
    let count = host_names::install(vec![
        ("Clipboard".to_owned(), 12),
        ("Clipboard.setString".to_owned(), 70),
        ("text".to_owned(), 5),
        ("doubled".to_owned(), 1),
        ("doubled".to_owned(), 2),
        ("same".to_owned(), 3),
        ("same".to_owned(), 3),
    ]);
    assert_eq!(count, 4);
    assert_eq!(host_names::number("doubled"), None);
    assert_eq!(host_names::number("same"), Some(3));
    let frame = host_send::frame("Clipboard.setString", vec![("text".into(), HostValue::Text("x".into()))]).unwrap();
    assert_eq!(&frame[..6], &[1, 0, 12, 0, 70, 0]);
    assert!(
        host_send::frame("Clipboard.nothing", Vec::new())
            .unwrap_err()
            .contains("Clipboard.nothing")
    );
    assert!(
        host_send::call_json("Clipboard.setString", &serde_json::Value::Null, b"x")
            .unwrap_err()
            .contains("bridge")
    );
}

#[test]
fn reads_host_names_from_a_phoenix_binary() {
    let Some(path) = std::env::var_os("ASTRAL_PHOENIX_BINARY") else {
        return;
    };
    let image = std::fs::read(path).unwrap();
    let view = astral_core::diagnostics::locate::AstralImageView {
        image: image.as_ptr(),
        length: image.len(),
        slide: 0,
        file: 1,
    };
    let names = astral_core::diagnostics::locate::host_names(&view);
    let find = |wanted: &str| names.iter().find(|(name, _)| name == wanted).map(|(_, number)| *number);
    println!("{} entries", names.len());
    for wanted in [
        "Media",
        "Media.save",
        "Images.crop",
        "Diagnostics",
        "Diagnostics.setFpsMonitor",
        "Linking",
        "Linking.openURL",
        "Clipboard",
        "Clipboard.setString",
        "text",
        "url",
    ] {
        println!("{wanted} {:?}", find(wanted));
    }
    assert_eq!(find("Media.save"), Some(154));
    let vtable = astral_core::diagnostics::locate::host_vtable(&view).expect("host vtable");
    println!("host vtable {vtable:#x}");
}
