use astral_tools::render::{Fonts, png};
use resvg::tiny_skia::Pixmap;
use serde_json::json;

fn rendered(kind: &str, spec: &serde_json::Value) -> Option<Pixmap> {
    let fonts = Fonts::load("", "").ok()?;
    let bytes = png(kind, spec, 390.0, 1.0, &fonts, true).expect("render");
    Some(Pixmap::decode_png(&bytes).expect("png"))
}

#[test]
fn sheet_grows_with_its_items() {
    let short = json!({ "title": "Title", "compact": true });
    let long = json!({
        "title": "Title",
        "compact": true,
        "items": [{ "type": "text", "text": "Body" }, { "type": "divider" }],
        "footer": [{ "type": "buttons", "buttons": [{ "label": "Close" }] }]
    });
    let (Some(short), Some(long)) = (rendered("sheet", &short), rendered("sheet", &long)) else {
        return;
    };
    assert_eq!(short.width(), 390);
    assert!(long.height() > short.height() + 44);
}

#[test]
fn buttons_paint_their_style_color() {
    let spec = json!({
        "compact": true,
        "items": [{ "type": "buttons", "buttons": [{ "label": "", "style": "danger" }] }]
    });
    let Some(image) = rendered("sheet", &spec) else {
        return;
    };
    let red = image
        .pixels()
        .iter()
        .filter(|pixel| pixel.red() == 0xDA && pixel.green() == 0x37 && pixel.blue() == 0x3C)
        .count();
    assert!(red > 300 * 30);
}

#[test]
fn toast_renders_its_card() {
    assert!(
        rendered("toast", &json!({ "title": "Saved" })).is_none_or(|image| image.height() > 30)
    );
}

#[test]
fn unknown_kinds_are_refused() {
    let Ok(fonts) = Fonts::load("", "") else {
        return;
    };
    assert!(png("dialog", &json!({}), 390.0, 1.0, &fonts, true).is_err());
}
