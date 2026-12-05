use crate::discord::identity;
use crate::lua::enums::Event;
use crate::plugins::capability::Capability;
use core::ffi::c_int;
use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::lua::api::{self as lua, LuaState};
use crate::lua::host::{self as host, Plugin};
use crate::lua::json::{push_json_protected, to_json};

const UTF8_CONTINUATION_MASK: u8 = 0xc0;
const UTF8_CONTINUATION: u8 = 0x80;

const fn is_utf8_continuation(byte: u8) -> bool {
    byte & UTF8_CONTINUATION_MASK == UTF8_CONTINUATION
}

fn is_snowflake(value: &str) -> bool {
    (15..=20).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn subscriptions(plugin: *mut Plugin, wants: impl Fn(&crate::lua::host::EventCallback) -> bool) -> Vec<u64> {
    unsafe { &*plugin }
        .event_callbacks
        .iter()
        .filter(|(_, callback)| wants(callback))
        .map(|(id, _)| *id)
        .collect()
}

fn reference_of(plugin: *mut Plugin, subscription: u64) -> Option<c_int> {
    let plugin = unsafe { &*plugin };
    if !plugin.running() {
        return None;
    }
    plugin.event_callbacks.get(&subscription).map(|callback| callback.reference)
}

pub fn pick_expression(identifier: &str) -> bool {
    if identifier.starts_with(crate::wire::identifiers::STICKER_BUTTON_PREFIX) {
        crate::app::remember_press(identifier);
        return false;
    }
    if let Some(sticker) = identifier
        .strip_prefix("expression.sticker:")
        .filter(|sticker| is_snowflake(sticker))
    {
        return pick_expression_value(Event::StickerPick, "sticker_id", sticker);
    }
    if let Some(emoji) = identifier.strip_prefix("expression.emoji:") {
        return pick_emoji(emoji);
    }
    crate::wire::insert::gif_pick_url(identifier).is_some_and(|url| pick_expression_value(Event::GifPick, "url", &url))
}

fn unicode_emoji(codepoints: &str) -> Option<String> {
    codepoints
        .split(['-', '_'])
        .map(|codepoint| u32::from_str_radix(codepoint, 16).ok().and_then(char::from_u32))
        .collect()
}

fn pick_emoji(emoji: &str) -> bool {
    if let Some(id) = emoji.strip_prefix("custom:").filter(|id| is_snowflake(id)) {
        return pick_expression_value(Event::EmojiPick, "emoji_id", id);
    }
    emoji
        .strip_prefix("unicode:")
        .and_then(unicode_emoji)
        .is_some_and(|text| pick_expression_value(Event::EmojiPick, "emoji", &text))
}

pub fn open_link(url: &str) -> bool {
    let _held = host::lock();
    for plugin in host::plugins() {
        for subscription in subscriptions(plugin, |callback| callback.event == Event::LinkOpen) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 1);
                set_text(state, "url", url);
            }
            if !host::call_or_stop(plugin, 1, 1, Event::LinkOpen.value()) {
                continue;
            }
            let handled = unsafe { lua::lua_type(state, -1) == lua::TBOOLEAN && lua::lua_toboolean(state, -1) != 0 };
            unsafe { lua::pop(state, 1) };
            if handled {
                return true;
            }
        }
    }
    false
}

fn pick_expression_value(event: Event, field: &str, value: &str) -> bool {
    let channel = crate::wire::ids::current_channel();
    if channel == 0 {
        return false;
    }
    let channel = channel.to_string();
    let _held = host::lock();
    for plugin in host::plugins() {
        for subscription in subscriptions(plugin, |callback| callback.event == event) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 2);
                set_text(state, "channel_id", &channel);
                set_text(state, field, value);
            }
            if !host::call_or_stop(plugin, 1, 1, event.value()) {
                return true;
            }
            let handled = unsafe { lua::lua_type(state, -1) == lua::TBOOLEAN && lua::lua_toboolean(state, -1) != 0 };
            unsafe { lua::pop(state, 1) };
            if handled {
                return true;
            }
        }
    }
    false
}

unsafe fn set_text(state: *mut LuaState, key: &str, value: &str) {
    unsafe {
        lua::push_str(state, value);
        lua::set_field(state, -2, key);
    }
}

