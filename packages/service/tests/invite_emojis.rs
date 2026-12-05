use astral_service::invite_emojis::{base64, markup};

#[test]
fn base64_matches_the_standard_alphabet_with_padding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

#[test]
fn emoji_markup_names_the_application_emoji() {
    assert_eq!(markup("astral_online", "123"), "<:astral_online:123>");
}
