use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JClass, JObject, JValue};

use crate::runtime::bridge::log;
use crate::runtime::java;

const PREFERENCES: &str = "shared_prefs/discord_fat_client.xml";
const LAUNCH_CLIENT: &str = "launch_client";
const UNHEALTHY: &str = "unhealthy_phoenix_launches";
const PREFERENCE_TYPES: [&str; 4] = ["string", "int", "boolean", "long"];
const RESOURCE_PREFIX: &str = "assets/astral/";
const BRIDGE_PACKAGES: [&str; 2] = [
    "com.discord.nativeapp.leyline.bridge",
    "com.discord.nativeapp.bridge",
];
const LINKED_CREATOR: &str = "nativeCreateLinked";
const GUEST_CREATORS: [&str; 4] = [
    LINKED_CREATOR,
    "nativeCreate",
    "nativeCreateMapped",
    "nativeCreatePrecompiled",
];
const SAFE_START_WINDOW: Duration = Duration::from_secs(10);
const KEYCODE_VOLUME_DOWN: i32 = 25;
const ACTION_DOWN: i32 = 0;
const CRASH_FILE: &str = "files/astral/java-crash.txt";
const MAXIMUM_TRACE_CHARS: usize = 8192;
const CRASH_MATCH_WINDOW_MS: i64 = 60_000;
const CAPTURE_FOLDER: &str = "files/astral/capture-wire";
const MAXIMUM_CAPTURED_BATCHES: usize = 400;

static CRASH_TRACE: OnceLock<PathBuf> = OnceLock::new();
static CAPTURE: Mutex<Option<(PathBuf, usize)>> = Mutex::new(None);

fn preference_entries(document: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut rest = document;
    while let Some(start) = rest.find('<') {
        let tag = &rest[start + 1..];
        let Some(kind) = PREFERENCE_TYPES
            .iter()
            .find(|kind| tag.starts_with(&format!("{kind} name=\"")))
        else {
            rest = &rest[start + 1..];
            continue;
        };
        let name_start = kind.len() + " name=\"".len();
        let Some(name_length) = tag[name_start..].find('"') else {
            break;
        };
        let name = tag[name_start..name_start + name_length].to_owned();
        let Some(open_end) = tag.find('>') else { break };
        let length = if tag[..open_end].ends_with('/') {
            open_end + 1
        } else {
            let closing = format!("</{kind}>");
            let Some(close) = tag.find(&closing) else {
                break;
            };
            close + closing.len()
        };
        entries.push((name, format!("<{}", &tag[..length])));
        rest = &tag[length..];
    }
    entries
}

fn phoenix_preferences(existing: &str) -> String {
    let kept: String = preference_entries(existing)
        .into_iter()
        .filter(|(name, _)| name != LAUNCH_CLIENT && name != UNHEALTHY)
        .map(|(_, entry)| format!("\n    {}", entry.trim()))
        .collect();
    format!(
        "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map>\n    <string name=\"{LAUNCH_CLIENT}\">phoenix</string>{kept}\n</map>\n"
    )
}

pub fn keep_phoenix(data_directory: &str) -> std::result::Result<(), String> {
    let file = Path::new(data_directory).join(PREFERENCES);
    let existing = std::fs::read_to_string(&file).unwrap_or_default();
    let document = phoenix_preferences(&existing);
    if document == existing {
        return Ok(());
    }
    let parent = file.parent().ok_or("the preferences file has no folder")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let staging = parent.join("discord_fat_client.xml.astral");
    std::fs::write(&staging, document).map_err(|error| error.to_string())?;
    std::fs::rename(&staging, &file)
        .map_err(|error| format!("Failed to replace discord_fat_client.xml: {error}"))?;
    log("Kept Phoenix as Discord's client");
    Ok(())
}

fn resource_folder(
    module_apk: &Path,
    data_directory: &str,
) -> std::result::Result<PathBuf, String> {
    let metadata = std::fs::metadata(module_apk)
        .map_err(|error| format!("{}: {error}", module_apk.display()))?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis());
    Ok(Path::new(data_directory)
        .join("files/astral-resources")
        .join(format!("{modified}-{}", metadata.len())))
}

pub fn extract_resources(
    module_apk: &str,
    data_directory: &str,
) -> std::result::Result<String, String> {
    let apk = Path::new(module_apk);
    let target = resource_folder(apk, data_directory)?;
    let complete = target.join(".complete");
    if complete.is_file() {
        return Ok(target.to_string_lossy().into_owned());
    }
    if let Some(root) = target.parent() {
        let _ = std::fs::remove_dir_all(root);
    }
    std::fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    let file = std::fs::File::open(apk).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = entry
            .name()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let Some(relative) = name.strip_prefix(RESOURCE_PREFIX) else {
            continue;
        };
        if entry.is_dir() || relative.contains("..") {
            continue;
        }
        let path = target.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut output = std::fs::File::create(&path).map_err(|error| error.to_string())?;
        std::io::copy(&mut entry, &mut output).map_err(|error| format!("{name}: {error}"))?;
    }
    std::fs::write(&complete, "").map_err(|error| error.to_string())?;
    Ok(target.to_string_lossy().into_owned())
}

