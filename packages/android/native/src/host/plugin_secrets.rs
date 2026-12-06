use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JByteArray, JObject, JValue};

use crate::{host::content, runtime::java};

const PREFERENCES: &str = "astral.plugin-secrets";
const KEY_ALIAS: &str = "astral-plugin-secrets";
const KEYSTORE: &str = "AndroidKeyStore";
const TRANSFORMATION: &str = "AES/GCM/NoPadding";
const IV_LENGTH: i32 = 12;
const TAG_BITS: i32 = 128;
const BASE64_NO_WRAP: i32 = 2;
const PURPOSE_ENCRYPT_DECRYPT: i32 = 1 | 2;
const ENCRYPT_MODE: i32 = 1;
const DECRYPT_MODE: i32 = 2;

fn key<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    let keystore = env.new_string(KEYSTORE)?;
    let store = env
        .call_static_method(
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&keystore)],
        )?
        .l()?;
    env.call_method(
        &store,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[JValue::Object(&JObject::null())],
    )?;
    let alias = env.new_string(KEY_ALIAS)?;
    let existing = env
        .call_method(
            &store,
            "getKey",
            "(Ljava/lang/String;[C)Ljava/security/Key;",
            &[JValue::Object(&alias), JValue::Object(&JObject::null())],
        )?
        .l()?;
    if !existing.is_null() {
        return Ok(existing);
    }
    let algorithm = env.new_string("AES")?;
    let generator = env
        .call_static_method(
            "javax/crypto/KeyGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[JValue::Object(&algorithm), JValue::Object(&keystore)],
        )?
        .l()?;
    let builder = env.new_object(
        "android/security/keystore/KeyGenParameterSpec$Builder",
        "(Ljava/lang/String;I)V",
        &[JValue::Object(&alias), JValue::Int(PURPOSE_ENCRYPT_DECRYPT)],
    )?;
    let modes = content::strings(env, &["GCM"])?;
    env.call_method(
        &builder,
        "setBlockModes",
        "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
        &[JValue::Object(&modes)],
    )?;
    let paddings = content::strings(env, &["NoPadding"])?;
    env.call_method(
        &builder,
        "setEncryptionPaddings",
        "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
        &[JValue::Object(&paddings)],
    )?;
    let spec = env
        .call_method(
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )?
        .l()?;
    env.call_method(
        &generator,
        "init",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Object(&spec)],
    )?;
    env.call_method(&generator, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
        .l()
}

fn cipher<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    let transformation = env.new_string(TRANSFORMATION)?;
    env.call_static_method(
        "javax/crypto/Cipher",
        "getInstance",
        "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
        &[JValue::Object(&transformation)],
    )?
    .l()
}

fn base64_decode(env: &mut JNIEnv, text: &str) -> Result<Vec<u8>> {
    let text = env.new_string(text)?;
    let bytes = env
        .call_static_method(
            "android/util/Base64",
            "decode",
            "(Ljava/lang/String;I)[B",
            &[JValue::Object(&text), JValue::Int(BASE64_NO_WRAP)],
        )?
        .l()?;
    env.convert_byte_array(JByteArray::from(bytes))
}

fn base64_encode(env: &mut JNIEnv, bytes: &[u8]) -> Result<String> {
    let bytes = env.byte_array_from_slice(bytes)?;
    let text = env
        .call_static_method(
            "android/util/Base64",
            "encodeToString",
            "([BI)Ljava/lang/String;",
            &[JValue::Object(&bytes), JValue::Int(BASE64_NO_WRAP)],
        )?
        .l()?;
    java::text(env, &text)
}

fn open(env: &mut JNIEnv, sealed: &str) -> Result<String> {
    let bytes = base64_decode(env, sealed)?;
    let array = env.byte_array_from_slice(&bytes)?;
    let cipher = cipher(env)?;
    let key = key(env)?;
    let parameters = env.new_object(
        "javax/crypto/spec/GCMParameterSpec",
        "(I[BII)V",
        &[
            JValue::Int(TAG_BITS),
            JValue::Object(&array),
            JValue::Int(0),
            JValue::Int(IV_LENGTH),
        ],
    )?;
    env.call_method(
        &cipher,
        "init",
        "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[
            JValue::Int(DECRYPT_MODE),
            JValue::Object(&key),
            JValue::Object(&parameters),
        ],
    )?;
    let length = i32::try_from(bytes.len()).unwrap_or(i32::MAX) - IV_LENGTH;
    let plain = env
        .call_method(
            &cipher,
            "doFinal",
            "([BII)[B",
            &[
                JValue::Object(&array),
                JValue::Int(IV_LENGTH),
                JValue::Int(length),
            ],
        )?
        .l()?;
    let plain = env.convert_byte_array(JByteArray::from(plain))?;
    Ok(String::from_utf8_lossy(&plain).into_owned())
}

fn seal(env: &mut JNIEnv, value: &str) -> Result<String> {
    let cipher = cipher(env)?;
    let key = key(env)?;
    env.call_method(
        &cipher,
        "init",
        "(ILjava/security/Key;)V",
        &[JValue::Int(ENCRYPT_MODE), JValue::Object(&key)],
    )?;
    let iv = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
    let mut sealed = env.convert_byte_array(JByteArray::from(iv))?;
    let plain = env.byte_array_from_slice(value.as_bytes())?;
    let encrypted = env
        .call_method(&cipher, "doFinal", "([B)[B", &[JValue::Object(&plain)])?
        .l()?;
    sealed.extend(env.convert_byte_array(JByteArray::from(encrypted))?);
    base64_encode(env, &sealed)
}

pub fn read(env: &mut JNIEnv, name: &str) -> Option<String> {
    java::attempt(env, |env| {
        let context = content::application(env)?;
        let preferences = content::preferences(env, &context, PREFERENCES)?;
        match content::preference(env, &preferences, name)? {
            Some(sealed) => open(env, &sealed).map(Some),
            None => Ok(None),
        }
    })
    .flatten()
}

pub fn write(env: &mut JNIEnv, name: &str, value: &str) -> bool {
    java::attempt(env, |env| {
        let context = content::application(env)?;
        let preferences = content::preferences(env, &context, PREFERENCES)?;
        if value.is_empty() {
            return content::edit_preference(env, &preferences, name, None);
        }
        let sealed = seal(env, value)?;
        content::edit_preference(env, &preferences, name, Some(&sealed))
    })
    .unwrap_or(false)
}
