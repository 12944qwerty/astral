use std::sync::Mutex;

use astral_core::app::{self, FILE_UNREADABLE};
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JClass, JObject, JValue};

use crate::host::content::{self, Query};
use crate::runtime::bridge::log;
use crate::{
    host::intents, host::sync_folder, host::system_actions, launch::activities, runtime::java,
    runtime::reflection,
};

const EXPORT_BACKUP_REQUEST: i32 = 0xA571;
const IMPORT_BACKUP_REQUEST: i32 = 0xA572;
const SYNC_FOLDER_REQUEST: i32 = 0xA573;
const PICK_FILE_REQUEST: i32 = 0xA574;
const OWN_REQUESTS: [i32; 4] = [
    EXPORT_BACKUP_REQUEST,
    IMPORT_BACKUP_REQUEST,
    SYNC_FOLDER_REQUEST,
    PICK_FILE_REQUEST,
];
const RESULT_OK: i32 = -1;
const MAXIMUM_BACKUP_BYTES: usize = 1 << 20;
const BACKUP_NAME: &str = "astral-backup.toml";
const BACKUP_TYPE: &str = "application/toml";
const DISPLAY_NAME: &str = "_display_name";

static PENDING_EXPORT: Mutex<Option<String>> = Mutex::new(None);
static PENDING_FILE_PICK: Mutex<Option<u64>> = Mutex::new(None);

fn pending_export() -> std::sync::MutexGuard<'static, Option<String>> {
    PENDING_EXPORT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn pending_file_pick() -> std::sync::MutexGuard<'static, Option<u64>> {
    PENDING_FILE_PICK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn show_status(env: &mut JNIEnv, activity: &JObject, message: &str) {
    let shown = env.new_global_ref(activity).and_then(|activity| {
        let message = message.to_owned();
        java::on_main(env, move |env| {
            system_actions::toast(env, activity.as_obj(), &message, true)
        })
    });
    java::log_failure(env, "show a backup status", shown);
}

fn usable_activity<'local>(env: &mut JNIEnv<'local>) -> Result<Option<JObject<'local>>> {
    activities::usable_main(env)
}

fn start_picker(env: &mut JNIEnv, activity: &JObject, intent: &JObject, request: i32) -> bool {
    match intents::start_for_result(env, activity, intent, request) {
        Ok(()) => true,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to open the document picker: {described}"));
            false
        }
    }
}

fn open_document_picker(
    env: &mut JNIEnv,
    request: i32,
    build: for<'local> fn(&mut JNIEnv<'local>) -> Result<JObject<'local>>,
) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = usable_activity(env)? else {
            log("Phoenix is not visible; the document picker could not open");
            return Ok(());
        };
        let intent = build(env)?;
        if !start_picker(env, &activity, &intent, request) {
            show_status(env, &activity, "Could not open the document picker");
        }
        Ok(())
    })
}

fn import_intent<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    let intent = intents::openable_document(env, intents::ACTION_OPEN_DOCUMENT, "*/*")?;
    intents::put_texts(
        env,
        &intent,
        intents::EXTRA_MIME_TYPES,
        &[BACKUP_TYPE, "text/plain"],
    )?;
    Ok(intent)
}

fn folder_intent<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    let intent = intents::new(env, intents::ACTION_OPEN_DOCUMENT_TREE)?;
    intents::grant_persistable_tree_access(env, &intent)?;
    Ok(intent)
}

pub fn import_backup(env: &mut JNIEnv) -> Result<()> {
    open_document_picker(env, IMPORT_BACKUP_REQUEST, import_intent)
}

pub fn choose_sync_folder(env: &mut JNIEnv) -> Result<()> {
    open_document_picker(env, SYNC_FOLDER_REQUEST, folder_intent)
}

pub fn export_backup(env: &mut JNIEnv) -> Result<()> {
    java::on_main(env, |env| {
        let Some(activity) = usable_activity(env)? else {
            return Ok(());
        };
        let contents = app::export_backup();
        if contents.is_empty() {
            show_status(env, &activity, "Could not create the backup");
            return Ok(());
        }
        *pending_export() = Some(contents);
        let intent = intents::openable_document(env, intents::ACTION_CREATE_DOCUMENT, BACKUP_TYPE)?;
        intents::put_text(env, &intent, intents::EXTRA_TITLE, BACKUP_NAME)?;
        if !start_picker(env, &activity, &intent, EXPORT_BACKUP_REQUEST) {
            *pending_export() = None;
            show_status(env, &activity, "Could not open the document picker");
        }
        Ok(())
    })
}

fn picker_types(env: &mut JNIEnv, extensions: &str) -> Result<Vec<String>> {
    let mut types: Vec<String> = Vec::new();
    for extension in extensions
        .split('\n')
        .filter(|extension| !extension.is_empty())
    {
        if let Some(kind) = intents::mime_for_extension(env, extension)?
            && !types.contains(&kind)
        {
            types.push(kind);
        }
    }
    Ok(types)
}

