use std::time::Duration;

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use crate::{host::intents, interface::screen_geometry, launch::activities, runtime::java};

const TOAST_SHORT: i32 = 0;
const TOAST_LONG: i32 = 1;
const HAPTIC_LONG_PRESS: i32 = 0;
const HAPTIC_VIRTUAL_KEY: i32 = 1;
const HAPTIC_KEYBOARD_TAP: i32 = 3;
const ANDROID_O_MR1: i32 = 27;
const ANDROID_Q: i32 = 29;
const ACCESSIBILITY_CLICK: i32 = 16;
const FILE_SCHEME: &str = "file://";
const DISCORD_CHANNELS: &str = "https://discord.com/channels/";
const PRESS_TIMEOUT: Duration = Duration::from_secs(2);

pub fn toast(env: &mut JNIEnv, context: &JObject, message: &str, long: bool) -> Result<()> {
    let message = env.new_string(message)?;
    let duration = if long { TOAST_LONG } else { TOAST_SHORT };
    let toast = env
        .call_static_method(
            "android/widget/Toast",
            "makeText",
            "(Landroid/content/Context;Ljava/lang/CharSequence;I)Landroid/widget/Toast;",
            &[
                JValue::Object(context),
                JValue::Object(&message),
                JValue::Int(duration),
            ],
        )?
        .l()?;
    env.call_method(&toast, "show", "()V", &[])?;
    Ok(())
}

fn on_usable_main<F>(env: &mut JNIEnv, work: F) -> Result<()>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>, &JObject<'any>) -> Result<()> + Send + 'static,
{
    java::on_main(env, move |env| match activities::usable_main(env)? {
        Some(activity) => work(env, &activity),
        None => Ok(()),
    })
}

pub fn trigger_haptic(env: &mut JNIEnv, strength: &str) -> Result<()> {
    let feedback = match strength {
        "light" if java::sdk_level(env)? >= ANDROID_O_MR1 => HAPTIC_KEYBOARD_TAP,
        "light" | "medium" => HAPTIC_VIRTUAL_KEY,
        "heavy" => HAPTIC_LONG_PRESS,
        _ => return Ok(()),
    };
    on_usable_main(env, move |env, activity| {
        let decor = screen_geometry::decor_view(env, activity)?;
        env.call_method(
            &decor,
            "performHapticFeedback",
            "(I)Z",
            &[JValue::Int(feedback)],
        )?;
        Ok(())
    })
}

pub fn announce(env: &mut JNIEnv, text: String) -> Result<()> {
    on_usable_main(env, move |env, activity| {
        let decor = screen_geometry::decor_view(env, activity)?;
        let text = env.new_string(&text)?;
        env.call_method(
            &decor,
            "announceForAccessibility",
            "(Ljava/lang/CharSequence;)V",
            &[JValue::Object(&text)],
        )?;
        Ok(())
    })
}

fn clipboard<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<JObject<'local>> {
    intents::system_service(env, context, "clipboard")
}

fn copy(
    env: &mut JNIEnv,
    label: &'static str,
    value: String,
    notice: &'static str,
    long: bool,
) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        let manager = clipboard(env, &activity)?;
        if manager.is_null() {
            return Ok(());
        }
        let label = env.new_string(label)?;
        let value = env.new_string(&value)?;
        let clip = env
            .call_static_method(
                "android/content/ClipData",
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[JValue::Object(&label), JValue::Object(&value)],
            )?
            .l()?;
        env.call_method(
            &manager,
            "setPrimaryClip",
            "(Landroid/content/ClipData;)V",
            &[JValue::Object(&clip)],
        )?;
        toast(env, &activity, notice, long)
    })
}

const CLIPBOARD_FOLDER: &str = "astral/clipboard";
const FILE_PROVIDER_SUFFIX: &str = ".file-provider";
const FILE_PROVIDER_FILES: &str = "files";

fn image_extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => return None,
    })
}

fn files_directory(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let directory = env
        .call_method(context, "getFilesDir", "()Ljava/io/File;", &[])?
        .l()?;
    let path = env
        .call_method(&directory, "getAbsolutePath", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &path)
}

