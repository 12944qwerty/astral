use astral_core::wire::host_send::{HostValue, encode_call};
use astral_core::wire::media_save::with_text_field;

fn save_frame(url: &str) -> Vec<u8> {
    let arguments = HostValue::Fields(vec![
        (394, HostValue::Text("discord-media.png".into())),
        (417, HostValue::Int(3)),
        (422, HostValue::Text(url.into())),
        (428, HostValue::Text("image/png".into())),
    ]);
    encode_call(40, 154, &arguments, &[])
}

#[test]
fn replaces_one_text_field_and_keeps_the_rest() {
    let original = save_frame("https://cdn.discordapp.com/stickers/1.png");
    let rewritten = with_text_field(&original, 422, "https://cdn.discordapp.com/embed/avatars/1.gif").unwrap();
    assert_eq!(rewritten, save_frame("https://cdn.discordapp.com/embed/avatars/1.gif"));
}

#[test]
fn refuses_a_field_that_is_missing() {
    assert!(with_text_field(&save_frame("https://a.png"), 999, "x").is_none());
}
