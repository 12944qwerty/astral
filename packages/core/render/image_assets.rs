use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

const ASSET_PREFIX: &str = "astral_";
const TINTED_PREFIX: &str = "astral_tinted_";
const LOGO: &str = "logo";
const LIGHT_LABEL: [u8; 3] = [0, 0, 0];
const DARK_LABEL: [u8; 3] = [255, 255, 255];

static REGISTERED: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tint {
    Label,
    Rgb([u8; 3]),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetName<'a> {
    Tinted { tint: Tint, file: &'a str },
    Own { file: &'a str },
    Foreign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetImage {
    pub png: Vec<u8>,
    pub keeps_colors: bool,
}

pub fn without_generation(name: &str) -> &str {
    name.split_once('#').map_or(name, |(base, _)| base)
}

fn safe_file(file: &str) -> Option<&str> {
    (!file.is_empty() && !file.contains('/') && !file.contains("..")).then_some(file)
}

const HEX_RGB_DIGITS: usize = 6;

fn tint_of(code: &str) -> Option<Tint> {
    if code == "label" {
        return Some(Tint::Label);
    }
    if code.len() != HEX_RGB_DIGITS {
        return None;
    }
    let value = u32::from_str_radix(code, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some(Tint::Rgb([red, green, blue]))
}

pub fn classify(name: &str) -> AssetName<'_> {
    if let Some(rest) = name.strip_prefix(TINTED_PREFIX) {
        let Some((code, file)) = rest.split_once('_') else {
            return AssetName::Foreign;
        };
        return match (tint_of(code), safe_file(file)) {
            (Some(tint), Some(file)) => AssetName::Tinted { tint, file },
            _ => AssetName::Foreign,
        };
    }
    name.strip_prefix(ASSET_PREFIX)
        .and_then(safe_file)
        .map_or(AssetName::Foreign, |file| AssetName::Own { file })
}

pub fn register_svg(name: &str, svg: &str) -> (String, bool) {
    let asset = format!("{ASSET_PREFIX}{name}");
    let mut registered = REGISTERED.lock().unwrap_or_else(PoisonError::into_inner);
    let table = registered.get_or_insert_with(HashMap::new);
    let changed = table.get(&asset).is_none_or(|current| current != svg);
    if changed {
        table.insert(asset.clone(), svg.to_owned());
    }
    (format!("res://{asset}"), changed)
}

fn registered_svg(asset: &str) -> Option<String> {
    REGISTERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(asset)
        .cloned()
}

fn bundled(assets: &std::path::Path, file: &str, extension: &str) -> Option<Vec<u8>> {
    std::fs::read(assets.join(format!("{file}.{extension}"))).ok()
}

pub fn exists(name: &str, assets: &std::path::Path) -> bool {
    let name = without_generation(name);
    let file_exists = |file: &str, extension: &str| assets.join(format!("{file}.{extension}")).is_file();
    match classify(name) {
        AssetName::Foreign => false,
        AssetName::Tinted { file, .. } => file_exists(file, "svg"),
        AssetName::Own { file } => registered_svg(name).is_some() || file_exists(file, "svg") || file_exists(file, "png"),
    }
}

pub fn image(name: &str, assets: &std::path::Path, pixels: u32, dark: bool) -> Option<AssetImage> {
    let name = without_generation(name);
    match classify(name) {
        AssetName::Foreign => None,
        AssetName::Tinted { tint, file } => {
            let color = match tint {
                Tint::Label if dark => DARK_LABEL,
                Tint::Label => LIGHT_LABEL,
                Tint::Rgb(color) => color,
            };
            let svg = bundled(assets, file, "svg")?;
            Some(AssetImage {
                png: super::svg::tinted_png(&svg, pixels, pixels, Some(color))?,
                keeps_colors: true,
            })
        }
        AssetName::Own { file } => {
            let svg = registered_svg(name)
                .map(String::into_bytes)
                .or_else(|| bundled(assets, file, "svg"));
            match svg {
                Some(svg) => Some(AssetImage {
                    png: super::svg::png(&svg, pixels, pixels)?,
                    keeps_colors: file == LOGO,
                }),
                None => Some(AssetImage {
                    png: bundled(assets, file, "png")?,
                    keeps_colors: true,
                }),
            }
        }
    }
}

pub fn assets_directory() -> Option<PathBuf> {
    Some(PathBuf::from(&crate::app::state::app()?.resources).join("assets"))
}

pub fn catalog_name(relative: &str) -> String {
    let digest = crate::support::crypto::sha256(relative.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("metro_{hex}")
}
