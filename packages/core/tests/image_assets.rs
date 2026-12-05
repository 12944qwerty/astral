use astral_core::render::image_assets::{self, AssetName, Tint};

#[test]
fn classifies_tinted_own_and_foreign_names() {
    assert_eq!(
        image_assets::classify("astral_tinted_ff8800_star"),
        AssetName::Tinted {
            tint: Tint::Rgb([0xff, 0x88, 0x00]),
            file: "star"
        }
    );
    assert_eq!(
        image_assets::classify("astral_tinted_label_star"),
        AssetName::Tinted {
            tint: Tint::Label,
            file: "star"
        }
    );
    assert_eq!(image_assets::classify("astral_logo"), AssetName::Own { file: "logo" });
    assert_eq!(image_assets::classify("astral_tinted_zz_star"), AssetName::Foreign);
    assert_eq!(image_assets::classify("astral_../x"), AssetName::Foreign);
    assert_eq!(image_assets::classify("ic_home"), AssetName::Foreign);
}

#[test]
fn strips_the_generation_marker() {
    assert_eq!(image_assets::without_generation("astral_logo#3"), "astral_logo");
    assert_eq!(image_assets::without_generation("astral_logo"), "astral_logo");
}

#[test]
fn registering_reports_changes_only() {
    assert_eq!(
        image_assets::register_svg("test_icon", "<svg/>"),
        ("res://astral_test_icon".to_owned(), true)
    );
    assert!(!image_assets::register_svg("test_icon", "<svg/>").1);
    assert!(image_assets::register_svg("test_icon", "<svg></svg>").1);
}

#[test]
fn tints_every_painted_pixel() {
    let directory = std::env::temp_dir().join(format!("astral-assets-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("dot.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#00ff00"/></svg>"##,
    )
    .unwrap();
    let image = image_assets::image("astral_tinted_ff0000_dot", &directory, 4, true).unwrap();
    let decoded = resvg::tiny_skia::Pixmap::decode_png(&image.png).unwrap();
    assert!(
        decoded
            .pixels()
            .iter()
            .all(|pixel| (pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()) == (255, 0, 0, 255))
    );
    assert!(image.keeps_colors);
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn names_shared_images_like_the_asset_catalog() {
    assert!(image_assets::catalog_name("images/a.png").starts_with("metro_"));
    assert_eq!(image_assets::catalog_name("images/a.png").len(), 6 + 64);
}
