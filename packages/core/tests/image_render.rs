use astral_core::render::image::render;
use serde_json::json;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn width_of(png: &[u8]) -> u32 {
    u32::from_be_bytes(png[16..20].try_into().unwrap())
}

#[test]
fn renders_shapes_and_text_at_scale() {
    let spec = json!({
        "width": 120, "height": 40, "scale": 2, "background": 0xFF10_1010_u32,
        "items": [
            {"type": "rect", "x": 4, "y": 4, "w": 60, "h": 20, "radius": 10, "color": 0xFF58_65F2_u32, "border": 0xFFFF_FFFF_u32},
            {"type": "circle", "x": 100, "y": 20, "r": 6},
            {"type": "text", "x": 4, "y": 4, "text": "astral 你好", "width": 60, "weight": "bold", "align": "center"},
            {"type": "text", "x": 4, "y": 24, "text": "a very long line that truncates", "width": 40, "mono": true},
        ],
    });
    let png = render(&spec).expect("png");
    assert_eq!(&png[..8], PNG_SIGNATURE);
    assert_eq!(width_of(&png), 240);
    assert!(render(&json!({"width": 10})).is_none());
}

#[test]
fn measures_text_wider_as_it_grows() {
    use astral_core::lua::enums::FontWeight;
    use astral_core::render::image::measure;
    let short = measure("astral", 11.0, FontWeight::Regular, false);
    assert!(short > 0.0);
    assert!(measure("astral astral", 11.0, FontWeight::Regular, false) > short);
    assert!(measure("astral", 11.0, FontWeight::Bold, false) >= short);
}
