use std::collections::BTreeMap;
use std::fmt::Write;

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const LENGTH: u8 = 2;
const FIXED32: u8 = 5;
const MAXIMUM_FRAMES: usize = 32;
const MAXIMUM_OTHER_THREADS: usize = 12;
const OTHER_THREAD_FRAMES: usize = 4;

const TOMBSTONE_TID: u32 = 6;
const TOMBSTONE_SIGNAL: u32 = 10;
const TOMBSTONE_ABORT: u32 = 14;
const TOMBSTONE_CAUSES: u32 = 15;
const TOMBSTONE_THREADS: u32 = 16;
const TOMBSTONE_MAPPINGS: u32 = 17;
const SIGNAL_NAME: u32 = 2;
const SIGNAL_CODE_NAME: u32 = 4;
const SIGNAL_HAS_FAULT: u32 = 8;
const SIGNAL_FAULT_ADDRESS: u32 = 9;
const CAUSE_DESCRIPTION: u32 = 1;
const MAP_KEY: u32 = 1;
const MAP_VALUE: u32 = 2;
const THREAD_ID: u32 = 1;
const THREAD_NAME: u32 = 2;
const THREAD_FRAMES: u32 = 4;
const FRAME_REL_PC: u32 = 1;
const FRAME_FUNCTION: u32 = 4;
const FRAME_OFFSET: u32 = 5;
const FRAME_FILE: u32 = 6;
const MAPPING_BEGIN: u32 = 1;
const MAPPING_END: u32 = 2;
const MAPPING_OFFSET: u32 = 3;
const MAPPING_READ: u32 = 4;
const MAPPING_WRITE: u32 = 5;
const MAPPING_EXECUTE: u32 = 6;
const MAPPING_NAME: u32 = 7;

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn fields(bytes: &[u8]) -> Vec<(u32, Value<'_>)> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some(key) = varint(bytes, &mut at) else {
            break;
        };
        let number = u32::try_from(key >> 3).unwrap_or(0);
        let value = match (key & 0x7) as u8 {
            VARINT => varint(bytes, &mut at).map(Value::Number),
            FIXED64 => bytes.get(at..at + 8).map(|raw| {
                at += 8;
                Value::Number(u64::from_le_bytes(raw.try_into().unwrap_or_default()))
            }),
            FIXED32 => bytes.get(at..at + 4).map(|raw| {
                at += 4;
                Value::Number(u64::from(u32::from_le_bytes(
                    raw.try_into().unwrap_or_default(),
                )))
            }),
            LENGTH => varint(bytes, &mut at).and_then(|length| {
                let end = at.checked_add(usize::try_from(length).ok()?)?;
                let slice = bytes.get(at..end)?;
                at = end;
                Some(Value::Bytes(slice))
            }),
            _ => None,
        };
        let Some(value) = value else { break };
        found.push((number, value));
    }
    found
}

fn number(fields: &[(u32, Value)], wanted: u32) -> u64 {
    fields
        .iter()
        .find_map(|(field, value)| match value {
            Value::Number(number) if *field == wanted => Some(*number),
            _ => None,
        })
        .unwrap_or(0)
}

fn text(fields: &[(u32, Value)], wanted: u32) -> String {
    fields
        .iter()
        .find_map(|(field, value)| match value {
            Value::Bytes(bytes) if *field == wanted => Some(String::from_utf8_lossy(bytes)),
            _ => None,
        })
        .unwrap_or_default()
        .into_owned()
}

fn messages<'a>(fields: &[(u32, Value<'a>)], wanted: u32) -> Vec<&'a [u8]> {
    fields
        .iter()
        .filter_map(|(field, value)| match value {
            Value::Bytes(bytes) if *field == wanted => Some(*bytes),
            _ => None,
        })
        .collect()
}

struct Thread {
    name: String,
    frames: Vec<String>,
}

fn frame(bytes: &[u8]) -> String {
    let frame = fields(bytes);
    let function = text(&frame, FRAME_FUNCTION);
    let symbol = if function.is_empty() {
        String::new()
    } else {
        format!(" ({function}+{})", number(&frame, FRAME_OFFSET))
    };
    format!(
        "pc {:08x}  {}{symbol}",
        number(&frame, FRAME_REL_PC),
        text(&frame, FRAME_FILE)
    )
}

fn threads(tombstone: &[(u32, Value)]) -> BTreeMap<u64, Thread> {
    messages(tombstone, TOMBSTONE_THREADS)
        .into_iter()
        .filter_map(|entry| {
            let entry = fields(entry);
            let value = messages(&entry, MAP_VALUE).into_iter().next()?;
            let thread = fields(value);
            let id = match number(&entry, MAP_KEY) {
                0 => number(&thread, THREAD_ID),
                key => key,
            };
            let frames = messages(&thread, THREAD_FRAMES)
                .into_iter()
                .map(frame)
                .collect();
            Some((
                id,
                Thread {
                    name: text(&thread, THREAD_NAME),
                    frames,
                },
            ))
        })
        .collect()
}

