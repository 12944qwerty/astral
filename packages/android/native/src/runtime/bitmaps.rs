use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

pub fn decode_png<'local>(env: &mut JNIEnv<'local>, png: &[u8]) -> Result<Option<JObject<'local>>> {
    let bytes = env.byte_array_from_slice(png)?;
    let length = i32::try_from(png.len()).unwrap_or(i32::MAX);
    let bitmap = env
        .call_static_method(
            "android/graphics/BitmapFactory",
            "decodeByteArray",
            "([BII)Landroid/graphics/Bitmap;",
            &[JValue::Object(&bytes), JValue::Int(0), JValue::Int(length)],
        )?
        .l()?;
    Ok((!bitmap.is_null()).then_some(bitmap))
}

pub fn decode_file<'local>(
    env: &mut JNIEnv<'local>,
    path: &str,
) -> Result<Option<JObject<'local>>> {
    let path = env.new_string(path)?;
    let bitmap = env
        .call_static_method(
            "android/graphics/BitmapFactory",
            "decodeFile",
            "(Ljava/lang/String;)Landroid/graphics/Bitmap;",
            &[JValue::Object(&path)],
        )?
        .l()?;
    Ok((!bitmap.is_null()).then_some(bitmap))
}

pub fn drawable<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
    bitmap: &JObject,
) -> Result<JObject<'local>> {
    env.new_object(
        "android/graphics/drawable/BitmapDrawable",
        "(Landroid/content/res/Resources;Landroid/graphics/Bitmap;)V",
        &[JValue::Object(resources), JValue::Object(bitmap)],
    )
}
