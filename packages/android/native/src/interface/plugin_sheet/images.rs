use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use astral_core::network::http::fetch_https;
use astral_core::support::image_cache;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};
use jni::{JNIEnv, JavaVM};

use super::widgets;
use crate::runtime::bridge::log;
use crate::{runtime::bitmaps, runtime::java};

const IMAGE_CAPACITY: usize = 64;
const ANIMATED_CAPACITY: usize = 16;
const DOWNLOAD_LIMIT: u64 = 10 * 1024 * 1024;
const HEADER_LISTENER: &str = "android/graphics/ImageDecoder$OnHeaderDecodedListener";

struct Recent {
    capacity: usize,
    entries: VecDeque<(String, GlobalRef)>,
}

impl Recent {
    const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<GlobalRef> {
        let index = self.entries.iter().position(|(held, _)| held == key)?;
        let entry = self.entries.remove(index)?;
        let value = entry.1.clone();
        self.entries.push_back(entry);
        Some(value)
    }

    fn put(&mut self, key: String, value: GlobalRef) {
        self.entries.retain(|(held, _)| *held != key);
        self.entries.push_back((key, value));
        while self.entries.len() > self.capacity {
            self.entries.pop_front();
        }
    }
}

static IMAGES: Mutex<Recent> = Mutex::new(Recent::new(IMAGE_CAPACITY));
static ANIMATED: Mutex<Recent> = Mutex::new(Recent::new(ANIMATED_CAPACITY));

fn recent(cache: &Mutex<Recent>) -> std::sync::MutexGuard<'_, Recent> {
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn cached(address: &str) -> Option<GlobalRef> {
    recent(&IMAGES).get(address)
}

pub fn is_animated(address: &str) -> bool {
    let path = address.split('?').next().unwrap_or(address);
    path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(".gif")
}

fn download(address: &str) -> Option<Vec<u8>> {
    fetch_https(address, DOWNLOAD_LIMIT)
}

fn decode<'local>(env: &mut JNIEnv<'local>, address: &str) -> Result<Option<JObject<'local>>> {
    if let Some(bytes) = image_cache::read(address)
        && let Some(bitmap) = bitmaps::decode_png(env, &bytes)?
    {
        return Ok(Some(bitmap));
    }
    match download(address) {
        Some(bytes) => bitmaps::decode_png(env, &bytes),
        None => Ok(None),
    }
}

type Loaded = Box<dyn for<'any> FnOnce(&mut JNIEnv<'any>, &JObject) -> Result<()> + Send>;

fn in_background(
    vm: JavaVM,
    operation: &'static str,
    work: impl FnOnce(&mut JNIEnv) -> Result<()> + Send + 'static,
) {
    std::thread::spawn(move || {
        let Ok(mut env) = vm.attach_current_thread() else {
            log(&format!("Failed to attach a thread to {operation}"));
            return;
        };
        let outcome = work(&mut env);
        java::log_failure(&mut env, operation, outcome);
    });
}

fn fetch_bitmap(env: &mut JNIEnv, address: String, loaded: Loaded) -> Result<()> {
    let bitmap = decode(env, &address)?;
    let Some(bitmap) = bitmap else {
        return Ok(());
    };
    let global = env.new_global_ref(&bitmap)?;
    recent(&IMAGES).put(address, global.clone());
    java::on_main(env, move |env| loaded(env, global.as_obj()))
}

pub fn load(
    env: &mut JNIEnv,
    address: &str,
    loaded: impl for<'any> FnOnce(&mut JNIEnv<'any>, &JObject) -> Result<()> + Send + 'static,
) -> Result<()> {
    if !address.starts_with("https://") {
        return Ok(());
    }
    if let Some(bitmap) = cached(address) {
        return loaded(env, bitmap.as_obj());
    }
    let address = address.to_owned();
    let loaded: Loaded = Box::new(loaded);
    in_background(env.get_java_vm()?, "load a sheet image", move |env| {
        fetch_bitmap(env, address, loaded)
    });
    Ok(())
}

pub fn set_bitmap(env: &mut JNIEnv, view: &JObject, bitmap: &JObject) -> Result<()> {
    env.call_method(
        view,
        "setImageBitmap",
        "(Landroid/graphics/Bitmap;)V",
        &[JValue::Object(bitmap)],
    )?;
    Ok(())
}

pub fn load_into(env: &mut JNIEnv, address: &str, view: &JObject) -> Result<()> {
    let view = env.new_global_ref(view)?;
    load(env, address, move |env, bitmap| {
        set_bitmap(env, view.as_obj(), bitmap)
    })
}

fn show_drawable(env: &mut JNIEnv, view: &JObject, drawable: &JObject) -> Result<()> {
    env.call_method(
        view,
        "setImageDrawable",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(drawable)],
    )?;
    if env.is_instance_of(drawable, "android/graphics/drawable/Animatable")? {
        env.call_method(drawable, "start", "()V", &[])?;
    }
    Ok(())
}

