use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;

const AR_MAGIC: &[u8] = b"!<arch>\n";
const DEBIAN_BINARY: &[u8] = b"2.0\n";
const TAR_BLOCK: usize = 512;
const TAR_NAME: usize = 100;
const TAR_PREFIX: usize = 155;
const DIRECTORY_MODE: u32 = 0o755;
const FILE_MODE: u32 = 0o644;
const EXECUTABLE_MODE: u32 = 0o755;

pub struct Entry {
    pub path: String,
    pub contents: Option<Vec<u8>>,
    pub executable: bool,
}

fn octal(field: &mut [u8], value: u64) {
    let text = format!("{value:0width$o}", width = field.len() - 1);
    field[..text.len()].copy_from_slice(text.as_bytes());
}

fn split_name(path: &str) -> Result<(&str, &str), String> {
    if path.len() <= TAR_NAME {
        return Ok(("", path));
    }
    path.char_indices()
        .filter(|(_, character)| *character == '/')
        .map(|(index, _)| (&path[..index], &path[index + 1..]))
        .find(|(prefix, name)| prefix.len() <= TAR_PREFIX && name.len() <= TAR_NAME)
        .ok_or_else(|| format!("{path} is too long for a tar header"))
}

fn tar_header(entry: &Entry, modified: u64) -> Result<[u8; TAR_BLOCK], String> {
    let directory = entry.contents.is_none();
    let trimmed = entry.path.trim_matches('/').trim_start_matches('.');
    let path = if directory && trimmed.is_empty() {
        "./".to_owned()
    } else if directory {
        format!("./{}/", trimmed.trim_start_matches('/'))
    } else {
        format!("./{}", entry.path)
    };
    let (prefix, name) = split_name(&path)?;
    let mode = match (directory, entry.executable) {
        (true, _) => DIRECTORY_MODE,
        (false, true) => EXECUTABLE_MODE,
        (false, false) => FILE_MODE,
    };
    let size = entry.contents.as_ref().map_or(0, Vec::len) as u64;
    let mut header = [0u8; TAR_BLOCK];
    header[..name.len()].copy_from_slice(name.as_bytes());
    octal(&mut header[100..108], u64::from(mode));
    octal(&mut header[108..116], 0);
    octal(&mut header[116..124], 0);
    octal(&mut header[124..136], size);
    octal(&mut header[136..148], modified);
    header[156] = if directory { b'5' } else { b'0' };
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    header[265..269].copy_from_slice(b"root");
    header[297..301].copy_from_slice(b"root");
    header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    header[148..156].fill(b' ');
    let checksum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let text = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(text.as_bytes());
    Ok(header)
}

pub fn tar_gz(entries: &[Entry], modified: u64) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    let root = Entry {
        path: ".".into(),
        contents: None,
        executable: false,
    };
    let mut write = |bytes: &[u8]| encoder.write_all(bytes).map_err(|error| error.to_string());
    write(&tar_header(&root, modified)?)?;
    for entry in entries {
        write(&tar_header(entry, modified)?)?;
        if let Some(contents) = &entry.contents {
            write(contents)?;
            write(&vec![
                0u8;
                contents.len().next_multiple_of(TAR_BLOCK)
                    - contents.len()
            ])?;
        }
    }
    write(&[0u8; TAR_BLOCK * 2])?;
    encoder.finish().map_err(|error| error.to_string())
}

fn ar_member(archive: &mut Vec<u8>, name: &str, contents: &[u8], modified: u64) {
    let header = format!(
        "{name:<16}{modified:<12}{:<6}{:<6}{:<8}{:<10}`\n",
        0,
        0,
        "100644",
        contents.len()
    );
    archive.extend_from_slice(header.as_bytes());
    archive.extend_from_slice(contents);
    if contents.len() % 2 == 1 {
        archive.push(b'\n');
    }
}

pub fn deb(control: &[Entry], data: &[Entry], modified: u64) -> Result<Vec<u8>, String> {
    let mut archive = AR_MAGIC.to_vec();
    ar_member(&mut archive, "debian-binary", DEBIAN_BINARY, modified);
    ar_member(
        &mut archive,
        "control.tar.gz",
        &tar_gz(control, modified)?,
        modified,
    );
    ar_member(
        &mut archive,
        "data.tar.gz",
        &tar_gz(data, modified)?,
        modified,
    );
    Ok(archive)
}

fn walk(root: &Path, directory: &Path, entries: &mut Vec<Entry>) -> Result<(), String> {
    let mut children: Vec<PathBuf> = std::fs::read_dir(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    children.sort();
    for child in children {
        let relative = child
            .strip_prefix(root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .into_owned();
        if child.is_dir() {
            entries.push(Entry {
                path: relative,
                contents: None,
                executable: false,
            });
            walk(root, &child, entries)?;
        } else {
            let contents =
                std::fs::read(&child).map_err(|error| format!("{}: {error}", child.display()))?;
            let executable = is_executable(&child);
            entries.push(Entry {
                path: relative,
                contents: Some(contents),
                executable,
            });
        }
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

pub fn tree(root: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    walk(root, root, &mut entries)?;
    Ok(entries)
}

pub fn with_prefix(prefix: &str, entries: Vec<Entry>) -> Vec<Entry> {
    let mut parts = Vec::new();
    let mut prefixed: Vec<Entry> = prefix
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            parts.push(part);
            Entry {
                path: parts.join("/"),
                contents: None,
                executable: false,
            }
        })
        .collect();
    let base = parts.join("/");
    prefixed.extend(entries.into_iter().map(|entry| Entry {
        path: if base.is_empty() {
            entry.path
        } else {
            format!("{base}/{}", entry.path)
        },
        ..entry
    }));
    prefixed
}
