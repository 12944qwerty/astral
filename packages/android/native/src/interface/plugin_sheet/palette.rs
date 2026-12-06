use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::JObject;
use serde_json::Value;

use crate::runtime::java;

const SDK_R: i32 = 30;
const APPEARANCE_LIGHT_STATUS_BARS: i32 = 8;
const UI_MODE_NIGHT_MASK: i32 = 0x30;
const UI_MODE_NIGHT_NO: i32 = 0x10;
const OPAQUE: i64 = 0xFF00_0000;

pub const BLURPLE: i32 = 0xFF58_65F2_u32 as i32;
pub const DANGER_BUTTON: i32 = 0xFFDA_373C_u32 as i32;
pub const WHITE: i32 = 0xFFFF_FFFF_u32 as i32;
pub const TRANSPARENT: i32 = 0;
pub const QUOTE: i32 = 0xFFB5_BAC1_u32 as i32;
pub const SPOILER: i32 = 0xFF4E_5058_u32 as i32;
pub const CODE_SPAN: i32 = 0x3322_2222;

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: i32,
    pub surface: i32,
    pub code: i32,
    pub primary: i32,
    pub muted: i32,
    pub divider: i32,
    pub secondary_button: i32,
}

const fn argb(value: u32) -> i32 {
    value as i32
}

impl Palette {
    pub const fn new(dark: bool) -> Self {
        if dark {
            Self {
                background: argb(0xFF23_2428),
                surface: argb(0xFF2B_2D31),
                code: argb(0xFF1E_1F22),
                primary: argb(0xFFF2_F3F5),
                muted: argb(0xFFB5_BAC1),
                divider: argb(0xFF3F_4147),
                secondary_button: argb(0xFF4E_5058),
            }
        } else {
            Self {
                background: argb(0xFFF2_F3F5),
                surface: argb(0xFFFF_FFFF),
                code: argb(0xFFE3_E5E8),
                primary: argb(0xFF06_0607),
                muted: argb(0xFF4E_5058),
                divider: argb(0xFFD4_D7DC),
                secondary_button: argb(0xFF6D_6F78),
            }
        }
    }

    pub fn color(&self, value: Option<&Value>, fallback: i32) -> i32 {
        match value {
            Some(Value::Number(number)) => number
                .as_i64()
                .or_else(|| number.as_f64().map(|value| value as i64))
                .map_or(fallback, opaque),
            Some(Value::String(name)) => self.named(name).unwrap_or(fallback),
            _ => fallback,
        }
    }

    fn named(&self, name: &str) -> Option<i32> {
        match name {
            "muted" => Some(self.muted),
            "primary" => Some(self.primary),
            "link" => Some(argb(0xFF00_A8FC)),
            "positive" => Some(argb(0xFF23_A55A)),
            "danger" => Some(argb(0xFFF2_3F43)),
            _ => parse_color(name),
        }
    }
}

fn opaque(argb: i64) -> i32 {
    if (argb as u64 >> 24) & 0xFF == 0 {
        (argb | OPAQUE) as i32
    } else {
        argb as i32
    }
}

const NAMED_COLORS: [(&str, u32); 23] = [
    ("black", 0xFF00_0000),
    ("darkgray", 0xFF44_4444),
    ("darkgrey", 0xFF44_4444),
    ("gray", 0xFF88_8888),
    ("grey", 0xFF88_8888),
    ("lightgray", 0xFFCC_CCCC),
    ("lightgrey", 0xFFCC_CCCC),
    ("white", 0xFFFF_FFFF),
    ("red", 0xFFFF_0000),
    ("green", 0xFF00_FF00),
    ("blue", 0xFF00_00FF),
    ("yellow", 0xFFFF_FF00),
    ("cyan", 0xFF00_FFFF),
    ("magenta", 0xFFFF_00FF),
    ("aqua", 0xFF00_FFFF),
    ("fuchsia", 0xFFFF_00FF),
    ("lime", 0xFF00_FF00),
    ("maroon", 0xFF80_0000),
    ("navy", 0xFF00_0080),
    ("olive", 0xFF80_8000),
    ("purple", 0xFF80_0080),
    ("silver", 0xFFC0_C0C0),
    ("teal", 0xFF00_8080),
];

fn parse_color(value: &str) -> Option<i32> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    let parsed = u32::from_str_radix(hex, 16).ok();
    match (hex.len(), parsed) {
        (6, Some(rgb)) => Some(argb(0xFF00_0000 | rgb)),
        (8, Some(argb_value)) => Some(argb(argb_value)),
        _ => NAMED_COLORS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(value))
            .map(|(_, color)| argb(*color)),
    }
}

fn status_bars_light(env: &mut JNIEnv, activity: &JObject) -> Result<Option<bool>> {
    if java::sdk_level(env)? < SDK_R {
        return Ok(None);
    }
    let window = env
        .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    if window.is_null() {
        return Ok(None);
    }
    let controller = env
        .call_method(
            &window,
            "getInsetsController",
            "()Landroid/view/WindowInsetsController;",
            &[],
        )?
        .l()?;
    if controller.is_null() {
        return Ok(None);
    }
    let appearance = env
        .call_method(&controller, "getSystemBarsAppearance", "()I", &[])?
        .i()?;
    Ok(Some(appearance & APPEARANCE_LIGHT_STATUS_BARS != 0))
}

pub fn is_dark(env: &mut JNIEnv, activity: &JObject) -> Result<bool> {
    if let Some(light) = status_bars_light(env, activity)? {
        return Ok(!light);
    }
    let resources = env
        .call_method(
            activity,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let configuration = env
        .call_method(
            &resources,
            "getConfiguration",
            "()Landroid/content/res/Configuration;",
            &[],
        )?
        .l()?;
    let mode = env.get_field(&configuration, "uiMode", "I")?.i()?;
    Ok(mode & UI_MODE_NIGHT_MASK != UI_MODE_NIGHT_NO)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Palette;

    #[test]
    fn colors_resolve_like_android() {
        let palette = Palette::new(true);
        assert_eq!(
            palette.color(Some(&json!(0x00_FF00)), 0),
            0xFF00_FF00_u32 as i32
        );
        assert_eq!(
            palette.color(Some(&json!("#80FF0000")), 0),
            0x80FF_0000_u32 as i32
        );
        assert_eq!(
            palette.color(Some(&json!("ff0000")), 0),
            0xFFFF_0000_u32 as i32
        );
        assert_eq!(palette.color(Some(&json!("muted")), 0), palette.muted);
        assert_eq!(
            palette.color(Some(&json!("Teal")), 0),
            0xFF00_8080_u32 as i32
        );
        assert_eq!(palette.color(Some(&json!("nonsense")), 7), 7);
    }
}
