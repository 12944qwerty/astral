pub const MAX_TEXT_WIDTH: f64 = 230.0;
pub const PADDING_X: f64 = 14.0;
pub const PADDING_Y: f64 = 10.0;
pub const ARROW_HEIGHT: f64 = 8.0;
pub const ARROW_HALF_WIDTH: f64 = 8.0;
pub const RADIUS: f64 = 8.0;
pub const VISIBLE_MS: u32 = 3000;
pub const TOUCH_RADIUS: f64 = 15.0;
const ANCHOR_GAP: f64 = 3.0;
const EDGE_INSET: f64 = 8.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AstralTooltipRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AstralTooltipPlacement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub arrow_x: f64,
    pub below: bool,
}

pub fn body_size(text_width: f64, text_height: f64) -> (f64, f64) {
    (text_width.ceil() + PADDING_X * 2.0, text_height.ceil() + PADDING_Y * 2.0)
}

pub fn touch_anchor(x: f64, y: f64) -> AstralTooltipRect {
    AstralTooltipRect {
        x: x - TOUCH_RADIUS,
        y: y - TOUCH_RADIUS,
        width: TOUCH_RADIUS * 2.0,
        height: TOUCH_RADIUS * 2.0,
    }
}

pub fn place(anchor: AstralTooltipRect, body_width: f64, body_height: f64, bounds_width: f64, safe_top: f64) -> AstralTooltipPlacement {
    let height = body_height + ARROW_HEIGHT;
    let middle = anchor.x + anchor.width / 2.0;
    let right = (bounds_width - body_width - EDGE_INSET).max(EDGE_INSET);
    let x = (middle - body_width / 2.0).clamp(EDGE_INSET, right);
    let above = anchor.y - height - ANCHOR_GAP;
    let below = above < safe_top + EDGE_INSET;
    let y = if below { anchor.y + anchor.height + ANCHOR_GAP } else { above };
    let arrow_low = RADIUS + ARROW_HALF_WIDTH;
    let arrow_high = (body_width - RADIUS - ARROW_HALF_WIDTH).max(arrow_low);
    AstralTooltipPlacement {
        x,
        y,
        width: body_width,
        height,
        arrow_x: (middle - x).clamp(arrow_low, arrow_high),
        below,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_tooltip_place(
    anchor: AstralTooltipRect,
    text_width: f64,
    text_height: f64,
    bounds_width: f64,
    safe_top: f64,
) -> AstralTooltipPlacement {
    let (width, height) = body_size(text_width, text_height);
    place(anchor, width, height, bounds_width, safe_top)
}
