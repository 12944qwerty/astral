use core::ffi::c_int;

use serde_json::Value;

use crate::lua::api::{self as lua, LuaState};
use crate::lua::host::api::{Outcome, check_text, has_permission};
use crate::lua::host::http::url_host;
use crate::lua::host::{self as host};
use crate::lua::json::to_json;
use crate::plugins::capability::Capability;
use crate::support::image_cache;

const MAX_URLS: usize = 64;
const MAX_URL: usize = 2048;
const DISCORD_MEDIA_HOSTS: [&str; 2] = ["cdn.discordapp.com", "media.discordapp.net"];

fn owner(state: *mut LuaState) -> String {
    unsafe { (*host::plugin_of(state)).identifier() }.to_owned()
}

fn valid_url(url: &str) -> bool {
    url.len() <= MAX_URL && url.starts_with("https://") && !url_host(url).is_empty()
}

unsafe fn urls_at(state: *mut LuaState, index: c_int, function: &str) -> Result<Vec<String>, String> {
    let urls = if unsafe { lua::lua_type(state, index) } == lua::TSTRING {
        vec![unsafe { check_text(state, index) }?]
    } else {
        let Some(Value::Array(values)) = (unsafe { to_json(state, index, 0) }) else {
            return Err(format!("{function}: give an https URL or a list of them"));
        };
        values
            .into_iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default()
    };
    if urls.is_empty() || urls.len() > MAX_URLS {
        return Err(format!("{function}: give 1 to {MAX_URLS} https URLs"));
    }
    if let Some(invalid) = urls.iter().find(|url| !valid_url(url)) {
        return Err(format!("{function}: {invalid} is not an https URL"));
    }
    let discord_only = urls.iter().all(|url| DISCORD_MEDIA_HOSTS.contains(&url_host(url).as_str()));
    let reachable =
        unsafe { has_permission(state, Capability::Network) } || (discord_only && unsafe { has_permission(state, Capability::NetDiscord) });
    if !reachable {
        return Err(format!("{function}: needs network, or net.discord for Discord media"));
    }
    Ok(urls)
}

fn fetch(url: &str, limit: u64) -> Option<Vec<u8>> {
    crate::network::http::fetch_https(url, limit)
}

pub unsafe fn prefetch(state: *mut LuaState) -> Outcome {
    let urls = unsafe { urls_at(state, 1, "astral.images.prefetch") }?;
    image_cache::prefetch(urls, fetch);
    Ok(0)
}

pub unsafe fn pin(state: *mut LuaState) -> Outcome {
    let urls = unsafe { urls_at(state, 1, "astral.images.pin") }?;
    let owner = owner(state);
    if !urls.iter().all(|url| image_cache::pin(&owner, url)) {
        return Err("astral.images.pin: a plugin may pin at most 512 images".into());
    }
    image_cache::prefetch(urls, fetch);
    Ok(0)
}

pub unsafe fn unpin(state: *mut LuaState) -> Outcome {
    let urls = unsafe { urls_at(state, 1, "astral.images.unpin") }?;
    let owner = owner(state);
    for url in &urls {
        image_cache::unpin(&owner, url);
    }
    Ok(0)
}

pub unsafe fn cached(state: *mut LuaState) -> Outcome {
    let url = unsafe { check_text(state, 1) }?;
    unsafe { lua::lua_pushboolean(state, c_int::from(valid_url(&url) && image_cache::contains(&url))) };
    Ok(1)
}
