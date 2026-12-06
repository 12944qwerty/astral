use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use sha2::{Digest, Sha256};

use crate::flags::environment;

const CHUNK_SIZE: usize = 1 << 20;
const SIGNATURE_V2: u32 = 0x7109_871a;
const ECDSA_WITH_SHA256: u32 = 0x0201;
const BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
const END_OF_DIRECTORY: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const END_OF_DIRECTORY_SIZE: usize = 22;
const DIRECTORY_SIZE_FIELD: usize = 12;
const DIRECTORY_OFFSET_FIELD: usize = 16;
const COMMENT_LIMIT: usize = 0xffff;
const CERTIFICATE_NAME: &str = "astral debug";
const NOT_BEFORE: &[u8] = b"250101000000Z";
const NOT_AFTER: &[u8] = b"20750101000000Z";

const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const INTEGER: u8 = 0x02;
const BIT_STRING: u8 = 0x03;
const UTF8_STRING: u8 = 0x0c;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;
const EXPLICIT_VERSION: u8 = 0xa0;
const X509_V3: &[u8] = &[0x02, 0x01, 0x02];
const ECDSA_SHA256_OID: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
const EC_PUBLIC_KEY_OID: &[u8] = &[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const PRIME256V1_OID: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const COMMON_NAME_OID: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];

pub struct DebugKey {
    pair: EcdsaKeyPair,
    certificate: Vec<u8>,
    public_key_info: Vec<u8>,
}

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut encoded = vec![tag];
    let length = content.len();
    if length < 0x80 {
        encoded.push(length as u8);
    } else {
        let bytes: Vec<u8> = length
            .to_be_bytes()
            .into_iter()
            .skip_while(|byte| *byte == 0)
            .collect();
        encoded.push(0x80 | bytes.len() as u8);
        encoded.extend(bytes);
    }
    encoded.extend_from_slice(content);
    encoded
}

fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    der(SEQUENCE, &parts.concat())
}

fn bit_string(bytes: &[u8]) -> Vec<u8> {
    der(BIT_STRING, &[&[0u8][..], bytes].concat())
}

fn name() -> Vec<u8> {
    let attribute = sequence(&[
        COMMON_NAME_OID,
        &der(UTF8_STRING, CERTIFICATE_NAME.as_bytes()),
    ]);
    sequence(&[&der(SET, &attribute)])
}

fn public_key_info(public_key: &[u8]) -> Vec<u8> {
    sequence(&[
        &sequence(&[EC_PUBLIC_KEY_OID, PRIME256V1_OID]),
        &bit_string(public_key),
    ])
}

fn serial_number(random: &SystemRandom) -> Result<Vec<u8>, String> {
    let mut serial = [0u8; 8];
    random
        .fill(&mut serial)
        .map_err(|_| "Failed to draw a certificate serial number".to_owned())?;
    serial[0] = (serial[0] & 0x7f) | 0x01;
    Ok(der(INTEGER, &serial))
}

fn self_signed_certificate(pair: &EcdsaKeyPair, random: &SystemRandom) -> Result<Vec<u8>, String> {
    let algorithm = sequence(&[ECDSA_SHA256_OID]);
    let issuer = name();
    let validity = sequence(&[
        &der(UTC_TIME, NOT_BEFORE),
        &der(GENERALIZED_TIME, NOT_AFTER),
    ]);
    let to_be_signed = sequence(&[
        &der(EXPLICIT_VERSION, X509_V3),
        &serial_number(random)?,
        &algorithm,
        &issuer,
        &validity,
        &issuer,
        &public_key_info(pair.public_key().as_ref()),
    ]);
    let signature = pair
        .sign(random, &to_be_signed)
        .map_err(|_| "Failed to sign the debug certificate".to_owned())?;
    Ok(sequence(&[
        &to_be_signed,
        &algorithm,
        &bit_string(signature.as_ref()),
    ]))
}

fn key_directory() -> PathBuf {
    PathBuf::from(environment("HOME")).join(".config/astral")
}

