use astral_core::wire::host_names;
use astral_core::wire::host_send::{HostValue, encode_call};
use astral_core::wire::playback::{Change, transition};

fn install_names() {
    host_names::install(
        [
            ("Voice", 61),
            ("Voice.playStart", 260),
            ("Voice.playPause", 258),
            ("Voice.playStop", 261),
            ("Voice.clearNowPlaying", 247),
            ("id", 417),
            ("title", 476),
            ("source", 579),
        ]
        .map(|(name, number)| (name.to_owned(), number)),
    );
}

fn call(method: u16, arguments: &HostValue) -> Vec<u8> {
    encode_call(61, method, arguments, &[])
}

fn start(id: &str) -> Vec<u8> {
    call(
        260,
        &HostValue::Fields(vec![
            (417, HostValue::Text(id.to_owned())),
            (476, HostValue::Text("Voice Message".to_owned())),
            (579, HostValue::Text(format!("https://cdn.discordapp.com/attachments/1/{id}/a.ogg"))),
        ]),
    )
}

#[test]
fn voice_calls_become_playback_changes() {
    install_names();
    let (change, playback) = transition(&start("2")).expect("start");
    assert_eq!(change, Change::Start);
    assert_eq!(playback.id, "2");
    assert!(playback.url.ends_with("/2/a.ogg"));
    assert!(transition(&start("2")).is_none());
    assert_eq!(
        transition(&call(258, &HostValue::Null)).map(|(change, _)| change),
        Some(Change::Pause)
    );
    let (change, finished) = transition(&call(247, &HostValue::Null)).expect("finish");
    assert_eq!(change, Change::Finish);
    assert_eq!(finished.id, "2");
    assert!(transition(&call(247, &HostValue::Null)).is_none());
    transition(&start("3"));
    assert_eq!(
        transition(&call(261, &HostValue::Null)).map(|(change, _)| change),
        Some(Change::Stop)
    );
    assert!(transition(&call(247, &HostValue::Null)).is_none());
    assert!(transition(&encode_call(13, 96, &HostValue::Null, &[])).is_none());
}
