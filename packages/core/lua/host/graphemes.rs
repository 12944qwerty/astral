use core::ffi::c_int;

use unicode_segmentation::UnicodeSegmentation;

use super::api::{Outcome, check_integer, check_text, opt_text, push_text};
use crate::lua::api::{self as lua, LuaState};

const MAX_TEXT: usize = 1 << 20;
const DEFAULT_SUFFIX: &str = "…";

unsafe fn bounded_text(state: *mut LuaState, function: &str) -> Result<String, String> {
    let text = unsafe { check_text(state, 1) }?;
    if text.len() > MAX_TEXT {
        return Err(format!("{function}: text exceeds 1 MB"));
    }
    Ok(text)
}

pub fn truncated(text: &str, limit: usize, suffix: &str) -> String {
    if text.graphemes(true).nth(limit).is_none() {
        return text.to_owned();
    }
    let kept = limit.saturating_sub(suffix.graphemes(true).count());
    let end = text.grapheme_indices(true).nth(kept).map_or(text.len(), |(index, _)| index);
    format!("{}{suffix}", &text[..end])
}

pub unsafe fn graphemes(state: *mut LuaState) -> Outcome {
    let text = unsafe { bounded_text(state, "astral.text.graphemes") }?;
    let clusters: Vec<&str> = text.graphemes(true).collect();
    unsafe { lua::lua_createtable(state, clusters.len() as c_int, 0) };
    for (position, cluster) in clusters.iter().enumerate() {
        unsafe { push_text(state, cluster) };
        unsafe { lua::lua_rawseti(state, -2, position as lua::Integer + 1) };
    }
    Ok(1)
}

pub unsafe fn length(state: *mut LuaState) -> Outcome {
    let text = unsafe { bounded_text(state, "astral.text.length") }?;
    unsafe { lua::lua_pushinteger(state, text.graphemes(true).count() as lua::Integer) };
    Ok(1)
}

pub unsafe fn truncate(state: *mut LuaState) -> Outcome {
    let text = unsafe { bounded_text(state, "astral.text.truncate") }?;
    let limit = unsafe { check_integer(state, 2) }?;
    let Ok(limit) = usize::try_from(limit) else {
        return Err("astral.text.truncate: limit must be 0 or more".into());
    };
    let suffix = unsafe { opt_text(state, 3, DEFAULT_SUFFIX) }?;
    unsafe { push_text(state, &truncated(&text, limit, &suffix)) };
    Ok(1)
}
