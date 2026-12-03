use astral_core::app::changelog::items;
use serde_json::json;

#[test]
fn turns_release_notes_into_sheet_items() {
    let items =
        items("### Added\n\n- core: add `astral.ui.pick_date` (#410)\n- plain line\n\n### Fixed\n\n- **bold** fix\n\n3 internal changes.");
    assert_eq!(items[0], json!({"type": "heading", "text": "ADDED"}));
    assert_eq!(
        items[1],
        json!({
            "type": "text",
            "text": "\u{2022} core: add astral.ui.pick_date (#410)",
            "runs": [
                {"start": 15, "length": 19, "style": "code"},
                {"start": 5, "length": 5, "style": "bold"}
            ]
        })
    );
    assert_eq!(items[2]["text"], "\u{2022} plain line");
    assert_eq!(items[3], json!({"type": "spacer", "size": 8}));
    assert_eq!(items[4]["text"], "FIXED");
    assert_eq!(items[5]["runs"], json!([{"start": 5, "length": 4, "style": "bold"}]));
    assert_eq!(items[6], json!({"type": "text", "text": "3 internal changes.", "runs": []}));
}
