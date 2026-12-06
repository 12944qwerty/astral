use std::sync::OnceLock;

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::bridge::log;
use crate::runtime::java;

const GG_SANS: &str = "fonts/ggsans-";
const FONT_WEIGHT_NORMAL: i32 = 400;
const FONT_SLANT_UPRIGHT: i32 = 0;
const FONT_SLANT_ITALIC: i32 = 1;

static ASSET_PATHS: OnceLock<GlobalRef> = OnceLock::new();

fn asset_paths(env: &mut JNIEnv) -> Result<&'static GlobalRef> {
    if let Some(paths) = ASSET_PATHS.get() {
        return Ok(paths);
    }
    let weak = env.new_object("java/util/WeakHashMap", "()V", &[])?;
    let synchronized = env
        .call_static_method(
            "java/util/Collections",
            "synchronizedMap",
            "(Ljava/util/Map;)Ljava/util/Map;",
            &[JValue::Object(&weak)],
        )?
        .l()?;
    let global = env.new_global_ref(synchronized)?;
    Ok(ASSET_PATHS.get_or_init(|| global))
}

fn remember_path(env: &mut JNIEnv, chain: &JObject) -> Result<()> {
    let path = java::argument(env, chain, 1)?;
    if !java::text(env, &path)?.starts_with(GG_SANS) {
        return Ok(());
    }
    let builder = java::this_object(env, chain)?;
    let paths = asset_paths(env)?;
    env.call_method(
        paths.as_obj(),
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[JValue::Object(&builder), JValue::Object(&path)],
    )?;
    Ok(())
}

fn requested_path(env: &mut JNIEnv, chain: &JObject) -> Result<String> {
    let builder = java::this_object(env, chain)?;
    let paths = asset_paths(env)?;
    let path = env
        .call_method(
            paths.as_obj(),
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[JValue::Object(&builder)],
        )?
        .l()?;
    java::text(env, &path)
}

fn replacement<'local>(
    env: &mut JNIEnv<'local>,
    requested: &str,
) -> Result<Option<JObject<'local>>> {
    let line = app::fonts::replacement_line(requested);
    let fields: Vec<&str> = line.split('\t').collect();
    let [_, file, weight, italic, ..] = fields.as_slice() else {
        return Ok(None);
    };
    if file.is_empty() || !std::path::Path::new(file).is_file() {
        return Ok(None);
    }
    let weight = weight.parse().unwrap_or(FONT_WEIGHT_NORMAL);
    let slant = if *italic == "1" {
        FONT_SLANT_ITALIC
    } else {
        FONT_SLANT_UPRIGHT
    };
    let path = env.new_string(file)?;
    let file = env.new_object(
        "java/io/File",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&path)],
    )?;
    let builder = env.new_object(
        "android/graphics/fonts/Font$Builder",
        "(Ljava/io/File;)V",
        &[JValue::Object(&file)],
    )?;
    env.call_method(
        &builder,
        "setWeight",
        "(I)Landroid/graphics/fonts/Font$Builder;",
        &[JValue::Int(weight)],
    )?;
    env.call_method(
        &builder,
        "setSlant",
        "(I)Landroid/graphics/fonts/Font$Builder;",
        &[JValue::Int(slant)],
    )?;
    Ok(Some(
        env.call_method(&builder, "build", "()Landroid/graphics/fonts/Font;", &[])?
            .l()?,
    ))
}

fn replaced_font<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Option<JObject<'local>> {
    let requested = requested_path(env, chain)
        .ok()
        .filter(|path| !path.is_empty())?;
    match replacement(env, &requested) {
        Ok(font) => font,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!(
                "Failed to load the font pack face for {requested}: {described}"
            ));
            None
        }
    }
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let builder = env.find_class("android/graphics/fonts/Font$Builder")?;
    let assets = env.find_class("android/content/res/AssetManager")?;
    let string = env.find_class("java/lang/String")?;
    let parameters = java::class_array(env, &[&assets, &string])?;
    let from_asset = env
        .call_method(
            &builder,
            "getDeclaredConstructor",
            "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;",
            &[JValue::Object(&parameters)],
        )?
        .l()?;
    asset_paths(env)?;
    java::hook(env, &from_asset, |env, chain| {
        let result = java::proceed(env, chain)?;
        let remembered = remember_path(env, chain);
        java::log_failure(env, "remember a font asset path", remembered);
        Ok(result)
    })?;
    let build = java::declared_method(env, &builder, "build", &[])?;
    java::hook(env, &build, |env, chain| match replaced_font(env, chain) {
        Some(font) => Ok(font),
        None => java::proceed(env, chain),
    })
}
