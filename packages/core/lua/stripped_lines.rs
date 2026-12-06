use core::ffi::{CStr, c_char, c_int};

use super::api::{self as lua, LuaState};

const CHUNK_CAPACITY: usize = 256;

unsafe extern "C" {
    fn astral_lua_stripped_site(
        state: *mut LuaState,
        chunk: *mut c_char,
        capacity: usize,
        line_defined: *mut c_int,
        pc: *mut c_int,
        raised: *mut c_int,
    ) -> c_int;
    fn astral_lua_function_line(state: *mut LuaState, line_defined: c_int, pc: c_int) -> c_int;
    fn astral_lua_name_stripped(state: *mut LuaState, chunk: *const c_char);
}

pub unsafe fn name_stripped(state: *mut LuaState, chunk: &CStr) {
    unsafe { astral_lua_name_stripped(state, chunk.as_ptr()) };
}

pub struct StrippedSite {
    pub chunk: String,
    pub line_defined: i32,
    pub pc: i32,
    pub raised: bool,
}

pub fn line_in_source(chunk: &str, source: &[u8], line_defined: i32, pc: i32) -> Option<i32> {
    let name = std::ffi::CString::new(format!("={chunk}")).ok()?;
    let state = unsafe { lua::luaL_newstate() };
    if state.is_null() {
        return None;
    }
    let loaded = unsafe { lua::luaL_loadbufferx(state, source.as_ptr().cast(), source.len(), name.as_ptr(), c"t".as_ptr()) };
    let line = if loaded == lua::OK {
        unsafe { astral_lua_function_line(state, line_defined, pc) }
    } else {
        -1
    };
    unsafe { lua::lua_close(state) };
    (line >= 0).then_some(line)
}

pub fn located_message(message: &str, site: &StrippedSite, line: i32) -> Option<String> {
    let unknown = format!("{}:-1:", site.chunk);
    if let Some(rest) = message.strip_prefix(&unknown) {
        return Some(format!("{}:{line}:{rest}", site.chunk));
    }
    let has_position = message.starts_with(&format!("{}:", site.chunk));
    (site.raised && !has_position).then(|| format!("{}:{line}: {message}", site.chunk))
}

unsafe fn stripped_site(state: *mut LuaState) -> Option<StrippedSite> {
    let mut chunk = [0 as c_char; CHUNK_CAPACITY];
    let (mut line_defined, mut pc, mut raised) = (0, 0, 0);
    let found = unsafe { astral_lua_stripped_site(state, chunk.as_mut_ptr(), CHUNK_CAPACITY, &mut line_defined, &mut pc, &mut raised) };
    if found == 0 {
        return None;
    }
    let chunk = unsafe { CStr::from_ptr(chunk.as_ptr()) }.to_string_lossy().into_owned();
    Some(StrippedSite {
        chunk,
        line_defined,
        pc,
        raised: raised != 0,
    })
}

pub unsafe extern "C" fn locate_error(state: *mut LuaState) -> c_int {
    unsafe { locate(state, super::host::stripped_source) }
}

pub unsafe fn locate(state: *mut LuaState, source_of: impl Fn(&str) -> Option<Vec<u8>>) -> c_int {
    if unsafe { lua::lua_type(state, 1) } != lua::TSTRING {
        return 1;
    }
    let Some(site) = (unsafe { stripped_site(state) }) else { return 1 };
    let Some(source) = source_of(&site.chunk) else { return 1 };
    let Some(line) = line_in_source(&site.chunk, &source, site.line_defined, site.pc) else {
        return 1;
    };
    let message = String::from_utf8_lossy(unsafe { lua::to_bytes(state, 1) }.unwrap_or_default()).into_owned();
    if let Some(located) = located_message(&message, &site, line) {
        unsafe { lua::push_str(state, &located) };
    }
    1
}