fn stage_clipboard_image(files: &str, data: &[u8], extension: &str) -> Option<String> {
    let folder = std::path::Path::new(files).join(CLIPBOARD_FOLDER);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).ok()?;
    let name = format!("image.{extension}");
    std::fs::write(folder.join(&name), data).ok()?;
    Some(format!("{CLIPBOARD_FOLDER}/{name}"))
}

fn share_image_clip(env: &mut JNIEnv, activity: &JObject, relative: &str) -> Result<()> {
    let manager = clipboard(env, activity)?;
    if manager.is_null() {
        return Ok(());
    }
    let package = intents::package_name(env, activity)?;
    let package = java::text(env, &package)?;
    let address = env.new_string(format!(
        "content://{package}{FILE_PROVIDER_SUFFIX}/{FILE_PROVIDER_FILES}/{relative}"
    ))?;
    let uri = env
        .call_static_method(
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&address)],
        )?
        .l()?;
    let resolver = env
        .call_method(
            activity,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )?
        .l()?;
    let label = env.new_string("astral image")?;
    let clip = env
        .call_static_method(
            "android/content/ClipData",
            "newUri",
            "(Landroid/content/ContentResolver;Ljava/lang/CharSequence;Landroid/net/Uri;)Landroid/content/ClipData;",
            &[JValue::Object(&resolver), JValue::Object(&label), JValue::Object(&uri)],
        )?
        .l()?;
    env.call_method(
        &manager,
        "setPrimaryClip",
        "(Landroid/content/ClipData;)V",
        &[JValue::Object(&clip)],
    )?;
    toast(env, activity, "Copied", false)
}

pub fn copy_image(env: &mut JNIEnv, data: &[u8], mime: &str) -> Result<bool> {
    let Some(extension) = image_extension(mime) else {
        return Ok(false);
    };
    let Some(activity) = activities::main(env)? else {
        return Ok(false);
    };
    let files = files_directory(env, &activity)?;
    let Some(relative) = stage_clipboard_image(&files, data, extension) else {
        return Ok(false);
    };
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        share_image_clip(env, &activity, &relative)
    })?;
    Ok(true)
}

pub fn copy_text(env: &mut JNIEnv, value: String) -> Result<()> {
    copy(env, "astral", value, "Copied", false)
}

pub fn open_report(env: &mut JNIEnv, report: String) -> Result<()> {
    copy(env, "astral report", report, "Report copied", true)
}

pub fn paste_text(env: &mut JNIEnv) -> Result<Option<String>> {
    let Some(activity) = activities::main(env)? else {
        return Ok(None);
    };
    let manager = clipboard(env, &activity)?;
    if manager.is_null() {
        return Ok(None);
    }
    let clip = env
        .call_method(
            &manager,
            "getPrimaryClip",
            "()Landroid/content/ClipData;",
            &[],
        )?
        .l()?;
    if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? == 0 {
        return Ok(None);
    }
    let item = env
        .call_method(
            &clip,
            "getItemAt",
            "(I)Landroid/content/ClipData$Item;",
            &[JValue::Int(0)],
        )?
        .l()?;
    let text = env
        .call_method(
            &item,
            "coerceToText",
            "(Landroid/content/Context;)Ljava/lang/CharSequence;",
            &[JValue::Object(&activity)],
        )?
        .l()?;
    if text.is_null() {
        return Ok(None);
    }
    let text = env
        .call_method(&text, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &text).map(Some)
}

pub fn open_url(env: &mut JNIEnv, url: String) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        let intent = intents::view(env, &url)?;
        if url.starts_with(DISCORD_CHANNELS) {
            let package = intents::package_name(env, &activity)?;
            intents::set_package(env, &intent, &package)?;
        }
        intents::start(env, &activity, &intent)
    })
}

