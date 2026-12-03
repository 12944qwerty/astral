use super::cursor::Cursor;
use super::properties;
use super::tag::Tag;

const MAX_PROPS: u32 = 128;
const EVENT_MAP: u8 = 8;

pub fn event_value(bytes: &[u8]) -> Option<f64> {
    let wanted = properties::current().value;
    let mut cursor = Cursor::new(bytes, 0);
    if bytes.len() < 5 || cursor.read8() != EVENT_MAP {
        return None;
    }
    let count = cursor.read32();
    if count > MAX_PROPS {
        return None;
    }
    let mut found = None;
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let key = cursor.read16();
        let tag = cursor.read8();
        if key != wanted {
            cursor.skip_value(tag, 0);
            continue;
        }
        if found.is_some() {
            return None;
        }
        let number = match Tag::parse(tag) {
            Some(Tag::Int) => f64::from(cursor.read32() as i32),
            Some(Tag::Long) => i64::from_le_bytes(cursor.take(8)?.try_into().ok()?) as f64,
            Some(Tag::Double) => f64::from_le_bytes(cursor.take(8)?.try_into().ok()?),
            _ => return None,
        };
        found = Some(number);
    }
    let number = found?;
    (!cursor.failed() && cursor.offset() == bytes.len() && number.is_finite()).then_some(number)
}

pub fn event_text(bytes: &[u8]) -> Option<String> {
    let current = properties::current();
    let mut cursor = Cursor::new(bytes, 0);
    if bytes.len() < 5 || cursor.read8() != EVENT_MAP {
        return None;
    }
    let count = cursor.read32();
    if count > MAX_PROPS {
        return None;
    }
    for _ in 0..count {
        if cursor.failed() {
            return None;
        }
        let key = cursor.read16();
        let tag = cursor.read8();
        if (key == current.value || key == current.text) && Tag::parse(tag) == Some(Tag::String) {
            let length = cursor.read32() as usize;
            return Some(String::from_utf8_lossy(cursor.take(length)?).into_owned());
        }
        cursor.skip_value(tag, 0);
    }
    None
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_event_value(bytes: *const u8, length: usize, value: *mut f64) -> core::ffi::c_int {
    if bytes.is_null() || value.is_null() {
        return 0;
    }
    match event_value(unsafe { core::slice::from_raw_parts(bytes, length) }) {
        Some(number) => {
            unsafe { *value = number };
            1
        }
        None => 0,
    }
}
