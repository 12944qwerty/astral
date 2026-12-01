#[derive(Clone, Copy)]
struct Field {
    number: u32,
    wire: u8,
    start: usize,
    value: u64,
    payload_start: usize,
    payload_end: usize,
    end: usize,
}

const MAX_FIELD_NUMBER: u64 = (1 << 29) - 1;
const MAX_PATH_DEPTH: usize = 16;
const MAX_VARINT_BYTES: usize = 10;
const MAX_VARINT_FINAL_BYTE: u8 = 1;
const WIRE_TYPE_VARINT: u8 = 0;
const WIRE_TYPE_FIXED64: u8 = 1;
const WIRE_TYPE_LENGTH_DELIMITED: u8 = 2;
const WIRE_TYPE_FIXED32: u8 = 5;

fn read_varint(bytes: &[u8], mut position: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for index in 0..MAX_VARINT_BYTES {
        let byte = *bytes.get(position)?;
        position += 1;
        if index == MAX_VARINT_BYTES - 1 && byte > MAX_VARINT_FINAL_BYTE {
            return None;
        }
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Some((value, position));
        }
    }
    None
}

fn read_field(bytes: &[u8], start: usize) -> Option<Field> {
    let (key, after_key) = read_varint(bytes, start)?;
    let number = key >> 3;
    let wire = (key & 7) as u8;
    if number == 0 || number > MAX_FIELD_NUMBER {
        return None;
    }
    let (value, payload_start, payload_end, end) = match wire {
        WIRE_TYPE_VARINT => {
            let (value, end) = read_varint(bytes, after_key)?;
            (value, end, end, end)
        }
        WIRE_TYPE_FIXED64 => {
            let end = after_key.checked_add(8)?;
            (0, end, end, end)
        }
        WIRE_TYPE_LENGTH_DELIMITED => {
            let (length, payload_start) = read_varint(bytes, after_key)?;
            let length = usize::try_from(length).ok()?;
            let end = payload_start.checked_add(length)?;
            if end > bytes.len() {
                return None;
            }
            (0, payload_start, end, end)
        }
        WIRE_TYPE_FIXED32 => {
            let end = after_key.checked_add(4)?;
            (0, end, end, end)
        }
        _ => return None,
    };
    (end <= bytes.len()).then_some(Field {
        number: number as u32,
        wire,
        start,
        value,
        payload_start,
        payload_end,
        end,
    })
}

fn write_varint(output: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        output.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    output.push(value as u8);
}

fn write_varint_field(output: &mut Vec<u8>, field: u32, value: u64) {
    write_varint(output, u64::from(field) << 3);
    write_varint(output, value);
}

fn set_varint(bytes: &[u8], number: u32, value: u64) -> Option<(Vec<u8>, bool, bool)> {
    let mut output = Vec::with_capacity(bytes.len() + 5);
    let mut position = 0;
    let mut found = false;
    let mut changed = false;
    while position < bytes.len() {
        let field = read_field(bytes, position)?;
        if field.number == number {
            found = true;
            if field.wire == 0 && field.value == value {
                output.extend_from_slice(&bytes[field.start..field.end]);
            } else {
                write_varint_field(&mut output, number, value);
                changed = true;
            }
        } else {
            output.extend_from_slice(&bytes[field.start..field.end]);
        }
        position = field.end;
    }
    if !found {
        write_varint_field(&mut output, number, value);
        changed = true;
    }
    Some((output, changed, true))
}

fn write_message(output: &mut Vec<u8>, field: u32, payload: &[u8]) {
    write_varint(output, (u64::from(field) << 3) | u64::from(WIRE_TYPE_LENGTH_DELIMITED));
    write_varint(output, payload.len() as u64);
    output.extend_from_slice(payload);
}

fn set_varint_path(bytes: &[u8], path: &[u32], depth: usize, create: bool, value: u64) -> Option<(Vec<u8>, bool, bool)> {
    let (number, children) = path.split_first()?;
    if depth >= MAX_PATH_DEPTH {
        return None;
    }
    if children.is_empty() {
        return set_varint(bytes, *number, value);
    }
    let mut output = Vec::with_capacity(bytes.len() + 16);
    let mut position = 0;
    let mut found = false;
    let mut changed = false;
    while position < bytes.len() {
        let field = read_field(bytes, position)?;
        if field.number == *number && field.wire == 2 {
            found = true;
            let payload = &bytes[field.payload_start..field.payload_end];
            let (updated, child_changed, _) = set_varint_path(payload, children, depth + 1, create, value)?;
            if child_changed {
                write_varint(&mut output, (u64::from(*number) << 3) | 2);
                write_varint(&mut output, updated.len() as u64);
                output.extend_from_slice(&updated);
                changed = true;
            } else {
                output.extend_from_slice(&bytes[field.start..field.end]);
            }
        } else {
            output.extend_from_slice(&bytes[field.start..field.end]);
        }
        position = field.end;
    }
    if !found && create {
        let (created, _, _) = set_varint_path(&[], children, depth + 1, create, value)?;
        write_message(&mut output, *number, &created);
        return Some((output, true, true));
    }
    Some((output, changed, found))
}

