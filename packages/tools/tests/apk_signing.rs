use std::io::{Read, Write};

use astral_tools::apk_signing::{debug_key_in, sign_v2, verify};
use zip::write::SimpleFileOptions;

const BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";

fn unsigned_apk() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("classes.dex", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(&vec![7u8; 3 << 20]).unwrap();
    writer
        .start_file("AndroidManifest.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"manifest").unwrap();
    writer.finish().unwrap().into_inner()
}

fn key_directory(name: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("astral-apk-signing-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    directory
}

#[test]
fn signed_apk_keeps_its_entries_and_carries_a_v2_block() {
    let directory = key_directory("entries");
    let key = debug_key_in(&directory).unwrap();
    let unsigned = unsigned_apk();
    let signed = sign_v2(&unsigned, &key).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(signed.clone())).unwrap();
    let mut manifest = String::new();
    archive
        .by_name("AndroidManifest.xml")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    assert_eq!(manifest, "manifest");
    let end = signed.len() - 22;
    let directory_offset =
        u32::from_le_bytes(signed[end + 16..end + 20].try_into().unwrap()) as usize;
    assert_eq!(
        &signed[directory_offset - 16..directory_offset],
        BLOCK_MAGIC
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn debug_key_is_created_once_and_reused() {
    let directory = key_directory("reuse");
    let first = sign_v2(&unsigned_apk(), &debug_key_in(&directory).unwrap()).unwrap();
    let certificate = std::fs::read(directory.join("android-debug-certificate.der")).unwrap();
    let second = sign_v2(&unsigned_apk(), &debug_key_in(&directory).unwrap()).unwrap();
    assert_eq!(
        certificate,
        std::fs::read(directory.join("android-debug-certificate.der")).unwrap()
    );
    assert!(
        first
            .windows(certificate.len())
            .any(|window| window == certificate.as_slice())
    );
    assert!(
        second
            .windows(certificate.len())
            .any(|window| window == certificate.as_slice())
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn verify_accepts_a_signed_apk_and_names_its_certificate() {
    let directory = key_directory("verify");
    let signed = sign_v2(&unsigned_apk(), &debug_key_in(&directory).unwrap()).unwrap();
    let certificate = std::fs::read(directory.join("android-debug-certificate.der")).unwrap();
    let expected = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&certificate));
    assert_eq!(verify(&signed).unwrap(), vec![expected]);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn verify_rejects_changed_contents_and_unsigned_apks() {
    let directory = key_directory("tamper");
    let mut signed = sign_v2(&unsigned_apk(), &debug_key_in(&directory).unwrap()).unwrap();
    signed[100] ^= 1;
    assert!(verify(&signed).unwrap_err().contains("do not match"));
    assert!(
        verify(&unsigned_apk())
            .unwrap_err()
            .contains("no v2 or v3 signature")
    );
    let _ = std::fs::remove_dir_all(directory);
}
