use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

use astral_core::app;
use astral_core::render::image_assets;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JObjectArray, JValue};

use crate::{runtime::bitmaps, runtime::java};

const ALIASES: &str = "assets/phoenix_fat_client_aliases.txt";
const FIRST_IDENTIFIER: i32 = 0x7e00_0000;
const ICON_POINTS: f32 = 24.0;
const UI_MODE_NIGHT_MASK: i32 = 0x30;
const UI_MODE_NIGHT_NO: i32 = 0x10;
const PLUGIN_ICON_PREFIX: &str = "astral_plugin_";

#[derive(Clone)]
struct Image {
    name: String,
    original: i32,
}

struct Images {
    identifiers: HashMap<String, i32>,
    by_identifier: HashMap<i32, Image>,
}

static NEXT_IDENTIFIER: AtomicI32 = AtomicI32::new(FIRST_IDENTIFIER);
static IMAGES: Mutex<Option<Images>> = Mutex::new(None);
static ALIAS_TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
static PACKAGE: OnceLock<String> = OnceLock::new();

fn read_aliases(source_directory: &str) -> HashMap<String, String> {
    let Ok(file) = std::fs::File::open(source_directory) else {
        return HashMap::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return HashMap::new();
    };
    let Ok(mut entry) = archive.by_name(ALIASES) else {
        return HashMap::new();
    };
    let mut text = String::new();
    if entry.read_to_string(&mut text).is_err() {
        return HashMap::new();
    }
    text.lines()
        .filter_map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                ["drawable", name, alias] => Some(((*name).to_owned(), (*alias).to_owned())),
                _ => None,
            },
        )
        .collect()
}

fn is_own_asset(name: &str) -> bool {
    image_assets::assets_directory().is_some_and(|assets| image_assets::exists(name, &assets))
}

fn image_for(identifier: i32) -> Option<Image> {
    IMAGES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|images| images.by_identifier.get(&identifier).cloned())
}

fn identifier_for(name: &str, original: i32) -> i32 {
    let mut images = IMAGES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let images = images.get_or_insert_with(|| Images {
        identifiers: HashMap::new(),
        by_identifier: HashMap::new(),
    });
    if let Some(identifier) = images.identifiers.get(name) {
        return *identifier;
    }
    let identifier = NEXT_IDENTIFIER.fetch_add(1, Ordering::Relaxed) + 1;
    images.identifiers.insert(name.to_owned(), identifier);
    images.by_identifier.insert(
        identifier,
        Image {
            name: name.to_owned(),
            original,
        },
    );
    identifier
}

fn unboxed(env: &mut JNIEnv, value: &JObject) -> Result<i32> {
    if value.is_null() {
        return Ok(0);
    }
    env.call_method(value, "intValue", "()I", &[])?.i()
}

fn arguments<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObjectArray<'local>> {
    let list = env
        .call_method(chain, "getArgs", "()Ljava/util/List;", &[])?
        .l()?;
    Ok(JObjectArray::from(
        env.call_method(&list, "toArray", "()[Ljava/lang/Object;", &[])?
            .l()?,
    ))
}

fn proceed_with<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    arguments: &JObjectArray,
) -> Result<JObject<'local>> {
    env.call_method(
        chain,
        "proceed",
        "([Ljava/lang/Object;)Ljava/lang/Object;",
        &[JValue::Object(arguments)],
    )?
    .l()
}

fn look_up<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObject<'local>> {
    let raw = java::argument(env, chain, 0)?;
    let kind = java::argument(env, chain, 1)?;
    let package = java::argument(env, chain, 2)?;
    let raw = java::text(env, &raw)?;
    let kind_text = java::text(env, &kind)?;
    let package_text = java::text(env, &package)?;
    let name = raw.split('#').next().unwrap_or_default().to_owned();
    let plugin_icon = if name.starts_with(PLUGIN_ICON_PREFIX) {
        app::icon_path(&name)
    } else {
        String::new()
    };
    let ours = PACKAGE.get().is_some_and(|ours| *ours == package_text);
    if kind_text != "drawable"
        || !ours
        || !(name.starts_with("ic_") || is_own_asset(&name) || !plugin_icon.is_empty())
    {
        return java::proceed(env, chain);
    }
    let changed = arguments(env, chain)?;
    let plain = env.new_string(&name)?;
    env.set_object_array_element(&changed, 0, &plain)?;
    let found = proceed_with(env, chain, &changed)?;
    let mut original = unboxed(env, &found)?;
    if original == 0
        && let Some(alias) = ALIAS_TABLE.get().and_then(|aliases| aliases.get(&name))
    {
        let resources = java::this_object(env, chain)?;
        let alias = env.new_string(alias)?;
        original = env
            .call_method(
                &resources,
                "getIdentifier",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                &[
                    JValue::Object(&alias),
                    JValue::Object(&kind),
                    JValue::Object(&package),
                ],
            )?
            .i()?;
    }
    if original == 0
        && !is_own_asset(&name)
        && plugin_icon.is_empty()
        && app::icon_path(&name).is_empty()
    {
        return java::boxed_int(env, 0);
    }
    java::boxed_int(env, identifier_for(&name, original))
}

fn display_metrics<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
) -> Result<JObject<'local>> {
    env.call_method(
        resources,
        "getDisplayMetrics",
        "()Landroid/util/DisplayMetrics;",
        &[],
    )?
    .l()
}

