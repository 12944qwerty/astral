use astral_core::render::cutout::{self as cutout, AstralCutoutFrame, Kind};
use astral_core::render::tooltip::{self, AstralTooltipRect};

use crate::text::{AstralOwned, AstralText};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AstralRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[repr(u32)]
#[derive(Clone, Copy, Default)]
pub enum AstralCutoutKind {
    #[default]
    Missing,
    Island,
    Notch,
    Hole,
}

#[repr(C)]
#[derive(Default)]
pub struct AstralCutout {
    pub kind: AstralCutoutKind,
    pub corner_radius: f64,
    pub logo: AstralRect,
}

const fn frame(rect: AstralRect) -> AstralCutoutFrame {
    AstralCutoutFrame {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

const fn rect(frame: AstralCutoutFrame) -> AstralRect {
    AstralRect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    }
}

const fn kind_of(kind: Kind) -> AstralCutoutKind {
    match kind {
        Kind::Island => AstralCutoutKind::Island,
        Kind::Notch => AstralCutoutKind::Notch,
        Kind::Hole => AstralCutoutKind::Hole,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_cutout(system: AstralRect) -> AstralCutout {
    let area = frame(system);
    let Some(kind) = cutout::kind(area) else {
        return AstralCutout::default();
    };
    AstralCutout {
        kind: kind_of(kind),
        corner_radius: cutout::corner_radius(kind, area),
        logo: rect(cutout::logo_frame(kind, area)),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_cutout_overlay_allowed(
    has_active_occlusion: i32,
    has_inactive_occlusion: i32,
    previously_inactive_occlusion: i32,
) -> i32 {
    i32::from(cutout::overlay_allowed(
        has_active_occlusion != 0,
        has_inactive_occlusion != 0,
        previously_inactive_occlusion != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_render_svg(svg: AstralText, pixels: u32) -> AstralOwned {
    astral_core::render::svg::png(svg.bytes(), pixels, pixels)
        .map_or(AstralOwned::NONE, AstralOwned::new)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_cached_image(url: AstralText) -> AstralOwned {
    let url = String::from_utf8_lossy(url.bytes());
    astral_core::support::image_cache::read(&url).map_or(AstralOwned::NONE, AstralOwned::new)
}

#[repr(C)]
pub struct AstralTooltipStyle {
    pub max_text_width: f64,
    pub padding_x: f64,
    pub padding_y: f64,
    pub arrow_height: f64,
    pub arrow_half_width: f64,
    pub radius: f64,
    pub visible_seconds: f64,
}

#[repr(C)]
pub struct AstralTooltipFrame {
    pub frame: AstralRect,
    pub arrow_x: f64,
    pub below: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_tooltip_style() -> AstralTooltipStyle {
    AstralTooltipStyle {
        max_text_width: tooltip::MAX_TEXT_WIDTH,
        padding_x: tooltip::PADDING_X,
        padding_y: tooltip::PADDING_Y,
        arrow_height: tooltip::ARROW_HEIGHT,
        arrow_half_width: tooltip::ARROW_HALF_WIDTH,
        radius: tooltip::RADIUS,
        visible_seconds: f64::from(tooltip::VISIBLE_MS) / 1000.0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_tooltip_place(
    anchor: AstralRect,
    text_width: f64,
    text_height: f64,
    bounds_width: f64,
    safe_top: f64,
) -> AstralTooltipFrame {
    let anchor = if anchor.width <= 0.0 && anchor.height <= 0.0 {
        tooltip::touch_anchor(anchor.x, anchor.y)
    } else {
        AstralTooltipRect {
            x: anchor.x,
            y: anchor.y,
            width: anchor.width,
            height: anchor.height,
        }
    };
    let (width, height) = tooltip::body_size(text_width, text_height);
    let placed = tooltip::place(anchor, width, height, bounds_width, safe_top);
    AstralTooltipFrame {
        frame: AstralRect {
            x: placed.x,
            y: placed.y,
            width: placed.width,
            height: placed.height,
        },
        arrow_x: placed.arrow_x,
        below: placed.below,
    }
}
