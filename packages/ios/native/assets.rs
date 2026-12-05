use astral_core::render::image_assets;

use crate::text::{AstralOwned, AstralText};

#[repr(C)]
pub struct AstralAssetImage {
    pub png: AstralOwned,
    pub keeps_colors: bool,
}

#[repr(C)]
pub struct AstralRegisteredIcon {
    pub uri: AstralOwned,
    pub changed: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_asset_image(
    name: AstralText,
    pixels: u32,
    dark: bool,
) -> AstralAssetImage {
    let image = image_assets::assets_directory()
        .and_then(|assets| image_assets::image(&name.text(), &assets, pixels, dark));
    match image {
        Some(image) => AstralAssetImage {
            png: AstralOwned::new(image.png),
            keeps_colors: image.keeps_colors,
        },
        None => AstralAssetImage {
            png: AstralOwned::NONE,
            keeps_colors: false,
        },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_register_icon_svg(
    name: AstralText,
    svg: AstralText,
) -> AstralRegisteredIcon {
    let (uri, changed) = image_assets::register_svg(&name.text(), &svg.text());
    AstralRegisteredIcon {
        uri: AstralOwned::text(uri),
        changed,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_catalog_name(relative: AstralText) -> AstralOwned {
    AstralOwned::text(image_assets::catalog_name(&relative.text()))
}
