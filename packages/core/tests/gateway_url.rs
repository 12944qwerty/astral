use astral_core::network::gateway_url::{is_compression_parameter, without_compression};

#[test]
fn strips_the_compression_parameter_and_keeps_the_rest() {
    assert_eq!(
        without_compression("wss://gateway.discord.gg/?encoding=json&v=9&compress=zstd-stream#x").as_deref(),
        Some("wss://gateway.discord.gg/?encoding=json&v=9#x")
    );
    assert_eq!(
        without_compression("wss://gateway.discord.gg/?%43ompress=zlib-stream").as_deref(),
        Some("wss://gateway.discord.gg/")
    );
}

#[test]
fn leaves_addresses_without_compression_alone() {
    assert_eq!(without_compression("wss://gateway.discord.gg/?v=9&encoding=json"), None);
    assert_eq!(without_compression("wss://gateway.discord.gg/"), None);
    assert!(is_compression_parameter("COMPRESS"));
    assert!(!is_compression_parameter("compressed"));
}