fn bridge_class_names(name: &str) -> Vec<String> {
    BRIDGE_PACKAGES
        .iter()
        .map(|package| format!("{package}.{name}"))
        .collect()
}

pub fn bridge_class<'local>(
    env: &mut JNIEnv<'local>,
    name: &str,
    initialize: bool,
) -> Result<JClass<'local>> {
    let names = bridge_class_names(name);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    java::first_discord_class(env, &names, initialize)
}

pub fn open_phoenix_access(
    env: &mut JNIEnv,
    native_directory: &str,
    apks: &[String],
) -> std::result::Result<(), String> {
    let prepared =
        crate::phoenix::access::prepare(native_directory, apks).unwrap_or_else(|error| error);
    if prepared != "ready" {
        return Err(prepared);
    }
    bridge_class(env, "WasmRuntime", true).map_err(|error| java::describe_failure(env, &error))?;
    let opened = crate::phoenix::access::open().unwrap_or_else(|error| error);
    log(&format!("Phoenix access: {opened}"));
    if opened == "opened" || opened == "already-open" {
        Ok(())
    } else {
        Err(opened)
    }
}

fn guest_source(env: &mut JNIEnv, creator: &str, chain: &JObject) -> Result<String> {
    if creator == LINKED_CREATOR {
        return Ok("bundled".to_owned());
    }
    let source = java::argument(env, chain, 1)?;
    let is_text = !source.is_null() && env.is_instance_of(&source, "java/lang/String")?;
    let source = if is_text {
        java::text(env, &source)?
    } else {
        "bytes".to_owned()
    };
    Ok(format!("{creator}:{source}"))
}

pub fn watch_guest_source(env: &mut JNIEnv) -> Result<()> {
    let runtime = bridge_class(env, "WasmRuntime", false)?;
    let creators = java::declared_methods_named(env, &runtime, &GUEST_CREATORS)?;
    if creators.is_empty() {
        log("Phoenix's WasmRuntime has no guest creators");
    }
    for (creator, method) in creators {
        java::hook(env, &method, move |env, chain| {
            let source = guest_source(env, &creator, chain)?;
            log(&format!("Phoenix guest source: {source}"));
            app::guest_source::note(creator == LINKED_CREATOR, &source);
            java::proceed(env, chain)
        })?;
    }
    Ok(())
}

fn is_volume_down(env: &mut JNIEnv, event: &JObject) -> Result<bool> {
    let code = env.call_method(event, "getKeyCode", "()I", &[])?.i()?;
    let action = env.call_method(event, "getAction", "()I", &[])?.i()?;
    Ok(code == KEYCODE_VOLUME_DOWN && action == ACTION_DOWN)
}

pub fn watch_safe_start(env: &mut JNIEnv) -> Result<()> {
    let launched = Instant::now();
    let requested = Arc::new(AtomicBool::new(false));
    let activity = env.find_class("android/app/Activity")?;
    let key_event = env.find_class("android/view/KeyEvent")?;
    let dispatch = java::declared_method(env, &activity, "dispatchKeyEvent", &[&key_event])?;
    java::hook(env, &dispatch, move |env, chain| {
        let event = java::argument(env, chain, 0)?;
        if requested.load(Ordering::Relaxed)
            || launched.elapsed() > SAFE_START_WINDOW
            || !is_volume_down(env, &event)?
        {
            return java::proceed(env, chain);
        }
        requested.store(true, Ordering::Relaxed);
        log("Volume down pressed during launch; pausing plugins");
        app::recovery::request_safe_start();
        java::boxed_bool(env, true)
    })
}

fn claim_link(env: &mut JNIEnv, intent: &JObject) -> Result<()> {
    if intent.is_null() {
        return Ok(());
    }
    let url = env
        .call_method(intent, "getDataString", "()Ljava/lang/String;", &[])?
        .l()?;
    if url.is_null() || !app::links::open(&java::text(env, &url)?) {
        return Ok(());
    }
    env.call_method(
        intent,
        "setData",
        "(Landroid/net/Uri;)Landroid/content/Intent;",
        &[JValue::Object(&JObject::null())],
    )?;
    Ok(())
}

