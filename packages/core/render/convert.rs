use std::io::Cursor;
use std::sync::{Arc, OnceLock};

use resvg::usvg::fontdb::{Database, Source};

const MAX_SIDE: u32 = 4096;
const SVG_SCALE: f32 = 2.0;
const SVG_SNIFF_BYTES: usize = 4096;
const MAX_DECODE_ALLOCATION: u64 = 256 << 20;

pub struct Converted {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn to_png(bytes: &[u8]) -> Option<Converted> {
    if is_svg(bytes) { svg_png(bytes) } else { raster_png(bytes) }
}

fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(SVG_SNIFF_BYTES)];
    head.windows(4).any(|window| window.eq_ignore_ascii_case(b"<svg"))
}

fn loaded_family(database: &mut Database, data: Option<&'static [u8]>) -> Option<String> {
    let ids = database.load_font_source(Source::Binary(Arc::new(data?)));
    let face = database.face(*ids.first()?)?;
    face.families.first().map(|(family, _)| family.clone())
}

struct SvgFonts {
    database: Arc<Database>,
    family: Option<String>,
}

fn svg_fonts() -> &'static SvgFonts {
    static FONTS: OnceLock<SvgFonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let fonts = super::image::system_fonts();
        let mut database = Database::new();
        let sans = loaded_family(&mut database, fonts.sans);
        let mono = loaded_family(&mut database, fonts.mono);
        loaded_family(&mut database, fonts.fallback);
        if let Some(sans) = &sans {
            database.set_sans_serif_family(sans.clone());
            database.set_serif_family(sans.clone());
            database.set_cursive_family(sans.clone());
            database.set_fantasy_family(sans.clone());
            database.set_monospace_family(mono.unwrap_or_else(|| sans.clone()));
        }
        SvgFonts {
            database: Arc::new(database),
            family: sans,
        }
    })
}

fn svg_options() -> resvg::usvg::Options<'static> {
    let fonts = svg_fonts();
    let defaults = resvg::usvg::Options::default();
    resvg::usvg::Options {
        font_family: fonts.family.clone().unwrap_or(defaults.font_family.clone()),
        fontdb: fonts.database.clone(),
        ..defaults
    }
}

fn svg_png(bytes: &[u8]) -> Option<Converted> {
    let tree = resvg::usvg::Tree::from_data(bytes, &svg_options()).ok()?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    if !longest.is_finite() || longest <= 0.0 {
        return None;
    }
    let scale = SVG_SCALE.min(MAX_SIDE as f32 / longest);
    let width = ((size.width() * scale).round() as u32).clamp(1, MAX_SIDE);
    let height = ((size.height() * scale).round() as u32).clamp(1, MAX_SIDE);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(Converted {
        data: pixmap.encode_png().ok()?,
        width,
        height,
    })
}

fn decoded_raster(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOCATION);
    reader.limits(limits);
    reader.decode().ok()
}

fn raster_png(bytes: &[u8]) -> Option<Converted> {
    let mut decoded = decoded_raster(bytes)?;
    if decoded.width() > MAX_SIDE || decoded.height() > MAX_SIDE {
        decoded = decoded.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let mut png = Vec::new();
    decoded.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(Converted {
        data: png,
        width: decoded.width(),
        height: decoded.height(),
    })
}

pub fn to_rgba(bytes: &[u8], side: u32) -> Option<Converted> {
    let mut decoded = decoded_raster(bytes)?;
    if decoded.width() > side || decoded.height() > side {
        decoded = decoded.thumbnail(side, side);
    }
    let width = decoded.width();
    let height = decoded.height();
    Some(Converted {
        data: decoded.into_rgba8().into_raw(),
        width,
        height,
    })
}