unsafe fn set_flag(state: *mut LuaState, key: &str, value: bool) {
    unsafe {
        lua::lua_pushboolean(state, c_int::from(value));
        lua::set_field(state, -2, key);
    }
}

pub struct MessageFacts {
    pub message_id: String,
    pub channel_id: String,
    pub author_id: String,
    pub referenced_author_id: String,
    pub guild_id: String,
    pub content: String,
    pub from_me: bool,
    pub direct: bool,
    pub open: bool,
}

fn filter_message(facts: &MessageFacts, edited: bool) -> bool {
    let _held = host::lock();
    for plugin in host::plugins() {
        if !unsafe { (*plugin).running() } {
            continue;
        }
        for subscription in subscriptions(plugin, |callback| callback.event == Event::MessageFilter) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 9);
                set_text(state, "message_id", &facts.message_id);
                set_text(state, "channel_id", &facts.channel_id);
                set_text(state, "author_id", &facts.author_id);
                set_flag(state, "edited", edited);
                set_text(state, "referenced_author_id", &facts.referenced_author_id);
                set_text(state, "content", &facts.content);
                set_flag(state, "from_me", facts.from_me);
                set_flag(state, "direct", facts.direct);
                set_flag(state, "open", facts.open);
            }
            if !host::call_or_stop(plugin, 1, 1, Event::MessageFilter.value()) {
                break;
            }
            let filtered = unsafe { lua::lua_type(state, -1) == lua::TBOOLEAN && lua::lua_toboolean(state, -1) != 0 };
            unsafe { lua::pop(state, 1) };
            if filtered {
                return true;
            }
        }
    }
    false
}

#[derive(Default)]
struct Mentions {
    user: bool,
    everyone: bool,
    role: bool,
}

fn mentions_my_role(data: &Value, guild: &str, current_user: &str) -> bool {
    let Some(roles) = data
        .get("mention_roles")
        .and_then(Value::as_array)
        .filter(|roles| !roles.is_empty())
    else {
        return false;
    };
    if guild.is_empty() {
        return false;
    }
    let Some(member) = crate::discord::cache::member(guild, current_user) else {
        return false;
    };
    let Some(mine) = member.get("roles").and_then(Value::as_array) else {
        return false;
    };
    roles.iter().any(|role| role.is_string() && mine.contains(role))
}

fn emit_message_create(facts: &MessageFacts, mentions: &Mentions) {
    let _held = host::lock();
    for plugin in host::plugins() {
        if !unsafe { (*plugin).running() } {
            continue;
        }
        for subscription in subscriptions(plugin, |callback| callback.event == Event::MessageCreate) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 10);
                set_text(state, "message_id", &facts.message_id);
                if !facts.guild_id.is_empty() {
                    set_text(state, "guild_id", &facts.guild_id);
                }
                set_flag(state, "everyone", mentions.everyone);
                set_flag(state, "role_mentioned", mentions.role);
                set_text(state, "channel_id", &facts.channel_id);
                set_text(state, "author_id", &facts.author_id);
                set_flag(state, "from_me", facts.from_me);
                set_flag(state, "mentioned", mentions.user);
                set_flag(state, "direct", facts.direct);
                set_flag(state, "open", facts.open);
            }
            if !host::call_or_stop(plugin, 1, 0, Event::MessageCreate.value()) {
                break;
            }
        }
    }
}

#[derive(PartialEq)]
enum Verdict {
    Keep,
    Changed,
    Drop,
}