fn header_listener<'local>(
    env: &mut JNIEnv<'local>,
    maximum_width: i32,
    maximum_height: i32,
) -> Result<JObject<'local>> {
    let interface = java::framework_class(env, HEADER_LISTENER)?;
    java::proxy(
        env,
        &interface,
        Arc::new(move |env, invocation| {
            let decoder = java::element(env, &invocation.arguments, 0)?;
            let info = java::element(env, &invocation.arguments, 1)?;
            let size = env
                .call_method(&info, "getSize", "()Landroid/util/Size;", &[])?
                .l()?;
            let width = env.call_method(&size, "getWidth", "()I", &[])?.i()?.max(1);
            let height = env.call_method(&size, "getHeight", "()I", &[])?.i()?.max(1);
            let scale = (maximum_width as f32 / width as f32)
                .min(maximum_height as f32 / height as f32)
                .min(1.0);
            let target_width = ((width as f32 * scale) as i32).max(1);
            let target_height = ((height as f32 * scale) as i32).max(1);
            env.call_method(
                &decoder,
                "setTargetSize",
                "(II)V",
                &[JValue::Int(target_width), JValue::Int(target_height)],
            )?;
            Ok(JObject::null())
        }),
    )
}

fn decode_animated<'local>(
    env: &mut JNIEnv<'local>,
    bytes: &[u8],
    maximum_width: i32,
    maximum_height: i32,
) -> Result<JObject<'local>> {
    let array = env.byte_array_from_slice(bytes)?;
    let buffer = env
        .call_static_method(
            "java/nio/ByteBuffer",
            "wrap",
            "([B)Ljava/nio/ByteBuffer;",
            &[JValue::Object(&array)],
        )?
        .l()?;
    let source = env
        .call_static_method(
            "android/graphics/ImageDecoder",
            "createSource",
            "(Ljava/nio/ByteBuffer;)Landroid/graphics/ImageDecoder$Source;",
            &[JValue::Object(&buffer)],
        )?
        .l()?;
    let listener = header_listener(env, maximum_width, maximum_height)?;
    env.call_static_method(
        "android/graphics/ImageDecoder",
        "decodeDrawable",
        "(Landroid/graphics/ImageDecoder$Source;Landroid/graphics/ImageDecoder$OnHeaderDecodedListener;)Landroid/graphics/drawable/Drawable;",
        &[JValue::Object(&source), JValue::Object(&listener)],
    )?
    .l()
}

fn fetch_animated(
    env: &mut JNIEnv,
    address: String,
    view: GlobalRef,
    maximum: (i32, i32),
) -> Result<()> {
    let Some(bytes) = image_cache::read(&address).or_else(|| download(&address)) else {
        return Ok(());
    };
    let drawable = decode_animated(env, &bytes, maximum.0, maximum.1)?;
    let state = env
        .call_method(
            &drawable,
            "getConstantState",
            "()Landroid/graphics/drawable/Drawable$ConstantState;",
            &[],
        )?
        .l()?;
    if !state.is_null() {
        let state = env.new_global_ref(&state)?;
        recent(&ANIMATED).put(address, state);
    }
    let drawable = env.new_global_ref(&drawable)?;
    java::on_main(env, move |env| {
        show_drawable(env, view.as_obj(), drawable.as_obj())
    })
}

fn cached_animated<'local>(
    env: &mut JNIEnv<'local>,
    address: &str,
    view: &JObject,
) -> Result<Option<JObject<'local>>> {
    let Some(state) = recent(&ANIMATED).get(address) else {
        return Ok(None);
    };
    let resources = widgets::resources(env, view)?;
    let drawable = env
        .call_method(
            state.as_obj(),
            "newDrawable",
            "(Landroid/content/res/Resources;)Landroid/graphics/drawable/Drawable;",
            &[JValue::Object(&resources)],
        )?
        .l()?;
    if drawable.is_null() {
        return Ok(None);
    }
    let mutated = env
        .call_method(
            &drawable,
            "mutate",
            "()Landroid/graphics/drawable/Drawable;",
            &[],
        )?
        .l()?;
    Ok(Some(mutated))
}

pub fn load_animated(
    env: &mut JNIEnv,
    address: &str,
    view: &JObject,
    maximum_width: i32,
    maximum_height: i32,
) -> Result<()> {
    if let Some(drawable) = cached_animated(env, address, view)? {
        return show_drawable(env, view, &drawable);
    }
    let address = address.to_owned();
    let view = env.new_global_ref(view)?;
    in_background(
        env.get_java_vm()?,
        "load an animated sheet image",
        move |env| fetch_animated(env, address, view, (maximum_width, maximum_height)),
    );
    Ok(())
}
