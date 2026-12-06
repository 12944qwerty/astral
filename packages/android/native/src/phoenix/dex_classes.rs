use std::io::Read;
use std::path::Path;

const STRING_IDS: usize = 0x3c;
const TYPE_IDS: usize = 0x44;
const CLASS_DEFS_SIZE: usize = 0x60;
const CLASS_DEFS: usize = 0x64;
const CLASS_DEF_SIZE: usize = 32;

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
}

fn string_at(bytes: &[u8], index: usize) -> Option<&str> {
    let offset = word(bytes, word(bytes, STRING_IDS)? + index * 4)?;
    let mut at = offset;
    while *bytes.get(at)? & 0x80 != 0 {
        at += 1;
    }
    let start = at + 1;
    let length = bytes.get(start..)?.iter().position(|byte| *byte == 0)?;
    std::str::from_utf8(&bytes[start..start + length]).ok()
}

fn descriptor_name(descriptor: &str) -> Option<String> {
    let inner = descriptor.strip_prefix('L')?.strip_suffix(';')?;
    Some(inner.replace('/', "."))
}

pub fn class_names(dex: &[u8]) -> Vec<String> {
    let (Some(count), Some(definitions), Some(types)) = (
        word(dex, CLASS_DEFS_SIZE),
        word(dex, CLASS_DEFS),
        word(dex, TYPE_IDS),
    ) else {
        return Vec::new();
    };
    (0..count)
        .filter_map(|index| {
            let type_index = word(dex, definitions + index * CLASS_DEF_SIZE)?;
            let descriptor_index = word(dex, types + type_index * 4)?;
            descriptor_name(string_at(dex, descriptor_index)?)
        })
        .collect()
}

fn dex_number(name: &str) -> Option<u32> {
    let middle = name.strip_prefix("classes")?.strip_suffix(".dex")?;
    if middle.is_empty() {
        Some(1)
    } else {
        middle.parse().ok()
    }
}

fn short_part(part: &str) -> bool {
    let mut characters = part.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && part.len() <= 3
        && characters.all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

pub fn is_obfuscated(name: &str) -> bool {
    name.split_once('.')
        .is_some_and(|(package, class)| short_part(package) && short_part(class))
}

pub fn obfuscated_classes(apk: &Path) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(apk).map_err(|error| format!("{}: {error}", apk.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut dex_files: Vec<(u32, usize)> = (0..archive.len())
        .filter_map(|index| {
            let entry = archive.by_index(index).ok()?;
            let number = dex_number(&entry.name().ok()?)?;
            Some((number, index))
        })
        .collect();
    dex_files.sort_unstable();
    let mut names = Vec::new();
    for (_, index) in dex_files {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        let mut dex = Vec::new();
        entry
            .read_to_end(&mut dex)
            .map_err(|error| error.to_string())?;
        names.extend(
            class_names(&dex)
                .into_iter()
                .filter(|name| is_obfuscated(name)),
        );
    }
    Ok(names)
}

pub fn apk_key(apk: &Path) -> String {
    let Ok(metadata) = std::fs::metadata(apk) else {
        return String::new();
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis());
    format!("{modified}-{}", metadata.len())
}
