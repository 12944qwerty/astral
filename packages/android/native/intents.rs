use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use crate::content;

pub const ACTION_VIEW: &str = "android.intent.action.VIEW";
pub const ACTION_SEND: &str = "android.intent.action.SEND";
pub const ACTION_EDIT: &str = "android.intent.action.EDIT";
const GRANT_READ_URI: i32 = 0x1;
const GRANT_WRITE_URI: i32 = 0x2;

pub fn new<'local>(env: &mut JNIEnv<'local>, action: &str) -> Result<JObject<'local>> {
    let action = env.new_string(action)?;
    env.new_object(
        "android/content/Intent",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&action)],
    )
}

pub fn view<'local>(env: &mut JNIEnv<'local>, url: &str) -> Result<JObject<'local>> {
    let intent = new(env, ACTION_VIEW)?;
    let uri = content::parse_uri(env, url)?;
    env.call_method(
        &intent,
        "setData",
        "(Landroid/net/Uri;)Landroid/content/Intent;",
        &[JValue::Object(&uri)],
    )?;
    Ok(intent)
}

pub fn set_package(env: &mut JNIEnv, intent: &JObject, package: &JObject) -> Result<()> {
    env.call_method(
        intent,
        "setPackage",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(package)],
    )?;
    Ok(())
}

pub fn put_text(env: &mut JNIEnv, intent: &JObject, key: &str, value: &str) -> Result<()> {
    let key = env.new_string(key)?;
    let value = env.new_string(value)?;
    env.call_method(
        intent,
        "putExtra",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(&key), JValue::Object(&value)],
    )?;
    Ok(())
}

pub fn put_int(env: &mut JNIEnv, intent: &JObject, key: &str, value: i32) -> Result<()> {
    let key = env.new_string(key)?;
    env.call_method(
        intent,
        "putExtra",
        "(Ljava/lang/String;I)Landroid/content/Intent;",
        &[JValue::Object(&key), JValue::Int(value)],
    )?;
    Ok(())
}

pub fn text_extra(env: &mut JNIEnv, intent: &JObject, key: &str) -> Result<String> {
    let key = env.new_string(key)?;
    let value = env
        .call_method(
            intent,
            "getStringExtra",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&key)],
        )?
        .l()?;
    if value.is_null() {
        return Ok(String::new());
    }
    crate::java::text(env, &value)
}

pub fn int_extra(env: &mut JNIEnv, intent: &JObject, key: &str) -> Result<i32> {
    let key = env.new_string(key)?;
    env.call_method(
        intent,
        "getIntExtra",
        "(Ljava/lang/String;I)I",
        &[JValue::Object(&key), JValue::Int(0)],
    )?
    .i()
}

pub fn grant_uri_access(env: &mut JNIEnv, intent: &JObject) -> Result<()> {
    env.call_method(
        intent,
        "addFlags",
        "(I)Landroid/content/Intent;",
        &[JValue::Int(GRANT_READ_URI | GRANT_WRITE_URI)],
    )?;
    Ok(())
}

pub fn chooser<'local>(env: &mut JNIEnv<'local>, intent: &JObject) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/content/Intent",
        "createChooser",
        "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;",
        &[JValue::Object(intent), JValue::Object(&JObject::null())],
    )?
    .l()
}

pub fn start(env: &mut JNIEnv, activity: &JObject, intent: &JObject) -> Result<()> {
    env.call_method(
        activity,
        "startActivity",
        "(Landroid/content/Intent;)V",
        &[JValue::Object(intent)],
    )?;
    Ok(())
}

pub fn package_name<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>> {
    env.call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()
}

pub fn system_service<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    name: &str,
) -> Result<JObject<'local>> {
    let name = env.new_string(name)?;
    env.call_method(
        context,
        "getSystemService",
        "(Ljava/lang/String;)Ljava/lang/Object;",
        &[JValue::Object(&name)],
    )?
    .l()
}

pub fn content_values<'local>(
    env: &mut JNIEnv<'local>,
    entries: &[(&str, &str)],
) -> Result<JObject<'local>> {
    let values = env.new_object("android/content/ContentValues", "()V", &[])?;
    for (key, value) in entries {
        let key = env.new_string(key)?;
        let value = env.new_string(value)?;
        env.call_method(
            &values,
            "put",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&key), JValue::Object(&value)],
        )?;
    }
    Ok(values)
}

pub fn insert_bytes<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    collection: &JObject,
    entries: &[(&str, &str)],
    bytes: &[u8],
) -> Result<Option<JObject<'local>>> {
    let values = content_values(env, entries)?;
    let resolver = content::resolver(env, context)?;
    let uri = env
        .call_method(
            &resolver,
            "insert",
            "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
            &[JValue::Object(collection), JValue::Object(&values)],
        )?
        .l()?;
    if uri.is_null() {
        return Ok(None);
    }
    let stream = env
        .call_method(
            &resolver,
            "openOutputStream",
            "(Landroid/net/Uri;)Ljava/io/OutputStream;",
            &[JValue::Object(&uri)],
        )?
        .l()?;
    if stream.is_null() {
        return Ok(None);
    }
    let written = content::write_stream(env, &stream, bytes);
    content::close(env, &stream);
    written?;
    Ok(Some(uri))
}

pub fn mime_for_extension(env: &mut JNIEnv, extension: &str) -> Result<Option<String>> {
    let map = env
        .call_static_method(
            "android/webkit/MimeTypeMap",
            "getSingleton",
            "()Landroid/webkit/MimeTypeMap;",
            &[],
        )?
        .l()?;
    let extension = env.new_string(extension)?;
    let mime = env
        .call_method(
            &map,
            "getMimeTypeFromExtension",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&extension)],
        )?
        .l()?;
    if mime.is_null() {
        return Ok(None);
    }
    crate::java::text(env, &mime).map(Some)
}