fn run_gateway_subscribers(envelope: &mut Value) -> Verdict {
    let Some(kind) = envelope.get("t").and_then(Value::as_str).map(str::to_owned) else {
        return Verdict::Keep;
    };
    let mut verdict = Verdict::Keep;
    let _held = host::lock();
    for plugin in host::plugins() {
        if !unsafe { (*plugin).running() } {
            continue;
        }
        let wanted = subscriptions(plugin, |callback| {
            callback.event == Event::Gateway && (callback.types.is_empty() || callback.types.contains(&kind))
        });
        for subscription in wanted {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            let pushed = unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 4);
                set_text(state, "type", &kind);
                if let Some(sequence) = envelope.get("s").and_then(Value::as_i64) {
                    lua::lua_pushinteger(state, sequence);
                    lua::set_field(state, -2, "seq");
                }
                push_json_protected(state, envelope.get("d").unwrap_or(&Value::Null), 0)
            };
            if !pushed {
                unsafe { lua::lua_settop(state, top) };
                skip_oversized_event(plugin, &kind);
                continue;
            }
            unsafe { lua::set_field(state, -2, "data") };
            if !host::call_or_stop(plugin, 1, 1, Event::Gateway.value()) {
                break;
            }
            if unsafe { lua::lua_type(state, -1) == lua::TBOOLEAN && lua::lua_toboolean(state, -1) == 0 } {
                unsafe { lua::pop(state, 1) };
                envelope["t"] = json!("ASTRAL_FILTERED");
                return Verdict::Drop;
            }
            if unsafe { lua::is_table(state, -1) }
                && let Some(replaced) = unsafe { to_json(state, -1, 0) }
            {
                envelope["d"] = replaced;
                verdict = Verdict::Changed;
            }
            unsafe { lua::pop(state, 1) };
        }
    }
    verdict
}

fn skip_oversized_event(plugin: *mut Plugin, kind: &str) {
    let identifier = unsafe { (*plugin).identifier() };
    crate::support::log::log(
        crate::support::log::WARNING,
        "plugin",
        &format!("Failed to pass gateway event {kind} to plugin {identifier}: it does not fit in the plugin's memory"),
    );
}

pub fn needs_gateway_events() -> bool {
    let _held = host::lock();
    super::http::has_commands()
        || crate::discord::settings_override::active()
        || host::plugins().into_iter().any(|plugin| {
            let plugin = unsafe { &*plugin };
            plugin.running()
                && (plugin
                    .event_callbacks
                    .values()
                    .any(|callback| matches!(callback.event, Event::Gateway | Event::MessageCreate | Event::MessageFilter))
                    || plugin.permissions.contains(&Capability::MessagesLocal))
        })
}

fn known_gateway_events(envelope: &mut Value) -> Option<String> {
    let kind = envelope.get("t").and_then(Value::as_str)?.to_owned();
    let data = envelope.get("d").filter(|data| data.is_object())?.clone();
    if kind == "READY" {
        note_ready_user(data.get("user")?);
        return None;
    }
    let edited = kind == "MESSAGE_UPDATE";
    if kind != "MESSAGE_CREATE" && !edited {
        return None;
    }
    let channel_id = data.get("channel_id").and_then(Value::as_str)?.to_owned();
    let author_id = data
        .get("author")
        .filter(|author| author.is_object())?
        .get("id")
        .and_then(Value::as_str)?
        .to_owned();
    if !is_snowflake(&channel_id) || !is_snowflake(&author_id) {
        return None;
    }
    let message_id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_snowflake(id))
        .unwrap_or_default()
        .to_owned();
    let content = data.get("content").and_then(Value::as_str).unwrap_or_default().to_owned();
    let current_user = {
        let _held = host::lock();
        host::host().current_user_id.clone()
    };
    let referenced_author_id = data
        .get("referenced_message")
        .and_then(|message| message.get("author"))
        .and_then(|author| author.get("id"))
        .and_then(Value::as_str)
        .filter(|id| is_snowflake(id))
        .unwrap_or_default()
        .to_owned();
    let mut mentions = Mentions::default();
    if !current_user.is_empty() {
        mentions.user = data.get("mentions").and_then(Value::as_array).is_some_and(|list| {
            list.iter()
                .any(|mention| mention.get("id").and_then(Value::as_str) == Some(current_user.as_str()))
        });
    }
    let guild_id = data
        .get("guild_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| crate::discord::cache::channel_guild(&channel_id));
    let direct = guild_id.is_none();
    let guild_id = guild_id.unwrap_or_default();
    mentions.everyone = data.get("mention_everyone").and_then(Value::as_bool).unwrap_or(false);
    mentions.role = !current_user.is_empty() && mentions_my_role(&data, &guild_id, &current_user);
    let selected = crate::wire::ids::astral_wire_current_channel();
    let open = selected != 0 && selected.to_string() == channel_id;
    let from_me = author_id == current_user;
    let facts = MessageFacts {
        message_id,
        channel_id,
        author_id,
        referenced_author_id,
        guild_id,
        content,
        from_me,
        direct,
        open,
    };
    if edited {
        if from_me || facts.message_id.is_empty() || !filter_message(&facts, true) {
            return None;
        }
        let mut removed = json!({"id": facts.message_id, "channel_id": facts.channel_id});
        if !facts.guild_id.is_empty() {
            removed["guild_id"] = json!(facts.guild_id);
        }
        envelope["t"] = json!("MESSAGE_DELETE");
        envelope["d"] = removed;
        return Some(envelope.to_string());
    }
    if !from_me && filter_message(&facts, false) {
        envelope["t"] = json!("ASTRAL_FILTERED");
        return Some(envelope.to_string());
    }
    emit_message_create(&facts, &mentions);
    None
}