fn save_to_downloads(env: &mut JNIEnv, context: &JObject, path: &str) -> Result<bool> {
    let file = std::path::Path::new(path);
    if !file.is_file() || java::sdk_level(env)? < ANDROID_Q {
        return Ok(false);
    }
    let Ok(bytes) = std::fs::read(file) else {
        return Ok(false);
    };
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = file
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = intents::mime_for_extension(env, &extension)?
        .unwrap_or_else(|| "application/octet-stream".to_owned());
    let collection = env
        .get_static_field(
            "android/provider/MediaStore$Downloads",
            "EXTERNAL_CONTENT_URI",
            "Landroid/net/Uri;",
        )?
        .l()?;
    let entries = [
        ("_display_name", name.as_str()),
        ("mime_type", mime.as_str()),
        ("relative_path", "Download"),
    ];
    let saved = intents::insert_bytes(env, context, &collection, &entries, &bytes)?.is_some();
    if saved {
        let _ = std::fs::remove_file(file);
    }
    Ok(saved)
}

pub fn share_text(env: &mut JNIEnv, text: &str) -> Result<bool> {
    let Some(activity) = activities::main(env)? else {
        return Ok(false);
    };
    if text.is_empty() {
        return Ok(false);
    }
    if let Some(path) = text.strip_prefix(FILE_SCHEME) {
        return Ok(
            java::attempt(env, |env| save_to_downloads(env, &activity, path)).unwrap_or(false),
        );
    }
    let text = text.to_owned();
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        let send = intents::new(env, intents::ACTION_SEND)?;
        let kind = env.new_string("text/plain")?;
        env.call_method(
            &send,
            "setType",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(&kind)],
        )?;
        intents::put_text(env, &send, "android.intent.extra.TEXT", &text)?;
        let chooser = intents::chooser(env, &send)?;
        intents::start(env, &activity, &chooser)
    })?;
    Ok(true)
}

fn children<'local>(env: &mut JNIEnv<'local>, view: &JObject) -> Result<Vec<JObject<'local>>> {
    if !env.is_instance_of(view, "android/view/ViewGroup")? {
        return Ok(Vec::new());
    }
    let count = env.call_method(view, "getChildCount", "()I", &[])?.i()?;
    let mut found = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for index in 0..count {
        found.push(
            env.call_method(
                view,
                "getChildAt",
                "(I)Landroid/view/View;",
                &[JValue::Int(index)],
            )?
            .l()?,
        );
    }
    Ok(found)
}

fn is_shown(env: &mut JNIEnv, view: &JObject) -> Result<bool> {
    env.call_method(view, "isShown", "()Z", &[])?.z()
}

fn find_composer<'local>(
    env: &mut JNIEnv<'local>,
    view: JObject<'local>,
) -> Result<Option<JObject<'local>>> {
    if env.is_instance_of(&view, "android/widget/EditText")? && is_shown(env, &view)? {
        return Ok(Some(view));
    }
    for child in children(env, &view)? {
        if let Some(found) = find_composer(env, child)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn type_into_composer(
    env: &mut JNIEnv,
    activity: &JObject,
    text: &str,
    replace: bool,
) -> Result<()> {
    let focused = env
        .call_method(activity, "getCurrentFocus", "()Landroid/view/View;", &[])?
        .l()?;
    let field = if !focused.is_null() && env.is_instance_of(&focused, "android/widget/EditText")? {
        Some(focused)
    } else {
        let decor = screen_geometry::decor_view(env, activity)?;
        find_composer(env, decor)?
    };
    let Some(field) = field else {
        return Ok(());
    };
    env.call_method(&field, "requestFocus", "()Z", &[])?;
    let editable = env
        .call_method(&field, "getText", "()Landroid/text/Editable;", &[])?
        .l()?;
    let text = env.new_string(text)?;
    if replace {
        let length = env.call_method(&editable, "length", "()I", &[])?.i()?;
        env.call_method(
            &editable,
            "replace",
            "(IILjava/lang/CharSequence;)Landroid/text/Editable;",
            &[JValue::Int(0), JValue::Int(length), JValue::Object(&text)],
        )?;
    } else {
        let start = env
            .call_method(&field, "getSelectionStart", "()I", &[])?
            .i()?
            .max(0);
        env.call_method(
            &editable,
            "insert",
            "(ILjava/lang/CharSequence;)Landroid/text/Editable;",
            &[JValue::Int(start), JValue::Object(&text)],
        )?;
    }
    Ok(())
}

pub fn insert_composer_text(env: &mut JNIEnv, text: String, replace: bool) -> Result<bool> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::main(env)? else {
            return Ok(());
        };
        let typed = type_into_composer(env, &activity, &text, replace);
        java::log_failure(env, "type into the chat input", typed);
        Ok(())
    })?;
    Ok(true)
}

