use core::ffi::c_int;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use astral_core::lua::api::{self as lua, LuaState};
use astral_core::lua::host::api::Outcome;
use astral_core::lua::host::regex;
use astral_core::lua::sandbox::PLUTO_LIBRARIES;

use crate::signing;

const HARNESS: &str = include_str!("../support/standalone-harness.lua");
const PRELUDE: &str = include_str!("../../core/lua/prelude.lua");
const SECONDS_PER_DAY: i64 = 86_400;

thread_local! {
    static STARTED: Instant = Instant::now();
}

unsafe fn raise(state: *mut LuaState, outcome: Outcome) -> c_int {
    match outcome {
        Ok(results) => results,
        Err(message) => {
            unsafe { lua::push_str(state, &message) };
            drop(message);
            unsafe { lua::lua_error(state) }
        }
    }
}

unsafe extern "C" fn regex_new(state: *mut LuaState) -> c_int {
    let outcome = unsafe { regex::new(state) };
    unsafe { raise(state, outcome) }
}

unsafe extern "C" fn regex_match(state: *mut LuaState) -> c_int {
    let outcome = unsafe { regex::match_text(state) };
    unsafe { raise(state, outcome) }
}

unsafe extern "C" fn regex_search(state: *mut LuaState) -> c_int {
    let outcome = unsafe { regex::search(state) };
    unsafe { raise(state, outcome) }
}

unsafe extern "C" fn regex_replace(state: *mut LuaState) -> c_int {
    let outcome = unsafe { regex::replace(state) };
    unsafe { raise(state, outcome) }
}

unsafe extern "C" fn regex_substitute(state: *mut LuaState) -> c_int {
    let outcome = unsafe { regex::substitute_text(state) };
    unsafe { raise(state, outcome) }
}

unsafe extern "C" fn read_file(state: *mut LuaState) -> c_int {
    let path = unsafe { lua::to_bytes(state, 1) }
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => unsafe {
            lua::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
            1
        },
        Err(error) => unsafe {
            lua::lua_pushnil(state);
            lua::push_str(state, &format!("{path}: {error}"));
            2
        },
    }
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

unsafe extern "C" fn time(state: *mut LuaState) -> c_int {
    unsafe { lua::lua_pushinteger(state, unix_seconds()) };
    1
}

unsafe extern "C" fn clock(state: *mut LuaState) -> c_int {
    let elapsed = STARTED.with(Instant::elapsed).as_secs_f64();
    unsafe { lua::lua_pushnumber(state, elapsed) };
    1
}

fn civil(seconds: i64) -> [i64; 6] {
    let days = seconds.div_euclid(SECONDS_PER_DAY);
    let of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    [
        year,
        month,
        day,
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60,
    ]
}

pub fn format_utc(format: &str, seconds: i64) -> Result<String, String> {
    let [year, month, day, hour, minute, second] = civil(seconds);
    let mut out = String::new();
    let mut characters = format.trim_start_matches('!').chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('Y') => out.push_str(&year.to_string()),
            Some('m') => out.push_str(&format!("{month:02}")),
            Some('d') => out.push_str(&format!("{day:02}")),
            Some('H') => out.push_str(&format!("{hour:02}")),
            Some('M') => out.push_str(&format!("{minute:02}")),
            Some('S') => out.push_str(&format!("{second:02}")),
            Some('%') => out.push('%'),
            other => {
                return Err(format!(
                    "os.date: astral-dev tests do not support %{}",
                    other.unwrap_or(' ')
                ));
            }
        }
    }
    Ok(out)
}

unsafe extern "C" fn date(state: *mut LuaState) -> c_int {
    let format = unsafe { lua::to_bytes(state, 1) }.map_or_else(
        || "%Y-%m-%d %H:%M:%S".to_owned(),
        |bytes| String::from_utf8_lossy(bytes).into_owned(),
    );
    let seconds = if unsafe { lua::is_none_or_nil(state, 2) } {
        unix_seconds()
    } else {
        unsafe { lua::to_integer(state, 2) }
    };
    let outcome = format_utc(&format, seconds).map(|text| {
        unsafe { lua::push_str(state, &text) };
        1
    });
    unsafe { raise(state, outcome) }
}

unsafe fn set_function(state: *mut LuaState, name: &str, function: lua::CFunction) {
    unsafe {
        lua::lua_pushcclosure(state, function, 0);
        lua::set_field(state, -2, name);
    }
}

unsafe fn open_libraries(state: *mut LuaState) {
    let standard: [(&str, lua::CFunction); 6] = [
        ("_G", lua::luaopen_base),
        ("table", lua::luaopen_table),
        ("string", lua::luaopen_string),
        ("math", lua::luaopen_math),
        ("utf8", lua::luaopen_utf8),
        ("coroutine", lua::luaopen_coroutine),
    ];
    for (name, open) in standard.into_iter().chain(PLUTO_LIBRARIES) {
        let name = CString::new(name).unwrap_or_default();
        unsafe {
            lua::luaL_requiref(state, name.as_ptr(), open, 1);
            lua::pop(state, 1);
        }
    }
    unsafe {
        lua::new_table(state);
        for (name, function) in [
            ("new", regex_new as lua::CFunction),
            ("match", regex_match),
            ("search", regex_search),
            ("replace", regex_replace),
            ("substitute", regex_substitute),
        ] {
            set_function(state, name, function);
        }
        lua::lua_pushvalue(state, -1);
        lua::set_field(state, -2, "__index");
        lua::lua_pushvalue(state, -1);
        lua::set_field(state, lua::REGISTRYINDEX, regex::REGISTRY_KEY);
        lua::lua_setglobal(state, c"regex".as_ptr());
    }
}

unsafe fn push_native(state: *mut LuaState) {
    unsafe {
        lua::new_table(state);
        set_function(state, "read", read_file);
        set_function(state, "time", time);
        set_function(state, "clock", clock);
        set_function(state, "date", date);
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn run_test(folder: &Path, test: &Path, main: &Path) -> Result<(), String> {
    let state = unsafe { lua::luaL_newstate() };
    if state.is_null() {
        return Err("out of memory".into());
    }
    let status = unsafe {
        open_libraries(state);
        let loaded = lua::luaL_loadbufferx(
            state,
            HARNESS.as_ptr().cast(),
            HARNESS.len(),
            c"=harness".as_ptr(),
            c"t".as_ptr(),
        );
        if loaded == lua::OK {
            push_native(state);
            for argument in [
                crate::test::enum_table(),
                text(folder),
                text(test),
                text(main),
                PRELUDE.to_owned(),
            ] {
                lua::push_str(state, &argument);
            }
            lua::pcall(state, 6, 0)
        } else {
            loaded
        }
    };
    let result = if status == lua::OK {
        Ok(())
    } else {
        let message = unsafe { lua::to_bytes(state, -1) }.unwrap_or(b"unknown error");
        Err(String::from_utf8_lossy(message).into_owned())
    };
    unsafe { lua::lua_close(state) };
    result
}

pub fn tests_of(folder: &Path) -> Vec<PathBuf> {
    let mut tests: Vec<PathBuf> = std::fs::read_dir(folder.join("tests"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "lua"))
        .collect();
    tests.sort();
    tests
}

pub fn run_folder(folder: &Path) -> Result<usize, String> {
    let manifest = signing::read_manifest(folder)?;
    let main = folder.join(&manifest.main);
    let tests = tests_of(folder);
    for test in &tests {
        let name = test
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        run_test(folder, test, &main)
            .map_err(|error| format!("{}/{name}: {error}", manifest.id))?;
    }
    Ok(tests.len())
}
