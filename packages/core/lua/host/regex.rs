use core::ffi::c_int;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use regex_lite::{NoExpand, Regex, RegexBuilder};

use crate::lua::api::{self as lua, LuaState};
use crate::lua::host::api::{Outcome, check_bytes, check_integer, check_text};

pub const REGISTRY_KEY: &str = "astral.regex";
const MAX_PATTERN: usize = 2048;
const MAX_TEXT: usize = 1 << 20;
const MAX_CACHED: usize = 128;
const NEST_LIMIT: u32 = 64;

pub struct Compiled {
    regex: Regex,
    global: bool,
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Rc<Compiled>>> = RefCell::new(HashMap::new());
}

fn split_source(source: &str) -> (&str, &str) {
    source
        .strip_prefix('/')
        .and_then(|rest| rest.rsplit_once('/'))
        .filter(|(body, flags)| !body.is_empty() && flags.chars().all(|flag| flag.is_ascii_alphabetic()))
        .unwrap_or((source, ""))
}

pub fn compile(source: &str) -> Result<Compiled, String> {
    if source.len() > MAX_PATTERN {
        return Err(format!("regex: pattern exceeds {MAX_PATTERN} bytes"));
    }
    let (body, flags) = split_source(source);
    let mut builder = RegexBuilder::new(body);
    builder.nest_limit(NEST_LIMIT);
    let mut global = false;
    for flag in flags.chars() {
        match flag {
            'g' => global = true,
            'i' => _ = builder.case_insensitive(true),
            'm' => _ = builder.multi_line(true),
            's' => _ = builder.dot_matches_new_line(true),
            'u' => {}
            other => return Err(format!("regex: unsupported flag '{other}'")),
        }
    }
    let regex = builder.build().map_err(|error| format!("regex: {error}"))?;
    Ok(Compiled { regex, global })
}

fn cached(source: &str) -> Result<Rc<Compiled>, String> {
    if let Some(found) = CACHE.with(|cache| cache.borrow().get(source).cloned()) {
        return Ok(found);
    }
    let compiled = Rc::new(compile(source)?);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
        cache.insert(source.to_owned(), compiled.clone());
    });
    Ok(compiled)
}

pub fn expansion(replacement: &str) -> String {
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '$' {
            out.push(character);
            continue;
        }
        match chars.peek().copied() {
            Some('$') => {
                chars.next();
                out.push_str("$$");
            }
            Some('&') => {
                chars.next();
                out.push_str("${0}");
            }
            Some(digit) if digit.is_ascii_digit() => {
                let mut group = String::new();
                while group.len() < 2
                    && let Some(next) = chars.peek().copied().filter(char::is_ascii_digit)
                {
                    group.push(next);
                    chars.next();
                }
                out.push_str(&format!("${{{group}}}"));
            }
            Some('<') => {
                chars.next();
                let name: String = chars.by_ref().take_while(|next| *next != '>').collect();
                out.push_str(&format!("${{{name}}}"));
            }
            _ => out.push_str("$$"),
        }
    }
    out
}

pub fn substitute(compiled: &Compiled, text: &str, replacement: &str, expand: bool) -> String {
    let limit = if compiled.global { 0 } else { 1 };
    if expand {
        compiled.regex.replacen(text, limit, expansion(replacement).as_str()).into_owned()
    } else {
        compiled.regex.replacen(text, limit, NoExpand(replacement)).into_owned()
    }
}

unsafe fn source_at(state: *mut LuaState, index: c_int) -> Result<String, String> {
    if unsafe { lua::is_table(state, index) } {
        unsafe { lua::get_field(state, index, "source") };
        let source = unsafe { check_text(state, -1) };
        unsafe { lua::pop(state, 1) };
        return source.map_err(|_| "regex: expected a regex made by regex.new".to_owned());
    }
    unsafe { check_text(state, index) }
}

unsafe fn text_at(state: *mut LuaState, index: c_int) -> Result<String, String> {
    let bytes = unsafe { check_bytes(state, index) }?;
    if bytes.len() > MAX_TEXT {
        return Err("regex: text exceeds 1 MiB".into());
    }
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

pub unsafe fn new(state: *mut LuaState) -> Outcome {
    let source = unsafe { check_text(state, 1) }?;
    cached(&source)?;
    unsafe {
        lua::new_table(state);
        lua::push_str(state, &source);
        lua::set_field(state, -2, "source");
        lua::get_field(state, lua::REGISTRYINDEX, REGISTRY_KEY);
        lua::lua_setmetatable(state, -2);
    }
    Ok(1)
}

pub unsafe fn match_text(state: *mut LuaState) -> Outcome {
    let compiled = cached(&unsafe { source_at(state, 1) }?)?;
    let text = unsafe { text_at(state, 2) }?;
    let Some(captures) = compiled.regex.captures(&text) else {
        unsafe { lua::lua_pushnil(state) };
        return Ok(1);
    };
    unsafe { lua::new_table(state) };
    for (index, name) in compiled.regex.capture_names().enumerate() {
        let Some(found) = captures.get(index) else { continue };
        unsafe { lua::push_str(state, found.as_str()) };
        match name {
            Some(name) => unsafe { lua::set_field(state, -2, name) },
            None => unsafe { lua::lua_rawseti(state, -2, index as i64) },
        }
    }
    Ok(1)
}

pub unsafe fn search(state: *mut LuaState) -> Outcome {
    let compiled = cached(&unsafe { source_at(state, 1) }?)?;
    let text = unsafe { text_at(state, 2) }?;
    let offset = if unsafe { lua::is_none_or_nil(state, 3) } {
        1
    } else {
        unsafe { check_integer(state, 3) }?
    };
    let start = usize::try_from(offset.max(1) - 1).unwrap_or(0).min(text.len());
    let found = text.is_char_boundary(start).then(|| compiled.regex.find_at(&text, start)).flatten();
    let Some(found) = found else {
        unsafe { lua::lua_pushnil(state) };
        return Ok(1);
    };
    unsafe {
        lua::lua_pushinteger(state, found.start() as i64 + 1);
        lua::lua_pushinteger(state, found.end() as i64);
    }
    Ok(2)
}

unsafe fn rewrite(state: *mut LuaState, expand: bool) -> Outcome {
    let compiled = cached(&unsafe { source_at(state, 1) }?)?;
    let text = unsafe { text_at(state, 2) }?;
    let replacement = unsafe { text_at(state, 3) }?;
    let rewritten = substitute(&compiled, &text, &replacement, expand);
    if rewritten.len() > MAX_TEXT * 4 {
        return Err("regex: result exceeds 4 MiB".into());
    }
    unsafe { lua::push_str(state, &rewritten) };
    Ok(1)
}

pub unsafe fn replace(state: *mut LuaState) -> Outcome {
    unsafe { rewrite(state, false) }
}

pub unsafe fn substitute_text(state: *mut LuaState) -> Outcome {
    unsafe { rewrite(state, true) }
}
