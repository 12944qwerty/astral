use astral_core::app::changelog::items;
use serde_json::json;

#[test]
fn turns_release_notes_into_sheet_items() {
    let items =
        items("### Added\n\n- core: add `astral.ui.pick_date` (#410)\n- plain line\n\n### Fixed\n\n- **bold** fix\n\n3 internal changes.");
    assert_eq!(items[0], json!({"type": "heading", "text": "\u{2728}  ADDED", "color": "#23A55A"}));
    let first = &items[1]["items"];
    assert_eq!(first[0]["color"], "#23A55A");
    assert_eq!(first[1]["text"], "core: add astral.ui.pick_date");
    assert_eq!(first[1]["runs"][0], json!({"start": 11, "length": 19, "style": "code"}));
    assert_eq!(first[1]["runs"][1], json!({"start": 1, "length": 5, "style": "bold"}));
    assert_eq!(
        first[2],
        json!({"type": "pill", "label": "#410", "action": "open:https://github.com/astral-app/astral/pull/410"})
    );
    assert_eq!(items[2]["items"][1]["text"], "plain line");
    assert_eq!(items[2]["items"].as_array().unwrap().len(), 2);
    assert_eq!(items[3]["type"], "spacer");
    assert_eq!(items[4]["text"], "\u{1F41B}  FIXED");
    assert_eq!(items[5]["items"][1]["runs"], json!([{"start": 1, "length": 4, "style": "bold"}]));
    assert_eq!(
        items[6],
        json!({"type": "text", "text": "3 internal changes.", "runs": [], "color": "muted"})
    );
}
