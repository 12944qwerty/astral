use astral_core::app::inspector::{mask_headers, mask_url, preview};
use serde_json::json;

#[test]
fn credentials_are_masked_in_headers_queries_and_bodies() {
    let headers = mask_headers(&[
        ("Authorization".into(), "secret".into()),
        ("Content-Type".into(), "application/json".into()),
    ]);
    assert_eq!(headers, json!([["Authorization", "•••"], ["Content-Type", "application/json"]]));
    assert_eq!(
        mask_url("https://discord.com/api/v9/x?token=abc&limit=50"),
        "https://discord.com/api/v9/x?token=•••&limit=50"
    );
    let body =
        preview(br#"{"login":"me","email":"a@b.c","password":"hunter2","user":{"id":"1","access_token":"t"},"items":[{"code":"x"}]}"#);
    assert_eq!(
        body,
        json!({"login":"me","email":"•••","password":"•••","user":{"id":"1","access_token":"•••"},"items":[{"code":"•••"}]})
    );
}

#[test]
fn large_and_binary_bodies_are_summarised() {
    assert_eq!(preview(&[0xff, 0xfe, 0x00]), json!("3 bytes of binary data"));
    let long = "é".repeat(5000);
    let shown = preview(long.as_bytes());
    assert!(shown.as_str().unwrap().ends_with('…') && shown.as_str().unwrap().len() < 4200);
    assert!(preview(b"").is_null());
}

#[test]
fn the_network_page_toggles_recording_and_lists_nothing_at_first() {
    use astral_core::app::inspector::recording;
    use astral_core::settings::pages::{action, model};
    let page = model("network").to_string();
    assert!(page.contains("network-record"));
    assert!(page.contains("network-empty"));
    let was = recording();
    assert_eq!(action("network", "switch.network-record", std::sync::Arc::new(|| {})), None);
    assert_eq!(recording(), !was);
    assert_eq!(action("general", "network", std::sync::Arc::new(|| {})), Some("network".into()));
}
