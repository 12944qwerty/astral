pub fn png(svg: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    tinted_png(svg, width, height, None)
}

fn tint(pixmap: &mut resvg::tiny_skia::Pixmap, [red, green, blue]: [u8; 3]) {
    let scaled = |channel: u8, alpha: u8| u8::try_from(u16::from(channel) * u16::from(alpha) / 255).unwrap_or(u8::MAX);
    for pixel in pixmap.pixels_mut() {
        let alpha = pixel.alpha();
        if let Some(painted) = resvg::tiny_skia::PremultipliedColorU8::from_rgba(
            scaled(red, alpha),
            scaled(green, alpha),
            scaled(blue, alpha),
            alpha,
        ) {
            *pixel = painted;
        }
    }
}

pub fn tinted_png(svg: &[u8], width: u32, height: u32, color: Option<[u8; 3]>) -> Option<Vec<u8>> {
    if !(1..=MAX_PIXELS).contains(&width) || !(1..=MAX_PIXELS).contains(&height) {
        return None;
    }
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let (width_f, height_f) = (f32::from(u16::try_from(width).ok()?), f32::from(u16::try_from(height).ok()?));
    let scale = (width_f / size.width()).min(height_f / size.height());
    let offset_x = (width_f - size.width() * scale) / 2.0;
    let offset_y = (height_f - size.height() * scale) / 2.0;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    let transform = resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    if let Some(color) = color {
        tint(&mut pixmap, color);
    }
    pixmap.encode_png().ok()
}

const MAX_PIXELS: u32 = 2048;
