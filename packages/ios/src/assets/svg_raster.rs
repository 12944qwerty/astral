use objc2::rc::Retained;
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSData, NSString};
use objc2_ui_kit::{UIImage, UIImageRenderingMode};

use crate::runtime::bridging::{returned, text};

const RENDER_SCALE: CGFloat = 3.0;

pub fn render(
    svg: &NSString,
    points: CGFloat,
    mode: UIImageRenderingMode,
) -> Option<Retained<UIImage>> {
    let source = text(svg);
    if source.is_empty() || points <= 0.0 {
        return None;
    }
    let pixels = (points * RENDER_SCALE).ceil() as u32;
    let png = astral_core::render::svg::png(source.as_bytes(), pixels, pixels)?;
    let image = UIImage::imageWithData_scale(&NSData::with_bytes(&png), RENDER_SCALE)?;
    Some(image.imageWithRenderingMode(mode))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRenderSVG(svg: &NSString, points: CGFloat) -> *mut UIImage {
    returned(render(svg, points, UIImageRenderingMode::AlwaysTemplate))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRenderSVGOriginal(svg: &NSString, points: CGFloat) -> *mut UIImage {
    returned(render(svg, points, UIImageRenderingMode::AlwaysOriginal))
}
