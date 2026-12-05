use crate::text::{AstralOwned, AstralText};

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_cached_image(url: AstralText) -> AstralOwned {
    let url = String::from_utf8_lossy(url.bytes());
    astral_core::support::image_cache::read(&url).map_or(AstralOwned::NONE, AstralOwned::new)
}