fn read_or_create(
    path: &Path,
    create: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = std::fs::read(path) {
        return Ok(bytes);
    }
    let bytes = create()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    std::fs::write(path, &bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(bytes)
}

pub fn debug_key() -> Result<DebugKey, String> {
    debug_key_in(&key_directory())
}

pub fn debug_key_in(directory: &Path) -> Result<DebugKey, String> {
    let random = SystemRandom::new();
    let pkcs8 = read_or_create(&directory.join("android-debug-key.pk8"), || {
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &random)
            .map(|document| document.as_ref().to_vec())
            .map_err(|_| "Failed to generate the Android debug key".to_owned())
    })?;
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pkcs8, &random)
        .map_err(|_| "Failed to read the Android debug key".to_owned())?;
    let certificate = read_or_create(&directory.join("android-debug-certificate.der"), || {
        self_signed_certificate(&pair, &random)
    })?;
    let public_key_info = public_key_info(pair.public_key().as_ref());
    Ok(DebugKey {
        pair,
        certificate,
        public_key_info,
    })
}

fn prefixed(bytes: &[u8]) -> Vec<u8> {
    let mut encoded = (bytes.len() as u32).to_le_bytes().to_vec();
    encoded.extend_from_slice(bytes);
    encoded
}

fn little_u32(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
}

fn end_of_directory(apk: &[u8]) -> Option<usize> {
    let last = apk.len().checked_sub(END_OF_DIRECTORY_SIZE)?;
    let first = last.saturating_sub(COMMENT_LIMIT);
    (first..=last).rev().find(|&at| {
        apk[at..at + 4] == END_OF_DIRECTORY
            && at
                + END_OF_DIRECTORY_SIZE
                + usize::from(u16::from_le_bytes([apk[at + 20], apk[at + 21]]))
                == apk.len()
    })
}

fn content_digest(sections: &[&[u8]]) -> Vec<u8> {
    let chunks: Vec<&[u8]> = sections
        .iter()
        .flat_map(|section| section.chunks(CHUNK_SIZE))
        .collect();
    let mut top = Sha256::new();
    top.update([0x5a]);
    top.update((chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        let mut digest = Sha256::new();
        digest.update([0xa5]);
        digest.update((chunk.len() as u32).to_le_bytes());
        digest.update(chunk);
        top.update(digest.finalize());
    }
    top.finalize().to_vec()
}

fn signer(key: &DebugKey, digest: &[u8]) -> Result<Vec<u8>, String> {
    let digest_entry = [&ECDSA_WITH_SHA256.to_le_bytes()[..], &prefixed(digest)].concat();
    let signed_data = [
        prefixed(&prefixed(&digest_entry)),
        prefixed(&prefixed(&key.certificate)),
        prefixed(&[]),
    ]
    .concat();
    let signature = key
        .pair
        .sign(&SystemRandom::new(), &signed_data)
        .map_err(|_| "Failed to sign the APK".to_owned())?;
    let signature_entry = [
        &ECDSA_WITH_SHA256.to_le_bytes()[..],
        &prefixed(signature.as_ref()),
    ]
    .concat();
    Ok([
        prefixed(&signed_data),
        prefixed(&prefixed(&signature_entry)),
        prefixed(&key.public_key_info),
    ]
    .concat())
}

fn signing_block(value: &[u8]) -> Vec<u8> {
    let pair_length = (4 + value.len()) as u64;
    let pairs = [
        &pair_length.to_le_bytes()[..],
        &SIGNATURE_V2.to_le_bytes(),
        value,
    ]
    .concat();
    let size = (pairs.len() + 8 + BLOCK_MAGIC.len()) as u64;
    [
        &size.to_le_bytes()[..],
        &pairs,
        &size.to_le_bytes(),
        BLOCK_MAGIC,
    ]
    .concat()
}

pub fn sign_v2(apk: &[u8], key: &DebugKey) -> Result<Vec<u8>, String> {
    let end = end_of_directory(apk).ok_or("the APK has no end of central directory record")?;
    let directory_offset = little_u32(apk, end + DIRECTORY_OFFSET_FIELD);
    if directory_offset + little_u32(apk, end + DIRECTORY_SIZE_FIELD) != end {
        return Err("the APK's central directory does not end at its end record".into());
    }
    let (entries, rest) = apk.split_at(directory_offset);
    let (directory, end_record) = rest.split_at(end - directory_offset);
    let digest = content_digest(&[entries, directory, end_record]);
    let block = signing_block(&prefixed(&prefixed(&signer(key, &digest)?)));
    let mut moved_end = end_record.to_vec();
    moved_end[DIRECTORY_OFFSET_FIELD..DIRECTORY_OFFSET_FIELD + 4]
        .copy_from_slice(&((directory_offset + block.len()) as u32).to_le_bytes());
    Ok([entries, &block, directory, &moved_end].concat())
}