fn view_identifier(env: &mut JNIEnv, view: &JObject) -> Option<String> {
    java::attempt(env, |env| {
        let info = env
            .call_method(
                view,
                "createAccessibilityNodeInfo",
                "()Landroid/view/accessibility/AccessibilityNodeInfo;",
                &[],
            )?
            .l()?;
        let name = env
            .call_method(&info, "getViewIdResourceName", "()Ljava/lang/String;", &[])?
            .l()?;
        if name.is_null() {
            return Ok(None);
        }
        java::text(env, &name).map(Some)
    })
    .flatten()
}

fn identified_view<'local>(
    env: &mut JNIEnv<'local>,
    view: JObject<'local>,
    identifier: &str,
    prefix: bool,
) -> Result<Option<JObject<'local>>> {
    if !is_shown(env, &view)? {
        return Ok(None);
    }
    if let Some(own) = view_identifier(env, &view) {
        let matches = if prefix {
            own.starts_with(identifier)
        } else {
            own == identifier
        };
        if matches {
            return Ok(Some(view));
        }
    }
    for child in children(env, &view)?.into_iter().rev() {
        if let Some(found) = identified_view(env, child, identifier, prefix)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn collect_clickable<'local>(
    env: &mut JNIEnv<'local>,
    view: JObject<'local>,
    anchor: &JObject,
    found: &mut Vec<JObject<'local>>,
) -> Result<()> {
    if !is_shown(env, &view)? {
        return Ok(());
    }
    let nested = children(env, &view)?;
    if env.call_method(&view, "isClickable", "()Z", &[])?.z()?
        || env.is_same_object(&view, anchor)?
    {
        found.push(view);
    }
    for child in nested {
        collect_clickable(env, child, anchor, found)?;
    }
    Ok(())
}

fn clickable_after<'local>(
    env: &mut JNIEnv<'local>,
    root: JObject<'local>,
    anchor: &JObject,
    after: usize,
) -> Result<Option<JObject<'local>>> {
    let mut clickable = Vec::new();
    collect_clickable(env, root, anchor, &mut clickable)?;
    let mut position = None;
    for (index, view) in clickable.iter().enumerate() {
        if env.is_same_object(view, anchor)? {
            position = Some(index);
            break;
        }
    }
    Ok(position.and_then(|index| clickable.into_iter().nth(index + after)))
}

fn press(env: &mut JNIEnv, identifier: &str, prefix: bool, after: i64) -> Result<bool> {
    let Some(activity) = activities::main(env)? else {
        return Ok(false);
    };
    let root = screen_geometry::decor_view(env, &activity)?;
    let search_root = env.new_local_ref(&root)?;
    let Some(view) = identified_view(env, search_root, identifier, prefix)? else {
        return Ok(false);
    };
    let target = match usize::try_from(after).ok().filter(|after| *after > 0) {
        Some(after) => match clickable_after(env, root, &view, after)? {
            Some(target) => target,
            None => return Ok(false),
        },
        None => view,
    };
    let clicked = env
        .call_method(
            &target,
            "performAccessibilityAction",
            "(ILandroid/os/Bundle;)Z",
            &[
                JValue::Int(ACCESSIBILITY_CLICK),
                JValue::Object(&JObject::null()),
            ],
        )?
        .z()?;
    if clicked {
        return Ok(true);
    }
    env.call_method(&target, "performClick", "()Z", &[])?.z()
}

pub fn press_node(env: &mut JNIEnv, identifier: String, prefix: bool, after: i64) -> Result<bool> {
    let pressed = java::on_main_sync(env, PRESS_TIMEOUT, move |env| {
        Ok(java::attempt(env, |env| press(env, &identifier, prefix, after)).unwrap_or(false))
    })?;
    Ok(pressed.unwrap_or(false))
}