pub fn route_incoming_links(env: &mut JNIEnv) -> Result<()> {
    let activity = env.find_class("android/app/Activity")?;
    let bundle = env.find_class("android/os/Bundle")?;
    let intent = env.find_class("android/content/Intent")?;
    let create = java::declared_method(env, &activity, "onCreate", &[&bundle])?;
    java::hook(env, &create, |env, chain| {
        let activity = java::this_object(env, chain)?;
        let intent = env
            .call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[])?
            .l()?;
        claim_link(env, &intent)?;
        java::proceed(env, chain)
    })?;
    let new_intent = java::declared_method(env, &activity, "onNewIntent", &[&intent])?;
    java::hook(env, &new_intent, |env, chain| {
        let intent = java::argument(env, chain, 0)?;
        claim_link(env, &intent)?;
        java::proceed(env, chain)
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn record_crash(env: &mut JNIEnv, thread: &JObject, error: &JObject) -> Result<()> {
    let Some(path) = CRASH_TRACE.get() else {
        return Ok(());
    };
    let name = env
        .call_method(thread, "getName", "()Ljava/lang/String;", &[])?
        .l()?;
    let name = java::text(env, &name)?;
    let trace = env
        .call_static_method(
            "android/util/Log",
            "getStackTraceString",
            "(Ljava/lang/Throwable;)Ljava/lang/String;",
            &[JValue::Object(error)],
        )?
        .l()?;
    let trace: String = format!("{name}: {}", java::text(env, &trace)?)
        .chars()
        .take(MAXIMUM_TRACE_CHARS)
        .collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format!("{}\n{trace}", now_ms()));
    Ok(())
}

pub fn record_java_crashes(env: &mut JNIEnv, data_directory: &str) -> Result<()> {
    let _ = CRASH_TRACE.set(Path::new(data_directory).join(CRASH_FILE));
    let previous = env
        .call_static_method(
            "java/lang/Thread",
            "getDefaultUncaughtExceptionHandler",
            "()Ljava/lang/Thread$UncaughtExceptionHandler;",
            &[],
        )?
        .l()?;
    let previous = (!previous.is_null())
        .then(|| env.new_global_ref(&previous))
        .transpose()?;
    let interface = env.find_class("java/lang/Thread$UncaughtExceptionHandler")?;
    let handler = java::proxy(
        env,
        &interface,
        Arc::new(move |env, invocation| {
            let thread = java::element(env, &invocation.arguments, 0)?;
            let error = java::element(env, &invocation.arguments, 1)?;
            if record_crash(env, &thread, &error).is_err() {
                let _ = env.exception_clear();
            }
            if let Some(previous) = &previous {
                env.call_method(
                    previous.as_obj(),
                    "uncaughtException",
                    "(Ljava/lang/Thread;Ljava/lang/Throwable;)V",
                    &[JValue::Object(&thread), JValue::Object(&error)],
                )?;
            }
            Ok(JObject::null())
        }),
    )?;
    env.call_static_method(
        "java/lang/Thread",
        "setDefaultUncaughtExceptionHandler",
        "(Ljava/lang/Thread$UncaughtExceptionHandler;)V",
        &[JValue::Object(&handler)],
    )?;
    Ok(())
}

pub fn take_java_crash(exit_timestamp_ms: i64) -> String {
    let Some(path) = CRASH_TRACE.get() else {
        return String::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let Some((written, trace)) = text.split_once('\n') else {
        return String::new();
    };
    let Ok(written) = written.parse::<i64>() else {
        return String::new();
    };
    if (written - exit_timestamp_ms).abs() > CRASH_MATCH_WINDOW_MS {
        return String::new();
    }
    let _ = std::fs::remove_file(path);
    trace.to_owned()
}

pub fn configure_capture(data_directory: &str, property_names: &[String]) -> bool {
    let folder = Path::new(data_directory).join(CAPTURE_FOLDER);
    if !folder.is_dir() {
        return false;
    }
    log(&format!(
        "Recording ViewWire batches to {}",
        folder.display()
    ));
    if let Err(error) = std::fs::write(folder.join("property-names.txt"), property_names.join("\n"))
    {
        log(&format!(
            "Failed to record Phoenix's property names: {error}"
        ));
    }
    *CAPTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((folder, 0));
    true
}

pub fn capture_batch(batch: &[u8]) {
    let mut capture = CAPTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((folder, count)) = capture.as_mut() else {
        return;
    };
    if *count >= MAXIMUM_CAPTURED_BATCHES {
        return;
    }
    *count += 1;
    if let Err(error) = std::fs::write(folder.join(format!("{count:04}.bin")), batch) {
        log(&format!("Failed to record batch {count}: {error}"));
    }
}