fn fail_pick(request: u64, reason: &str) {
    app::complete_file_pick(request, None, None, Some(reason));
}

pub fn pick_file(env: &mut JNIEnv, request: u64, extensions: String) -> Result<()> {
    java::on_main(env, move |env| {
        if pending_file_pick().is_some() {
            fail_pick(request, "picker_busy");
            return Ok(());
        }
        let Some(activity) = usable_activity(env)? else {
            fail_pick(request, "picker_unavailable");
            return Ok(());
        };
        let types = picker_types(env, &extensions)?;
        let kind = match types.as_slice() {
            [only] => only.as_str(),
            _ => "*/*",
        };
        let intent = intents::openable_document(env, intents::ACTION_OPEN_DOCUMENT, kind)?;
        if !types.is_empty() {
            let types: Vec<&str> = types.iter().map(String::as_str).collect();
            intents::put_texts(env, &intent, intents::EXTRA_MIME_TYPES, &types)?;
        }
        *pending_file_pick() = Some(request);
        if !start_picker(env, &activity, &intent, PICK_FILE_REQUEST) {
            *pending_file_pick() = None;
            fail_pick(request, "picker_unavailable");
        }
        Ok(())
    })
}

pub fn cancel_file_pick(env: &mut JNIEnv, request: u64) -> Result<()> {
    java::on_main(env, move |env| {
        {
            let mut pending = pending_file_pick();
            if *pending != Some(request) {
                return Ok(());
            }
            *pending = None;
        }
        if let Some(activity) = activities::main(env)? {
            env.call_method(
                &activity,
                "finishActivity",
                "(I)V",
                &[JValue::Int(PICK_FILE_REQUEST)],
            )?;
        }
        Ok(())
    })
}

fn display_name(env: &mut JNIEnv, resolver: &JObject, uri: &JObject) -> Result<Option<String>> {
    let query = Query {
        columns: &[DISPLAY_NAME],
        selection: None,
        arguments: &[],
        order: None,
    };
    let cursor = content::query(env, resolver, uri, &query)?;
    if cursor.is_null() {
        return Ok(None);
    }
    let found = env
        .call_method(&cursor, "moveToFirst", "()Z", &[])?
        .z()?
        .then(|| content::cursor_text(env, &cursor, 0))
        .transpose();
    content::close(env, &cursor);
    found
}

fn last_segment(env: &mut JNIEnv, uri: &JObject) -> Result<Option<String>> {
    let segment = env
        .call_method(uri, "getLastPathSegment", "()Ljava/lang/String;", &[])?
        .l()?;
    if segment.is_null() {
        return Ok(None);
    }
    let segment = java::text(env, &segment)?;
    Ok(Some(
        segment.rsplit('/').next().unwrap_or_default().to_owned(),
    ))
}

fn picked_name(env: &mut JNIEnv, resolver: &JObject, uri: &JObject) -> String {
    if let Some(name) = java::attempt(env, |env| display_name(env, resolver, uri)).flatten() {
        return name;
    }
    java::attempt(env, |env| last_segment(env, uri))
        .flatten()
        .unwrap_or_else(|| "file".to_owned())
}

fn picked_descriptor(env: &mut JNIEnv, resolver: &JObject, uri: &JObject) -> Result<i32> {
    let mode = env.new_string("r")?;
    let descriptor = env
        .call_method(
            resolver,
            "openFileDescriptor",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
            &[JValue::Object(uri), JValue::Object(&mode)],
        )?
        .l()?;
    if descriptor.is_null() {
        return Ok(-1);
    }
    env.call_method(&descriptor, "detachFd", "()I", &[])?.i()
}

fn complete_pick(env: &mut JNIEnv, activity: &JObject, request: u64, uri: &JObject) -> Result<()> {
    let resolver = content::resolver(env, activity)?;
    let name = picked_name(env, &resolver, uri);
    let descriptor = match picked_descriptor(env, &resolver, uri) {
        Ok(descriptor) => descriptor,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!(
                "Failed to open the picked file {name}: {described}"
            ));
            -1
        }
    };
    if descriptor < 0 {
        app::complete_file_pick(request, None, None, Some(FILE_UNREADABLE));
        return Ok(());
    }
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(descriptor) };
    app::complete_file_pick_from(request, &name, file);
    Ok(())
}

fn write_backup(
    env: &mut JNIEnv,
    activity: &JObject,
    uri: &JObject,
    contents: &str,
) -> Result<bool> {
    let resolver = content::resolver(env, activity)?;
    let stream = env
        .call_method(
            &resolver,
            "openOutputStream",
            "(Landroid/net/Uri;)Ljava/io/OutputStream;",
            &[JValue::Object(uri)],
        )?
        .l()?;
    if stream.is_null() {
        return Ok(false);
    }
    let written = content::write_stream(env, &stream, contents.as_bytes());
    content::close(env, &stream);
    written.map(|()| true)
}

