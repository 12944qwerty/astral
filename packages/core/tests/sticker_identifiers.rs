use astral_core::wire::identifiers::sticker_of_url;

#[test]
fn sticker_urls_name_their_sticker() {
    assert_eq!(
        sticker_of_url(b"https://cdn.discordapp.com/stickers/749054660769218631.json"),
        Some(749_054_660_769_218_631)
    );
    assert_eq!(sticker_of_url(b"https://media.discordapp.net/stickers/42.png?size=160"), Some(42));
    assert_eq!(sticker_of_url(b"https://cdn.discordapp.com/emojis/42.png"), None);
    assert_eq!(sticker_of_url(b"https://cdn.discordapp.com/stickers/.png"), None);
}
