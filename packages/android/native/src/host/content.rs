use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JByteArray, JObject, JObjectArray, JValue};

const READ_CHUNK: i32 = 64 * 1024;
const MODE_PRIVATE: i32 = 0;

pub fn application<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/app/ActivityThread",
        "currentApplication",
        "()Landroid/app/Application;",
        &[],
    )?
    .l()
}

pub fn resolver<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<JObject<'local>> {
    env.call_method(
        context,
        "getContentResolver",
        "()Landroid/content/ContentResolver;",
        &[],
    )?
    .l()
}

pub fn preferences<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    name: &str,
) -> Result<JObject<'local>> {
    let name = env.new_string(name)?;
    env.call_method(
        context,
        "getSharedPreferences",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
        &[JValue::Object(&name), JValue::Int(MODE_PRIVATE)],
    )?
    .l()
}

pub fn preference(env: &mut JNIEnv, preferences: &JObject, key: &str) -> Result<Option<String>> {
    let key = env.new_string(key)?;
    let value = env
        .call_method(
            preferences,
            "getString",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&key), JValue::Object(&JObject::null())],
        )?
        .l()?;
    if value.is_null() {
        return Ok(None);
    }
    crate::runtime::java::text(env, &value).map(Some)
}

pub fn edit_preference(
    env: &mut JNIEnv,
    preferences: &JObject,
    key: &str,
    value: Option<&str>,
) -> Result<bool> {
    let editor = env
        .call_method(
            preferences,
            "edit",
            "()Landroid/content/SharedPreferences$Editor;",
            &[],
        )?
        .l()?;
    let key = env.new_string(key)?;
    match value {
        Some(value) => {
            let value = env.new_string(value)?;
            env.call_method(
                &editor,
                "putString",
                "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
                &[JValue::Object(&key), JValue::Object(&value)],
            )?;
        }
        None => {
            env.call_method(
                &editor,
                "remove",
                "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
                &[JValue::Object(&key)],
            )?;
        }
    }
    env.call_method(&editor, "commit", "()Z", &[])?.z()
}

pub fn strings<'local>(env: &mut JNIEnv<'local>, values: &[&str]) -> Result<JObjectArray<'local>> {
    let length = i32::try_from(values.len()).unwrap_or(i32::MAX);
    let array = env.new_object_array(length, "java/lang/String", JObject::null())?;
    for (index, value) in values.iter().enumerate() {
        let value = env.new_string(value)?;
        env.set_object_array_element(&array, i32::try_from(index).unwrap_or(i32::MAX), &value)?;
    }
    Ok(array)
}

pub struct Query<'a> {
    pub columns: &'a [&'a str],
    pub selection: Option<&'a str>,
    pub arguments: &'a [&'a str],
    pub order: Option<&'a str>,
}

pub fn query<'local>(
    env: &mut JNIEnv<'local>,
    resolver: &JObject,
    uri: &JObject,
    query: &Query,
) -> Result<JObject<'local>> {
    let columns = strings(env, query.columns)?;
    let selection: JObject = match query.selection {
        Some(selection) => env.new_string(selection)?.into(),
        None => JObject::null(),
    };
    let arguments: JObject = if query.arguments.is_empty() {
        JObject::null()
    } else {
        strings(env, query.arguments)?.into()
    };
    let order: JObject = match query.order {
        Some(order) => env.new_string(order)?.into(),
        None => JObject::null(),
    };
    env.call_method(
        resolver,
        "query",
        "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
        &[JValue::Object(uri), JValue::Object(&columns), JValue::Object(&selection), JValue::Object(&arguments), JValue::Object(&order)],
    )?
    .l()
}

pub fn cursor_text(env: &mut JNIEnv, cursor: &JObject, column: i32) -> Result<String> {
    let value = env
        .call_method(
            cursor,
            "getString",
            "(I)Ljava/lang/String;",
            &[JValue::Int(column)],
        )?
        .l()?;
    crate::runtime::java::text(env, &value)
}

pub fn cursor_long(env: &mut JNIEnv, cursor: &JObject, column: i32) -> Result<Option<i64>> {
    if env
        .call_method(cursor, "isNull", "(I)Z", &[JValue::Int(column)])?
        .z()?
    {
        return Ok(None);
    }
    Ok(Some(
        env.call_method(cursor, "getLong", "(I)J", &[JValue::Int(column)])?
            .j()?,
    ))
}

pub fn close(env: &mut JNIEnv, closeable: &JObject) {
    if !closeable.is_null() && env.call_method(closeable, "close", "()V", &[]).is_err() {
        let _ = env.exception_clear();
    }
}

pub fn parse_uri<'local>(env: &mut JNIEnv<'local>, text: &str) -> Result<JObject<'local>> {
    let text = env.new_string(text)?;
    env.call_static_method(
        "android/net/Uri",
        "parse",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[JValue::Object(&text)],
    )?
    .l()
}

pub fn with_id<'local>(
    env: &mut JNIEnv<'local>,
    collection: &JObject,
    id: i64,
) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/content/ContentUris",
        "withAppendedId",
        "(Landroid/net/Uri;J)Landroid/net/Uri;",
        &[JValue::Object(collection), JValue::Long(id)],
    )?
    .l()
}

pub fn read_stream(env: &mut JNIEnv, stream: &JObject) -> Result<Vec<u8>> {
    let buffer = env.new_byte_array(READ_CHUNK)?;
    let mut bytes = Vec::new();
    loop {
        let count = env
            .call_method(stream, "read", "([B)I", &[JValue::Object(&buffer)])?
            .i()?;
        if count < 0 {
            break;
        }
        let mut chunk = vec![0i8; usize::try_from(count).unwrap_or(0)];
        env.get_byte_array_region(&buffer, 0, &mut chunk)?;
        bytes.extend(chunk.into_iter().map(|byte| byte as u8));
    }
    Ok(bytes)
}

pub fn write_stream(env: &mut JNIEnv, stream: &JObject, bytes: &[u8]) -> Result<()> {
    let array: JByteArray = env.byte_array_from_slice(bytes)?;
    env.call_method(stream, "write", "([B)V", &[JValue::Object(&array)])?;
    Ok(())
}
