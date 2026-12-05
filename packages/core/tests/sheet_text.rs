use astral_core::app::sheet_text::resolve_rich_text;
use serde_json::json;

#[test]
fn turns_byte_runs_into_utf16_ranges_without_markers() {
    let mut spec = json!({
        "items": [{
            "type": "text",
            "text": "**bold** é😀 `x`",
            "runs": [
                { "style": "marker", "start": 1, "length": 2 },
                { "style": "bold", "start": 3, "length": 4 },
                { "style": "marker", "start": 7, "length": 2 },
                { "style": "marker", "start": 17, "length": 1 },
                { "style": "code", "start": 18, "length": 1 },
                { "style": "marker", "start": 19, "length": 1 },
                { "style": "italic", "start": 10, "length": 6 }
            ]
        }]
    });
    resolve_rich_text(&mut spec);
    let item = &spec["items"][0];
    assert_eq!(item["text"], "bold é😀 x");
    assert_eq!(
        item["runs"],
        json!([
            { "style": "bold", "from": 0, "to": 4 },
            { "style": "code", "from": 9, "to": 10 },
            { "style": "italic", "from": 5, "to": 8 }
        ])
    );
}

#[test]
fn drops_runs_that_split_a_character_or_overrun_the_text() {
    let mut spec = json!({ "text": "é", "runs": [
        { "style": "bold", "start": 2, "length": 1 },
        { "style": "bold", "start": 1, "length": 9 },
        { "style": "image", "start": 1, "length": 2, "image": "https://cdn/x.png" }
    ]});
    resolve_rich_text(&mut spec);
    assert_eq!(
        spec["runs"],
        json!([{ "style": "image", "image": "https://cdn/x.png", "from": 0, "to": 1 }])
    );
}

#[test]
fn leaves_resolved_runs_alone() {
    let mut spec = json!({ "text": "**a**", "runs": [{ "style": "marker", "start": 1, "length": 2 }, { "style": "bold", "start": 3, "length": 1 }, { "style": "marker", "start": 4, "length": 2 }] });
    resolve_rich_text(&mut spec);
    let once = spec.clone();
    resolve_rich_text(&mut spec);
    assert_eq!(spec, once);
    assert_eq!(spec["text"], "a");
}