const MAX_GATEWAY_MESSAGE: usize = 8 << 20;
const EVENT_NAME_WINDOW: usize = 64;

#[derive(serde::Deserialize)]
struct ReadyEnvelope {
    #[serde(rename = "d")]
    data: ReadyData,
}

#[derive(serde::Deserialize)]
struct ReadyData {
    user: Value,
    #[serde(default)]
    connected_accounts: Vec<Value>,
}

fn note_ready_user(user: &Value) {
    let Some(current) = user.get("id").and_then(Value::as_str).filter(|id| is_snowflake(id)) else {
        return;
    };
    identity::remember_current_user(user);
    {
        let _held = host::lock();
        host::host().current_user_id = current.to_owned();
    }
    crate::discord::cache::set_current_user(current);
}

fn note_oversized_ready(message: &[u8]) {
    let head = &message[..message.len().min(EVENT_NAME_WINDOW)];
    if !crate::support::bytes::contains(head, b"\"READY\"") {
        return;
    }
    if let Ok(ready) = serde_json::from_slice::<ReadyEnvelope>(message) {
        note_ready_user(&ready.data.user);
        crate::app::star_prompt::note_accounts(&ready.data.connected_accounts);
    }
}

pub fn process_gateway_message(message: &[u8]) -> Option<String> {
    if message.is_empty() {
        return None;
    }
    if message.len() > MAX_GATEWAY_MESSAGE {
        note_oversized_ready(message);
        return None;
    }
    let mut envelope: Value = serde_json::from_slice(message).ok().filter(Value::is_object)?;
    let verdict = run_gateway_subscribers(&mut envelope);
    if verdict == Verdict::Drop {
        return Some(envelope.to_string());
    }
    note_connected_accounts(&envelope);
    let refreshed = refresh_own_identity(&mut envelope);
    let overridden = override_settings(&mut envelope);
    if let Some(known) = known_gateway_events(&mut envelope) {
        return Some(known);
    }
    (verdict == Verdict::Changed || refreshed || overridden).then(|| envelope.to_string())
}

fn note_connected_accounts(envelope: &Value) {
    if envelope.get("t").and_then(Value::as_str) != Some("READY") {
        return;
    }
    if let Some(accounts) = envelope.pointer("/d/connected_accounts").and_then(Value::as_array) {
        crate::app::star_prompt::note_accounts(accounts);
    }
}

fn override_settings(envelope: &mut Value) -> bool {
    let kind = envelope.get("t").and_then(Value::as_str).unwrap_or_default().to_owned();
    envelope
        .get_mut("d")
        .is_some_and(|data| crate::discord::settings_override::rewrite_event(&kind, data))
}

fn refresh_own_identity(envelope: &mut Value) -> bool {
    let kind = envelope.get("t").and_then(Value::as_str).unwrap_or_default().to_owned();
    let Some(data) = envelope.get_mut("d").filter(|data| data.is_object()) else {
        return false;
    };
    match kind.as_str() {
        "USER_UPDATE" => {
            identity::update_current_user(data);
            false
        }
        "READY" => false,
        _ => {
            if !identity::known()
                && let Some(user) = crate::discord::cache::stored_current_user()
            {
                identity::remember_current_user(&user);
            }
            identity::refresh_own_snapshots(data)
        }
    }
}

