use std::sync::{Mutex, PoisonError};

use super::host_names;
use super::host_send::{self, HostValue};

const CALL_HEADER: usize = 16;
const CALL_KIND: u8 = 1;
const PLAYER_TITLE: &str = "Voice Message";

#[derive(Clone, Default, PartialEq)]
pub struct Playback {
    pub id: String,
    pub url: String,
    pub title: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    Start,
    Pause,
    Stop,
    Finish,
}

impl Change {
    pub const fn name(self) -> &'static str {
        match self {
            Change::Start => "start",
            Change::Pause => "pause",
            Change::Stop => "stop",
            Change::Finish => "finish",
        }
    }
}

static CURRENT: Mutex<Option<Playback>> = Mutex::new(None);

fn current() -> std::sync::MutexGuard<'static, Option<Playback>> {
    CURRENT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn method_of(frame: &[u8]) -> Option<u16> {
    if frame.len() < CALL_HEADER || frame[0] != CALL_KIND {
        return None;
    }
    if u16::from_le_bytes([frame[2], frame[3]]) != host_names::number("Voice")? {
        return None;
    }
    u16::try_from(u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]])).ok()
}

fn is(method: u16, name: &str) -> bool {
    host_names::number(name) == Some(method)
}

fn started(frame: &[u8]) -> Playback {
    let fields = super::media_save::text_fields(frame).unwrap_or_default();
    let field = |name: &str| {
        let Some(key) = host_names::number(name) else {
            return String::new();
        };
        fields
            .iter()
            .find(|(field, _)| *field == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    Playback {
        id: field("id"),
        url: field("source"),
        title: field("title"),
    }
}

pub fn transition(frame: &[u8]) -> Option<(Change, Playback)> {
    let method = method_of(frame)?;
    let mut current = current();
    if is(method, "Voice.playStart") {
        let playback = started(frame);
        if current.as_ref() == Some(&playback) {
            return None;
        }
        *current = Some(playback.clone());
        return Some((Change::Start, playback));
    }
    if is(method, "Voice.playPause") {
        return current.clone().map(|playback| (Change::Pause, playback));
    }
    if is(method, "Voice.playStop") {
        return current.take().map(|playback| (Change::Stop, playback));
    }
    if is(method, "Voice.clearNowPlaying") {
        return current.take().map(|playback| (Change::Finish, playback));
    }
    None
}

pub fn observe(frame: &[u8]) {
    let Some((change, playback)) = transition(frame) else { return };
    crate::support::executor::spawn(move || crate::lua::host::events::emit_audio_playback(change, &playback));
}

pub fn play(url: &str, id: &str, title: &str) -> Result<(), String> {
    let title = if title.is_empty() { PLAYER_TITLE } else { title };
    host_send::call(
        "Voice.playStart",
        vec![
            ("id".to_owned(), HostValue::Text(id.to_owned())),
            ("title".to_owned(), HostValue::Text(title.to_owned())),
            ("source".to_owned(), HostValue::Text(url.to_owned())),
        ],
    )?;
    let playback = Playback {
        id: id.to_owned(),
        url: url.to_owned(),
        title: title.to_owned(),
    };
    *current() = Some(playback.clone());
    crate::support::executor::spawn(move || crate::lua::host::events::emit_audio_playback(Change::Start, &playback));
    Ok(())
}