pub fn set_bool_path_bytes(bytes: &[u8], path: &[u32]) -> Option<(Vec<u8>, bool, bool)> {
    set_varint_path_checked(bytes, path, false, 1)
}

pub fn set_bool_path_created(bytes: &[u8], path: &[u32]) -> Option<(Vec<u8>, bool, bool)> {
    set_varint_path_checked(bytes, path, true, 1)
}

pub fn set_varint_path_created(bytes: &[u8], path: &[u32], value: u64) -> Option<(Vec<u8>, bool, bool)> {
    set_varint_path_checked(bytes, path, true, value)
}

pub fn valid_path(path: &[u32]) -> bool {
    !path.is_empty() && path.len() <= MAX_PATH_DEPTH && !path.contains(&0) && path.iter().all(|field| u64::from(*field) <= MAX_FIELD_NUMBER)
}

fn set_varint_path_checked(bytes: &[u8], path: &[u32], create: bool, value: u64) -> Option<(Vec<u8>, bool, bool)> {
    if !valid_path(path) {
        return None;
    }
    set_varint_path(bytes, path, 0, create, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_field(output: &mut Vec<u8>, field: u32, value: &[u8]) {
        write_varint(output, (u64::from(field) << 3) | u64::from(WIRE_TYPE_LENGTH_DELIMITED));
        write_varint(output, value.len() as u64);
        output.extend_from_slice(value);
    }

    #[test]
    fn creates_missing_parents_only_when_asked() {
        let mut appearance = Vec::new();
        write_varint(&mut appearance, 9 << 3);
        write_varint(&mut appearance, 2);
        let mut input = Vec::new();
        bytes_field(&mut input, 13, &appearance);
        let (unchanged, changed, found) = set_bool_path_bytes(&input, &[13, 10, 1]).expect("protobuf path");
        assert!(!changed && found);
        assert_eq!(unchanged, input);
        let (updated, changed, found) = set_bool_path_created(&input, &[13, 10, 1]).expect("protobuf path");
        assert!(changed && found);
        let mut expected_appearance = appearance.clone();
        bytes_field(&mut expected_appearance, 10, &[8, 1]);
        let mut expected = Vec::new();
        bytes_field(&mut expected, 13, &expected_appearance);
        assert_eq!(updated, expected);
    }

    #[test]
    fn writes_boolean_to_every_repeated_nested_message() {
        let mut first_settings = Vec::new();
        write_varint(&mut first_settings, 8);
        write_varint(&mut first_settings, 0);
        let mut first_entry = Vec::new();
        bytes_field(&mut first_entry, 2, &first_settings);
        let mut second_entry = Vec::new();
        bytes_field(&mut second_entry, 2, &[]);
        let mut guilds = Vec::new();
        bytes_field(&mut guilds, 1, &first_entry);
        bytes_field(&mut guilds, 1, &second_entry);
        let mut input = Vec::new();
        bytes_field(&mut input, 3, &guilds);
        let (updated, changed, found) = set_bool_path_bytes(&input, &[3, 1, 2, 13]).expect("protobuf path");
        assert!(changed);
        assert!(found);
        let mut expected_first_settings = vec![8, 0];
        write_varint_field(&mut expected_first_settings, 13, 1);
        let mut expected_first_entry = Vec::new();
        bytes_field(&mut expected_first_entry, 2, &expected_first_settings);
        let mut expected_second_entry = Vec::new();
        bytes_field(&mut expected_second_entry, 2, &[104, 1]);
        let mut expected_guilds = Vec::new();
        bytes_field(&mut expected_guilds, 1, &expected_first_entry);
        bytes_field(&mut expected_guilds, 1, &expected_second_entry);
        let mut expected = Vec::new();
        bytes_field(&mut expected, 3, &expected_guilds);
        assert_eq!(updated, expected);
    }

    #[test]
    fn reports_missing_parent_without_inserting_a_phantom_message() {
        let input = [8, 1];
        let (updated, changed, found) = set_bool_path_bytes(&input, &[13, 14]).expect("protobuf path");
        assert_eq!(updated, input);
        assert!(!changed);
        assert!(!found);
    }

    #[test]
    fn rejects_malformed_fields_and_paths() {
        assert!(set_bool_path_bytes(&[0], &[13]).is_none());
        assert!(set_bool_path_bytes(&[0x80], &[13]).is_none());
        assert!(set_bool_path_bytes(&[], &[]).is_none());
    }
}