fn icon_size(env: &mut JNIEnv, resources: &JObject) -> Result<(i32, i32)> {
    let metrics = display_metrics(env, resources)?;
    let density = env.get_field(&metrics, "density", "F")?.f()?;
    let dpi = env.get_field(&metrics, "densityDpi", "I")?.i()?;
    Ok((((ICON_POINTS * density) as i32).max(1), dpi))
}

fn set_density(env: &mut JNIEnv, bitmap: &JObject, density: i32) -> Result<()> {
    env.call_method(bitmap, "setDensity", "(I)V", &[JValue::Int(density)])?;
    Ok(())
}

fn asset_drawable<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
    name: &str,
) -> Result<Option<JObject<'local>>> {
    let (size, dpi) = icon_size(env, resources)?;
    let configuration = env
        .call_method(
            resources,
            "getConfiguration",
            "()Landroid/content/res/Configuration;",
            &[],
        )?
        .l()?;
    let night = env.get_field(&configuration, "uiMode", "I")?.i()? & UI_MODE_NIGHT_MASK;
    let Some(assets) = image_assets::assets_directory() else {
        return Ok(None);
    };
    let pixels = u32::try_from(size).unwrap_or(1);
    let Some(image) = image_assets::image(name, &assets, pixels, night != UI_MODE_NIGHT_NO) else {
        return Ok(None);
    };
    let Some(bitmap) = bitmaps::decode_png(env, &image.png)? else {
        return Ok(None);
    };
    let width = env.call_method(&bitmap, "getWidth", "()I", &[])?.i()?;
    let scaled = if width == size {
        bitmap
    } else {
        env.call_static_method(
            "android/graphics/Bitmap",
            "createScaledBitmap",
            "(Landroid/graphics/Bitmap;IIZ)Landroid/graphics/Bitmap;",
            &[
                JValue::Object(&bitmap),
                JValue::Int(size),
                JValue::Int(size),
                JValue::Bool(1),
            ],
        )?
        .l()?
    };
    set_density(env, &scaled, dpi)?;
    bitmaps::drawable(env, resources, &scaled).map(Some)
}

fn svg_drawable<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
    path: &str,
) -> Result<Option<JObject<'local>>> {
    let (size, dpi) = icon_size(env, resources)?;
    let Ok(svg) = std::fs::read(path) else {
        return Ok(None);
    };
    let pixels = u32::try_from(size).unwrap_or(1);
    let Some(png) = astral_core::render::svg::png(&svg, pixels, pixels) else {
        return Ok(None);
    };
    let Some(bitmap) = bitmaps::decode_png(env, &png)? else {
        return Ok(None);
    };
    set_density(env, &bitmap, dpi)?;
    bitmaps::drawable(env, resources, &bitmap).map(Some)
}

fn file_drawable<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
    path: &str,
) -> Result<Option<JObject<'local>>> {
    let Some(bitmap) = bitmaps::decode_file(env, path)? else {
        return Ok(None);
    };
    let scale = if path.ends_with("@3x.png") {
        3
    } else if path.ends_with("@2x.png") {
        2
    } else {
        1
    };
    set_density(env, &bitmap, scale * 160)?;
    bitmaps::drawable(env, resources, &bitmap).map(Some)
}

fn drawable<'local>(
    env: &mut JNIEnv<'local>,
    resources: &JObject,
    name: &str,
) -> Option<JObject<'local>> {
    let path = app::icon_path(name);
    java::attempt(env, |env| {
        if path.is_empty() {
            asset_drawable(env, resources, name)
        } else if path.ends_with(".svg") {
            svg_drawable(env, resources, &path)
        } else {
            file_drawable(env, resources, &path)
        }
    })
    .flatten()
}

fn load<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObject<'local>> {
    let identifier = java::argument(env, chain, 0)?;
    let identifier = unboxed(env, &identifier)?;
    let Some(image) = image_for(identifier) else {
        return java::proceed(env, chain);
    };
    let resources = java::this_object(env, chain)?;
    if let Some(drawable) = drawable(env, &resources, &image.name) {
        return Ok(drawable);
    }
    if image.original == 0 {
        return env.new_object(
            "android/graphics/drawable/ColorDrawable",
            "(I)V",
            &[JValue::Int(0)],
        );
    }
    let changed = arguments(env, chain)?;
    let original = java::boxed_int(env, image.original)?;
    env.set_object_array_element(&changed, 0, &original)?;
    proceed_with(env, chain, &changed)
}

pub fn install(env: &mut JNIEnv, source_directory: &str, package: &str) -> Result<()> {
    let _ = ALIAS_TABLE.set(read_aliases(source_directory));
    let _ = PACKAGE.set(package.to_owned());
    let resources = env.find_class("android/content/res/Resources")?;
    let string = env.find_class("java/lang/String")?;
    let lookup = java::declared_method(
        env,
        &resources,
        "getIdentifier",
        &[&string, &string, &string],
    )?;
    java::hook(env, &lookup, look_up)?;
    let integer = java::framework_class(env, "java/lang/Integer")?;
    let int_type = env
        .get_static_field(&integer, "TYPE", "Ljava/lang/Class;")?
        .l()?;
    for (_, method) in java::declared_methods_named(env, &resources, &["getDrawable"])? {
        let parameters = JObjectArray::from(
            env.call_method(&method, "getParameterTypes", "()[Ljava/lang/Class;", &[])?
                .l()?,
        );
        let first = java::element(env, &parameters, 0)?;
        if env.is_same_object(&first, &int_type)? {
            java::hook(env, &method, load)?;
        }
    }
    Ok(())
}