fn save_backup(env: &mut JNIEnv, activity: &JObject, uri: &JObject) {
    let contents = pending_export().take().unwrap_or_else(app::export_backup);
    if contents.is_empty() {
        show_status(env, activity, "Could not create the backup");
        return;
    }
    let saved =
        java::attempt(env, |env| write_backup(env, activity, uri, &contents)).unwrap_or(false);
    let message = if saved {
        "Backup exported"
    } else {
        "Could not write the backup"
    };
    show_status(env, activity, message);
}

fn read_backup(env: &mut JNIEnv, activity: &JObject, uri: &JObject) -> Result<Option<Vec<u8>>> {
    let resolver = content::resolver(env, activity)?;
    let stream = env
        .call_method(
            &resolver,
            "openInputStream",
            "(Landroid/net/Uri;)Ljava/io/InputStream;",
            &[JValue::Object(uri)],
        )?
        .l()?;
    if stream.is_null() {
        return Ok(None);
    }
    let read = content::read_stream(env, &stream);
    content::close(env, &stream);
    read.map(Some)
}

fn load_backup(env: &mut JNIEnv, activity: &JObject, uri: &JObject) {
    let message = match java::attempt(env, |env| read_backup(env, activity, uri)).flatten() {
        None => "Could not import the backup".to_owned(),
        Some(bytes) if bytes.len() > MAXIMUM_BACKUP_BYTES => "Backup exceeds 1 MiB".to_owned(),
        Some(bytes) => match app::apply_backup(&String::from_utf8_lossy(&bytes)) {
            Some(failure) => failure,
            None => "Settings imported".to_owned(),
        },
    };
    show_status(env, activity, &message);
}

fn follow_result(
    env: &mut JNIEnv,
    activity: &JObject,
    request: i32,
    result: i32,
    data: &JObject,
) -> Result<()> {
    let uri = if result == RESULT_OK {
        intents::data(env, data)?
    } else {
        None
    };
    match request {
        SYNC_FOLDER_REQUEST => {
            if let Some(tree) = uri {
                sync_folder::chosen(env, activity, &tree)?;
            }
        }
        PICK_FILE_REQUEST => {
            let Some(id) = pending_file_pick().take() else {
                return Ok(());
            };
            match uri {
                Some(uri) => complete_pick(env, activity, id, &uri)?,
                None => fail_pick(id, "cancelled"),
            }
        }
        _ => {
            if result == RESULT_OK {
                match uri {
                    None => show_status(env, activity, "No document was selected"),
                    Some(uri) if request == EXPORT_BACKUP_REQUEST => {
                        save_backup(env, activity, &uri)
                    }
                    Some(uri) => load_backup(env, activity, &uri),
                }
            }
            if request == EXPORT_BACKUP_REQUEST {
                *pending_export() = None;
            }
        }
    }
    Ok(())
}

fn int_argument(env: &mut JNIEnv, chain: &JObject, index: i32) -> Result<Option<i32>> {
    let boxed = java::argument(env, chain, index)?;
    if boxed.is_null() {
        return Ok(None);
    }
    Ok(Some(env.call_method(&boxed, "intValue", "()I", &[])?.i()?))
}

fn activity_result<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject<'local>,
) -> Result<JObject<'local>> {
    let Some(request) =
        int_argument(env, chain, 0)?.filter(|request| OWN_REQUESTS.contains(request))
    else {
        return java::proceed(env, chain);
    };
    let returned = java::proceed(env, chain)?;
    let activity = java::this_object(env, chain)?;
    let result = int_argument(env, chain, 1)?.unwrap_or(0);
    let data = java::argument(env, chain, 2)?;
    let followed = follow_result(env, &activity, request, result, &data);
    java::log_failure(env, "handle a document picker result", followed);
    Ok(returned)
}

fn result_method<'local>(
    env: &mut JNIEnv<'local>,
    activity: &JClass,
) -> Result<Option<JObject<'local>>> {
    let int = reflection::primitive(env, "java/lang/Integer")?;
    let intent = env.find_class("android/content/Intent")?;
    let mut current = Some(JClass::from(env.new_local_ref(activity)?));
    while let Some(class) = current {
        match java::declared_method(env, &class, "onActivityResult", &[&int, &int, &intent]) {
            Ok(method) => return Ok(Some(method)),
            Err(jni::errors::Error::JavaException) => env.exception_clear()?,
            Err(other) => return Err(other),
        }
        current = reflection::superclass(env, &class)?;
    }
    Ok(None)
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let activity = java::first_discord_class(env, activities::main_activity_names(), false)?;
    let Some(method) = result_method(env, &activity)? else {
        log("Phoenix activity has no document result callback; backups stay unavailable");
        return Ok(());
    };
    java::hook(env, &method, activity_result)?;
    log("Hooked Phoenix document picker results");
    Ok(())
}