pub struct MediaSave {
    pub url: String,
    pub kind: crate::lua::enums::MediaKind,
    pub channel_id: String,
    pub message_id: String,
}

#[derive(Default)]
pub struct MediaSaveChoice {
    pub url: Option<String>,
    pub album: Option<String>,
}

pub type MediaSaveDone = Box<dyn FnOnce(MediaSaveChoice) + Send>;

struct PendingMediaSave {
    save: MediaSave,
    handlers: Vec<(String, usize)>,
    next: usize,
    url: Option<String>,
    album: Option<String>,
    done: MediaSaveDone,
}

const MAX_ALBUM_CHARACTERS: usize = 64;

pub fn album_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if matches!(character, '/' | '\\' | ':') || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.');
    (!cleaned.is_empty()).then(|| cleaned.chars().take(MAX_ALBUM_CHARACTERS).collect())
}

static MEDIA_SAVES: Mutex<(BTreeMap<u64, PendingMediaSave>, u64)> = Mutex::new((BTreeMap::new(), 1));

fn media_saves() -> std::sync::MutexGuard<'static, (BTreeMap<u64, PendingMediaSave>, u64)> {
    MEDIA_SAVES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn finish_media_save(id: u64) {
    let pending = media_saves().0.remove(&id);
    if let Some(pending) = pending {
        (pending.done)(MediaSaveChoice {
            url: pending.url,
            album: pending.album,
        });
    }
}

unsafe fn reply_album(state: *mut LuaState) -> Option<String> {
    if unsafe { lua::lua_type(state, 2) } != lua::TTABLE {
        return None;
    }
    unsafe { lua::get_field(state, 2, "album") };
    let album = if unsafe { lua::lua_type(state, -1) } == lua::TSTRING {
        unsafe { lua::to_bytes(state, -1) }.and_then(|bytes| album_name(&String::from_utf8_lossy(bytes)))
    } else {
        None
    };
    unsafe { lua::lua_settop(state, -2) };
    album
}

unsafe extern "C" fn reply_media_save(state: *mut LuaState) -> c_int {
    let id = unsafe { lua::to_integer(state, lua::upvalue_index(1)) } as u64;
    let step = unsafe { lua::to_integer(state, lua::upvalue_index(2)) } as usize;
    let url = if unsafe { lua::lua_type(state, 1) } == lua::TSTRING {
        unsafe { lua::to_bytes(state, 1) }.map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    } else {
        None
    };
    let album = unsafe { reply_album(state) };
    let _held = host::lock();
    let mut saves = media_saves();
    let Some(pending) = saves.0.get_mut(&id).filter(|pending| pending.next == step) else {
        return 0;
    };
    if album.is_some() {
        pending.album = album;
    }
    if pending.url.is_none() {
        pending.url = url.filter(|url| url.len() <= 4096 && url.starts_with("https://"));
    }
    drop(saves);
    advance_media_save(id);
    0
}

unsafe fn push_media_save(state: *mut LuaState, save: &MediaSave) {
    unsafe {
        lua::lua_createtable(state, 0, 4);
        set_text(state, "url", &save.url);
        set_text(state, "kind", save.kind.value());
        if !save.channel_id.is_empty() {
            set_text(state, "channel_id", &save.channel_id);
        }
        if !save.message_id.is_empty() {
            set_text(state, "message_id", &save.message_id);
        }
    }
}

fn advance_media_save(id: u64) {
    loop {
        let (plugin_id, index, step, save) = {
            let mut saves = media_saves();
            let Some(pending) = saves.0.get_mut(&id) else { return };
            if pending.next >= pending.handlers.len() {
                drop(saves);
                finish_media_save(id);
                return;
            }
            let (plugin_id, index) = pending.handlers[pending.next].clone();
            pending.next += 1;
            let save = MediaSave {
                url: pending.save.url.clone(),
                kind: pending.save.kind,
                channel_id: pending.save.channel_id.clone(),
                message_id: pending.save.message_id.clone(),
            };
            (plugin_id, index, pending.next, save)
        };
        let Some(plugin) = host::find(&plugin_id) else { continue };
        let Some(reference) = (unsafe { &*plugin })
            .media_save_handlers
            .get(index)
            .copied()
            .filter(|_| unsafe { (*plugin).running() })
        else {
            continue;
        };
        let state = unsafe { (*plugin).state() };
        let top = unsafe { lua::lua_gettop(state) };
        unsafe {
            lua::push_reference(state, reference);
            push_media_save(state, &save);
            lua::lua_pushinteger(state, id as i64);
            lua::lua_pushinteger(state, step as i64);
            lua::lua_pushcclosure(state, reply_media_save, 2);
        }
        if !host::call(plugin, 2, 0, "media save") {
            unsafe { lua::lua_settop(state, top) };
            host::fail_and_stop(plugin);
            if media_saves().0.get(&id).is_some_and(|pending| pending.next == step) {
                continue;
            }
            return;
        }
        unsafe { lua::lua_settop(state, top) };
        return;
    }
}