fn mapping_at(tombstone: &[(u32, Value)], address: u64) -> Option<String> {
    messages(tombstone, TOMBSTONE_MAPPINGS)
        .into_iter()
        .map(fields)
        .find(|mapping| {
            (number(mapping, MAPPING_BEGIN)..number(mapping, MAPPING_END)).contains(&address)
        })
        .map(|mapping| {
            let flag = |field, letter| {
                if number(&mapping, field) == 0 {
                    '-'
                } else {
                    letter
                }
            };
            format!(
                "{:x}-{:x} {}{}{} offset {:x} {}",
                number(&mapping, MAPPING_BEGIN),
                number(&mapping, MAPPING_END),
                flag(MAPPING_READ, 'r'),
                flag(MAPPING_WRITE, 'w'),
                flag(MAPPING_EXECUTE, 'x'),
                number(&mapping, MAPPING_OFFSET),
                text(&mapping, MAPPING_NAME)
            )
        })
}

fn write_thread(report: &mut String, id: u64, thread: &Thread, limit: usize) {
    let _ = writeln!(report, "thread {id} \"{}\"", thread.name);
    for frame in thread.frames.iter().take(limit) {
        let _ = writeln!(report, "  {frame}");
    }
}

pub fn describe(bytes: &[u8]) -> Option<String> {
    let tombstone = fields(bytes);
    let signal = fields(messages(&tombstone, TOMBSTONE_SIGNAL).first()?);
    let tid = number(&tombstone, TOMBSTONE_TID);
    let mut report = format!(
        "{} {} on tid {tid}",
        text(&signal, SIGNAL_NAME),
        text(&signal, SIGNAL_CODE_NAME)
    );
    let fault =
        (number(&signal, SIGNAL_HAS_FAULT) != 0).then(|| number(&signal, SIGNAL_FAULT_ADDRESS));
    if let Some(address) = fault {
        let _ = write!(report, " at 0x{address:x}");
    }
    report.push('\n');
    let abort = text(&tombstone, TOMBSTONE_ABORT);
    if !abort.is_empty() {
        let _ = writeln!(report, "abort: {abort}");
    }
    for cause in messages(&tombstone, TOMBSTONE_CAUSES) {
        let _ = writeln!(report, "cause: {}", text(&fields(cause), CAUSE_DESCRIPTION));
    }
    if let Some(address) = fault {
        let mapping = mapping_at(&tombstone, address).unwrap_or_else(|| "unmapped".to_owned());
        let _ = writeln!(report, "fault mapping: {mapping}");
    }
    let threads = threads(&tombstone);
    if let Some(thread) = threads.get(&u64::from(u32::try_from(tid).unwrap_or(0))) {
        write_thread(&mut report, tid, thread, MAXIMUM_FRAMES);
    }
    for (id, thread) in threads
        .iter()
        .filter(|(id, _)| **id != tid)
        .take(MAXIMUM_OTHER_THREADS)
    {
        write_thread(&mut report, *id, thread, OTHER_THREAD_FRAMES);
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::describe;

    fn key(field: u32, wire: u8) -> Vec<u8> {
        encode(u64::from(field << 3) | u64::from(wire))
    }

    fn encode(mut value: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                bytes.push(byte);
                return bytes;
            }
            bytes.push(byte | 0x80);
        }
    }

    fn number(field: u32, value: u64) -> Vec<u8> {
        [key(field, 0), encode(value)].concat()
    }

    fn message(field: u32, body: &[u8]) -> Vec<u8> {
        [key(field, 2), encode(body.len() as u64), body.to_vec()].concat()
    }

    fn thread(id: u64, name: &str, file: &str) -> Vec<u8> {
        let frame = [number(1, 0x1234), message(6, file.as_bytes())].concat();
        let body = [
            number(1, id),
            message(2, name.as_bytes()),
            message(4, &frame),
        ]
        .concat();
        message(16, &[number(1, id), message(2, &body)].concat())
    }

    #[test]
    fn puts_the_faulting_thread_and_mapping_first() {
        let signal = [
            message(2, b"SIGBUS"),
            message(4, b"BUS_ADRERR"),
            number(8, 1),
            number(9, 0x7000),
        ]
        .concat();
        let mapping = [
            number(1, 0x6000),
            number(2, 0x8000),
            number(4, 1),
            message(7, b"/data/app/libastral.so"),
        ]
        .concat();
        let tombstone = [
            number(6, 42),
            message(10, &signal),
            thread(7, "idle", "libc.so"),
            thread(42, "astral-wire", "libastral.so"),
            message(17, &mapping),
        ]
        .concat();
        let report = describe(&tombstone).unwrap();
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[0], "SIGBUS BUS_ADRERR on tid 42 at 0x7000");
        assert_eq!(
            lines[1],
            "fault mapping: 6000-8000 r-- offset 0 /data/app/libastral.so"
        );
        assert_eq!(lines[2], "thread 42 \"astral-wire\"");
        assert_eq!(lines[3], "  pc 00001234  libastral.so");
        assert_eq!(lines[4], "thread 7 \"idle\"");
    }

    #[test]
    fn rejects_bytes_that_are_not_a_tombstone() {
        assert!(describe(b"not a tombstone").is_none());
    }
}
