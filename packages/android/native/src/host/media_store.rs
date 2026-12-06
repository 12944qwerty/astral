use std::time::Duration;

use astral_core::app;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};
use serde_json::{Value, json};

use crate::host::content::{self, Query};
use crate::runtime::bridge::log;
use crate::runtime::java;

const MEDIA_TYPE_IMAGE: i32 = 1;
const MEDIA_TYPE_VIDEO: i32 = 3;
const RECENT_WINDOW_SECONDS: i64 = 15;
const FIRST_LOOK: Duration = Duration::from_millis(600);
const LOOK_INTERVAL: Duration = Duration::from_millis(500);
const LOOKS: usize = 12;
const ANDROID_Q: i32 = 29;
const MILLISECONDS: f64 = 1000.0;

struct SavedItem {
    id: i64,
    relative_path: String,
    video: bool,
}

fn files<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    let volume = env.new_string("external")?;
    env.call_static_method(
        "android/provider/MediaStore$Files",
        "getContentUri",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[JValue::Object(&volume)],
    )?
    .l()
}

fn collection<'local>(env: &mut JNIEnv<'local>, video: bool) -> Result<JObject<'local>> {
    let class = if video {
        "android/provider/MediaStore$Video$Media"
    } else {
        "android/provider/MediaStore$Images$Media"
    };
    env.get_static_field(class, "EXTERNAL_CONTENT_URI", "Landroid/net/Uri;")?
        .l()
}

fn newest_saved_item(
    env: &mut JNIEnv,
    context: &JObject,
    since_ms: i64,
) -> Result<Option<SavedItem>> {
    let earliest = (since_ms / 1000 - RECENT_WINDOW_SECONDS).to_string();
    let package = env
        .call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()?;
    let package = java::text(env, &package)?;
    let selection = format!(
        "date_added >= ? AND owner_package_name = ? AND media_type IN ({MEDIA_TYPE_IMAGE}, {MEDIA_TYPE_VIDEO})"
    );
    let resolver = content::resolver(env, context)?;
    let uri = files(env)?;
    let cursor = content::query(
        env,
        &resolver,
        &uri,
        &Query {
            columns: &["_id", "relative_path", "media_type"],
            selection: Some(&selection),
            arguments: &[&earliest, &package],
            order: Some("date_added DESC"),
        },
    )?;
    if cursor.is_null() {
        return Ok(None);
    }
    let item = if env.call_method(&cursor, "moveToFirst", "()Z", &[])?.z()? {
        Some(SavedItem {
            id: content::cursor_long(env, &cursor, 0)?.unwrap_or(0),
            relative_path: content::cursor_text(env, &cursor, 1)?,
            video: env
                .call_method(&cursor, "getInt", "(I)I", &[JValue::Int(2)])?
                .i()?
                == MEDIA_TYPE_VIDEO,
        })
    } else {
        None
    };
    content::close(env, &cursor);
    Ok(item)
}

fn move_item(env: &mut JNIEnv, context: &JObject, item: &SavedItem, album: &str) -> Result<bool> {
    let root = if item.video { "Movies" } else { "Pictures" };
    let target = format!("{root}/{album}/");
    if item.relative_path == target {
        return Ok(true);
    }
    let values = env.new_object("android/content/ContentValues", "()V", &[])?;
    let key = env.new_string("relative_path")?;
    let target = env.new_string(&target)?;
    env.call_method(
        &values,
        "put",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[JValue::Object(&key), JValue::Object(&target)],
    )?;
    let collection = collection(env, item.video)?;
    let uri = content::with_id(env, &collection, item.id)?;
    let resolver = content::resolver(env, context)?;
    let updated = env
        .call_method(
            &resolver,
            "update",
            "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I",
            &[JValue::Object(&uri), JValue::Object(&values), JValue::Object(&JObject::null()), JValue::Object(&JObject::null())],
        )?
        .i()?;
    Ok(updated > 0)
}

fn file_into_album(env: &mut JNIEnv, album: &str, since_ms: i64) -> Result<()> {
    if java::sdk_level(env)? < ANDROID_Q {
        return Ok(());
    }
    let context = content::application(env)?;
    std::thread::sleep(FIRST_LOOK);
    for _ in 0..LOOKS {
        let moved = env.with_local_frame(32, |env| {
            match newest_saved_item(env, &context, since_ms)? {
                Some(item) => move_item(env, &context, &item, album),
                None => Ok(false),
            }
        })?;
        if moved {
            return Ok(());
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
    log(&format!(
        "Failed to file saved media into album {album}: found no newly saved item"
    ));
    Ok(())
}

pub fn file_saved(vm: JavaVM, album: String, since_ms: i64) -> bool {
    if album.is_empty() {
        return false;
    }
    std::thread::Builder::new()
        .name("astral-saved-media".to_owned())
        .spawn(move || {
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let filed = file_into_album(&mut env, &album, since_ms);
            java::log_failure(
                &mut env,
                &format!("file saved media into album {album}"),
                filed,
            );
        })
        .is_ok()
}

fn picked(env: &mut JNIEnv, limit: usize) -> Result<Vec<Value>> {
    let context = content::application(env)?;
    let resolver = content::resolver(env, &context)?;
    let uri = files(env)?;
    let (image, video) = (MEDIA_TYPE_IMAGE.to_string(), MEDIA_TYPE_VIDEO.to_string());
    let cursor = content::query(
        env,
        &resolver,
        &uri,
        &Query {
            columns: &["_size", "media_type", "duration", "_id"],
            selection: Some("media_type IN (?, ?)"),
            arguments: &[&image, &video],
            order: Some("date_added DESC"),
        },
    )?;
    if cursor.is_null() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    while entries.len() < limit && env.call_method(&cursor, "moveToNext", "()Z", &[])?.z()? {
        let entry = env.with_local_frame(16, |env| -> Result<Value> {
            let is_video = env
                .call_method(&cursor, "getInt", "(I)I", &[JValue::Int(1)])?
                .i()?
                == MEDIA_TYPE_VIDEO;
            let collection = collection(env, is_video)?;
            let id = content::cursor_long(env, &cursor, 3)?.unwrap_or(0);
            let item = content::with_id(env, &collection, id)?;
            let item = env
                .call_method(&item, "toString", "()Ljava/lang/String;", &[])?
                .l()?;
            let item = java::text(env, &item)?;
            let duration = if is_video {
                content::cursor_long(env, &cursor, 2)?.map_or(0.0, |ms| ms as f64 / MILLISECONDS)
            } else {
                0.0
            };
            Ok(json!({
                "size": content::cursor_long(env, &cursor, 0)?.unwrap_or(-1),
                "duration": duration,
                "type": if is_video { "video" } else { "image" },
                "source": item,
                "url": item,
            }))
        })?;
        entries.push(entry);
    }
    content::close(env, &cursor);
    Ok(entries)
}

pub fn fetch_picked(vm: JavaVM, limit: i64) {
    let limit = usize::try_from(limit).unwrap_or(0);
    let spawned = std::thread::Builder::new()
        .name("astral-picked-media".to_owned())
        .spawn(move || {
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let entries = match picked(&mut env, limit) {
                Ok(entries) => entries,
                Err(error) => {
                    let described = java::describe_failure(&mut env, &error);
                    log(&format!("Failed to read picker media {limit}: {described}"));
                    Vec::new()
                }
            };
            app::picked_media_fetched(&Value::Array(entries).to_string());
        });
    if let Err(error) = spawned {
        log(&format!("Failed to start reading picker media: {error}"));
    }
}