pub fn has_media_save_handlers() -> bool {
    let _held = host::lock();
    host::plugins()
        .into_iter()
        .any(|plugin| unsafe { (*plugin).running() && !(*plugin).media_save_handlers.is_empty() })
}

pub fn resolve_media_save(save: MediaSave, done: MediaSaveDone) -> u64 {
    let _held = host::lock();
    let mut handlers = Vec::new();
    for plugin in host::plugins() {
        let plugin = unsafe { &*plugin };
        if plugin.running() {
            handlers.extend((0..plugin.media_save_handlers.len()).map(|index| (plugin.identifier().to_owned(), index)));
        }
    }
    let id = {
        let mut saves = media_saves();
        let id = saves.1;
        saves.1 += 1;
        saves.0.insert(
            id,
            PendingMediaSave {
                save,
                handlers,
                next: 0,
                url: None,
                album: None,
                done,
            },
        );
        id
    };
    advance_media_save(id);
    id
}

pub fn cancel_media_save(id: u64) {
    let _held = host::lock();
    media_saves().0.remove(&id);
}

pub fn has_outgoing_message_transforms() -> bool {
    let _held = host::lock();
    host::plugins()
        .into_iter()
        .any(|plugin| unsafe { (*plugin).running() && !(*plugin).outgoing_message_transforms.is_empty() })
}

pub fn transform_outgoing_message(channel: &str, operation: &str, content: &str) -> Option<String> {
    if content.len() > 20000 {
        return None;
    }
    let _held = host::lock();
    let mut transformed = content.as_bytes().to_vec();
    let mut changed = false;
    for plugin in host::plugins() {
        let references = {
            let plugin = unsafe { &*plugin };
            if !plugin.running() || plugin.outgoing_message_transforms.is_empty() {
                continue;
            }
            plugin.outgoing_message_transforms.clone()
        };
        for reference in references {
            if !unsafe { (*plugin).running() } {
                break;
            }
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, reference);
                lua::push_bytes(state, &transformed);
                lua::lua_createtable(state, 0, 2);
                set_text(state, "channel_id", channel);
                set_text(state, "operation", operation);
            }
            if !host::call(plugin, 2, 1, "outgoing message transform") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                break;
            }
            if unsafe { lua::lua_type(state, -1) } == lua::TSTRING
                && let Some(value) = unsafe { lua::to_bytes(state, -1) }.filter(|value| value.len() <= 20000)
            {
                changed = changed || value != transformed.as_slice();
                transformed = value.to_vec();
            }
            unsafe { lua::lua_settop(state, top) };
        }
    }
    if !changed {
        return None;
    }
    String::from_utf8(transformed).ok()
}

const COMPOSER_STYLES: [&str; 13] = [
    "image",
    "bold",
    "italic",
    "underline",
    "strike",
    "code",
    "spoiler",
    "marker",
    "heading1",
    "heading2",
    "heading3",
    "subtext",
    "quote",
];

fn is_composer_image(url: &str) -> bool {
    url.len() <= 512 && (url.starts_with("https://cdn.discordapp.com/") || url.starts_with("https://media.discordapp.net/"))
}

fn utf16_offset(text: &[u8], byte_offset: usize) -> usize {
    std::str::from_utf8(&text[..byte_offset]).map_or(0, |prefix| prefix.encode_utf16().count())
}

