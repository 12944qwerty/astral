use super::cursor::Cursor;
use super::host_names;
use super::host_send;
use super::out::Out;
use super::tag::Tag;
use crate::lua::enums::MediaKind;

const CALL_HEADER: usize = 16;
const CALL_KIND: u8 = 1;
const MAX_FIELDS: u32 = 64;

fn is_media_save(frame: &[u8]) -> bool {
    let (Some(module), Some(method)) = (host_names::number("Media"), host_names::number("Media.save")) else {
        return false;
    };
    frame.len() >= CALL_HEADER
        && frame[0] == CALL_KIND
        && u16::from_le_bytes([frame[2], frame[3]]) == module
        && u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]) == u32::from(method)
}

fn arguments_end(frame: &[u8]) -> Option<usize> {
    let length = u32::from_le_bytes(frame.get(12..16)?.try_into().ok()?) as usize;
    let end = CALL_HEADER.checked_add(length)?;
    (end <= frame.len()).then_some(end)
}

pub(super) fn text_fields(frame: &[u8]) -> Option<Vec<(u16, String)>> {
    let end = arguments_end(frame)?;
    let mut cursor = Cursor::new(&frame[..end], CALL_HEADER);
    if cursor.read8() != Tag::Map as u8 {
        return None;
    }
    let count = cursor.read32();
    if count > MAX_FIELDS {
        return None;
    }
    let mut fields = Vec::new();
    for _ in 0..count {
        let key = cursor.read16();
        let tag = cursor.read8();
        if tag == Tag::String as u8 {
            let length = cursor.read32() as usize;
            fields.push((key, String::from_utf8_lossy(cursor.take(length)?).into_owned()));
        } else {
            cursor.skip_value(tag, 1);
        }
        if cursor.failed() {
            return None;
        }
    }
    Some(fields)
}

pub fn with_text_field(frame: &[u8], key: u16, value: &str) -> Option<Vec<u8>> {
    let end = arguments_end(frame)?;
    let mut cursor = Cursor::new(&frame[..end], CALL_HEADER);
    if cursor.read8() != Tag::Map as u8 {
        return None;
    }
    let count = cursor.read32();
    if count > MAX_FIELDS {
        return None;
    }
    let mut arguments = Out::default();
    arguments.put8(Tag::Map as u8);
    arguments.put32(count);
    let mut replaced = false;
    for _ in 0..count {
        let field_key = cursor.read16();
        let start = cursor.offset();
        let tag = cursor.read8();
        cursor.skip_value(tag, 1);
        if cursor.failed() {
            arguments.discard();
            return None;
        }
        arguments.put16(field_key);
        if field_key == key && tag == Tag::String as u8 {
            arguments.put_tag(Tag::String);
            arguments.put_string(value.as_bytes());
            replaced = true;
        } else {
            arguments.put(&frame[start..cursor.offset()]);
        }
    }
    let encoded = unsafe { core::slice::from_raw_parts(arguments.bytes, arguments.length) }.to_vec();
    let failed = arguments.failed != 0;
    arguments.discard();
    if !replaced || failed || cursor.offset() != end {
        return None;
    }
    let mut rebuilt = Vec::with_capacity(frame.len() + value.len());
    rebuilt.extend_from_slice(&frame[..12]);
    rebuilt.extend_from_slice(&u32::try_from(encoded.len()).ok()?.to_le_bytes());
    rebuilt.extend_from_slice(&encoded);
    rebuilt.extend_from_slice(&frame[end..]);
    Some(rebuilt)
}

fn kind_of(content_type: Option<&str>) -> MediaKind {
    if content_type.is_some_and(|content_type| content_type.starts_with("video/")) {
        MediaKind::Video
    } else {
        MediaKind::Image
    }
}

fn content_type_of(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "gif" => "image/gif",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => return None,
    })
}

fn replaced(frame: &[u8], url_key: u16, replacement: &str) -> Option<Vec<u8>> {
    let mut rebuilt = with_text_field(frame, url_key, replacement)?;
    let Some(content_type) = content_type_of(replacement) else {
        return Some(rebuilt);
    };
    if let Some(key) = host_names::number("contentType") {
        rebuilt = with_text_field(&rebuilt, key, content_type).unwrap_or(rebuilt);
    }
    if let (Some(key), Some(extension)) = (host_names::number("name"), content_type.split('/').nth(1)) {
        let extension = if extension == "quicktime" {
            "mov"
        } else if extension == "jpeg" {
            "jpg"
        } else {
            extension
        };
        rebuilt = with_text_field(&rebuilt, key, &format!("discord-media.{extension}")).unwrap_or(rebuilt);
    }
    Some(rebuilt)
}

fn resend(frame: &[u8], url_key: u16, url: &str) {
    let kind = kind_of(
        text_fields(frame)
            .and_then(|fields| {
                let content_type = host_names::number("contentType")?;
                fields.into_iter().find(|(key, _)| *key == content_type).map(|(_, value)| value)
            })
            .as_deref(),
    );
    let choice = crate::app::network::choose_saved_media(url, kind);
    let outgoing = choice
        .url
        .and_then(|replacement| replaced(frame, url_key, &replacement))
        .unwrap_or_else(|| frame.to_vec());
    let since_ms = crate::support::bridge::epoch_ms();
    if let Err(error) = host_send::send_frame("Media.save", &outgoing) {
        crate::support::log::log(
            crate::support::log::WARNING,
            "default",
            &format!("Failed to save media {url}: {error}"),
        );
        return;
    }
    if let Some(album) = choice.album {
        file_into_album(url, &album, since_ms);
    }
}

fn file_into_album(url: &str, album: &str, since_ms: i64) {
    let reply = crate::app::host::request(crate::app::host::Request::FileSavedMedia { album, since_ms });
    if !reply.flag() {
        crate::support::log::log(
            crate::support::log::WARNING,
            "default",
            &format!("Failed to file saved media {url} into album {album}"),
        );
    }
}

pub fn claimed(frame: &[u8]) -> bool {
    if !is_media_save(frame) || !crate::app::network::has_media_save_handlers() {
        return false;
    }
    let Some(url_key) = host_names::number("url") else { return false };
    let Some(url) = text_fields(frame).and_then(|fields| fields.into_iter().find(|(key, _)| *key == url_key).map(|(_, url)| url)) else {
        return false;
    };
    let frame = frame.to_vec();
    crate::support::executor::spawn(move || resend(&frame, url_key, &url));
    true
}
