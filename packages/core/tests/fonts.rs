use std::collections::BTreeMap;

use astral_core::app::fonts::{Face, faces_of, pick, requested_style};
use serde_json::json;

fn face(name: &str) -> Face {
    Face {
        name: name.to_owned(),
        file: String::new(),
    }
}

#[test]
fn ios_names_and_android_asset_paths_resolve_to_the_same_style() {
    assert_eq!(requested_style("ggsans-SemiboldItalic"), Some("SemiboldItalic"));
    assert_eq!(requested_style("fonts/ggsans-SemiboldItalic.ttf"), Some("SemiboldItalic"));
    assert_eq!(requested_style("Helvetica-Bold"), None);
}

#[test]
fn a_missing_weight_falls_back_to_the_normal_face() {
    let faces = BTreeMap::from([("normal".to_owned(), face("Pack-Regular")), ("bold".to_owned(), face("Pack-Bold"))]);
    let bold = pick(&faces, "ggsans-BoldItalic").unwrap();
    assert_eq!((bold.face.name.as_str(), bold.weight, bold.italic), ("Pack-Bold", 700, true));
    let semibold = pick(&faces, "fonts/ggsans-Semibold.ttf").unwrap();
    assert_eq!(
        (semibold.face.name.as_str(), semibold.weight, semibold.italic),
        ("Pack-Regular", 600, false)
    );
    assert!(pick(&BTreeMap::new(), "ggsans-Medium").is_none());
}

#[test]
fn faces_without_a_file_keep_their_system_font_name() {
    let faces = faces_of(&json!({ "id": "pack", "faces": { "normal": { "name": "Avenir-Book" }, "bold": { "file": "/missing.ttf" } } }));
    assert_eq!(faces["normal"], face("Avenir-Book"));
    assert_eq!(faces["bold"].file, "/missing.ttf");
}