pub fn composer_styles(text: &[u8]) -> Value {
    let mut result: Vec<Value> = Vec::new();
    if text.is_empty() || text.len() > 8192 || std::str::from_utf8(text).is_err() {
        return Value::Array(result);
    }
    let _held = host::lock();
    let channel = match crate::wire::ids::current_channel() {
        0 => String::new(),
        id => id.to_string(),
    };
    let guild = crate::lua::host::hooks::guild_of(&channel);
    for plugin in host::plugins() {
        let references = {
            let plugin = unsafe { &*plugin };
            if !plugin.running() || plugin.composer_decorators.is_empty() {
                continue;
            }
            plugin.composer_decorators.clone()
        };
        for reference in references {
            let state = unsafe { (*plugin).state() };
            let top = unsafe { lua::lua_gettop(state) };
            unsafe {
                lua::push_reference(state, reference);
                lua::push_bytes(state, text);
                lua::lua_createtable(state, 0, 2);
                crate::lua::host::hooks::set_optional(state, "channel_id", &channel);
                if let Some(guild) = &guild {
                    crate::lua::host::hooks::set_text(state, "guild_id", guild);
                }
            }
            if !host::call(plugin, 2, 1, "composer formatting") {
                unsafe { lua::lua_settop(state, top) };
                host::fail_and_stop(plugin);
                break;
            }
            if let Some(Value::Array(runs)) = unsafe { to_json(state, -1, 0) } {
                for run in runs.iter().take(128) {
                    if result.len() >= 256 {
                        break;
                    }
                    let (Some(start), Some(length), Some(style)) = (
                        run.get("start").and_then(Value::as_i64),
                        run.get("length").and_then(Value::as_i64),
                        run.get("style").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    let size = text.len() as i64;
                    if start < 1 || length < 1 || start > size || length > size - start + 1 || !COMPOSER_STYLES.contains(&style) {
                        continue;
                    }
                    let first = (start - 1) as usize;
                    let end = first + length as usize;
                    if (first > 0 && is_utf8_continuation(text[first])) || (end < text.len() && is_utf8_continuation(text[end])) {
                        continue;
                    }
                    let (from, to) = (utf16_offset(text, first), utf16_offset(text, end));
                    if style == "image" {
                        let Some(image) = run.get("image").and_then(Value::as_str).filter(|image| is_composer_image(image)) else {
                            continue;
                        };
                        result.push(json!({"start": start, "length": length, "from": from, "to": to, "style": style, "image": image}));
                        continue;
                    }
                    result.push(json!({"start": start, "length": length, "from": from, "to": to, "style": style}));
                }
            }
            unsafe { lua::lua_settop(state, top) };
            if result.len() >= 256 {
                return Value::Array(result);
            }
        }
    }
    Value::Array(result)
}

pub fn emit_audio_playback(change: crate::wire::playback::Change, playback: &crate::wire::playback::Playback) {
    let _held = host::lock();
    for plugin in host::plugins() {
        if !unsafe { (*plugin).running() } {
            continue;
        }
        for subscription in subscriptions(plugin, |callback| callback.event == Event::AudioPlayback) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 4);
                set_text(state, "state", change.name());
                set_text(state, "id", &playback.id);
                set_text(state, "url", &playback.url);
                set_text(state, "title", &playback.title);
            }
            if !host::call_or_stop(plugin, 1, 0, Event::AudioPlayback.value()) {
                break;
            }
        }
    }
}

pub fn emit_notification_reply(plugin_id: &str, channel: &str, message: &str, text: &str) {
    let _held = host::lock();
    for plugin in host::plugins() {
        if !unsafe { (*plugin).running() } || unsafe { (*plugin).identifier() } != plugin_id {
            continue;
        }
        for subscription in subscriptions(plugin, |callback| callback.event == Event::NotificationReply) {
            let Some(reference) = reference_of(plugin, subscription) else {
                continue;
            };
            let state = unsafe { (*plugin).state() };
            unsafe {
                lua::push_reference(state, reference);
                lua::lua_createtable(state, 0, 3);
                set_text(state, "channel_id", channel);
                if !message.is_empty() {
                    set_text(state, "message_id", message);
                }
                set_text(state, "text", text);
            }
            if !host::call_or_stop(plugin, 1, 0, Event::NotificationReply.value()) {
                break;
            }
        }
    }
}
