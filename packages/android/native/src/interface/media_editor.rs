use astral_core::app;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};

use crate::runtime::bridge::log;
use crate::{host::content, host::intents, launch::activities, runtime::java};

const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;
const SAVED_FOLDER: &str = "Pictures/Discord";

fn image_type(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        riff if riff.get(..4) == Some(b"RIFF") && riff.get(8..12) == Some(b"WEBP") => "image/webp",
        _ => "image/png",
    }
}

fn store<'local>(
    env: &mut JNIEnv<'local>,
    bytes: &[u8],
    kind: &str,
) -> Result<Option<JObject<'local>>> {
    let context = content::application(env)?;
    let extension = kind.trim_start_matches("image/");
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or_default();
    let name = format!("astral-{millis}.{extension}");
    let collection = env
        .get_static_field(
            "android/provider/MediaStore$Images$Media",
            "EXTERNAL_CONTENT_URI",
            "Landroid/net/Uri;",
        )?
        .l()?;
    let entries = [
        ("_display_name", name.as_str()),
        ("mime_type", kind),
        ("relative_path", SAVED_FOLDER),
    ];
    intents::insert_bytes(env, &context, &collection, &entries, bytes)
}

fn open_editor(env: &mut JNIEnv, uri: &JObject, kind: &str) -> Result<()> {
    let uri = env.new_global_ref(uri)?;
    let kind = kind.to_owned();
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        let edit = intents::new(env, intents::ACTION_EDIT)?;
        let kind = env.new_string(&kind)?;
        env.call_method(
            &edit,
            "setDataAndType",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(uri.as_obj()), JValue::Object(&kind)],
        )?;
        intents::grant_uri_access(env, &edit)?;
        let chooser = intents::chooser(env, &edit)?;
        intents::start(env, &activity, &chooser)
    })
}

fn save_and_edit(vm: &JavaVM, address: &str) -> bool {
    if !address.starts_with("https://") {
        return false;
    }
    let Some(bytes) = astral_core::network::http::fetch_https(address, IMAGE_LIMIT) else {
        log(&format!(
            "Failed to download the image to edit from {address}"
        ));
        return false;
    };
    let kind = image_type(&bytes);
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    let opened = java::attempt(&mut env, |env| {
        let Some(uri) = store(env, &bytes, kind)? else {
            return Ok(false);
        };
        open_editor(env, &uri, kind)?;
        Ok(true)
    });
    if opened.is_none() {
        log(&format!("Failed to save the image to edit from {address}"));
    }
    opened.unwrap_or(false)
}

pub fn edit(vm: JavaVM, request: u64, address: String) {
    std::thread::spawn(move || {
        app::complete_media_edit(request, save_and_edit(&vm, &address));
    });
}
