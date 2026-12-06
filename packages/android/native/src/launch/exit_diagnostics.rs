use std::sync::atomic::{AtomicBool, Ordering};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::{Error, Result};
use jni::objects::{JByteArray, JObject, JValue};

use crate::launch::{startup, tombstone};
use crate::runtime::java;

const DISCORD_PACKAGE: &str = "com.discord";
const MAXIMUM_EXITS: i32 = 20;
const MAXIMUM_TRACE_BYTES: usize = 8192;
const MAXIMUM_TOMBSTONE_BYTES: usize = 4 << 20;
const MINIMUM_TOMBSTONE_TEXT: usize = 6;
const MAXIMUM_TOMBSTONE_LINES: usize = 40;
const REASON_CRASH: i32 = 4;
const REASON_CRASH_NATIVE: i32 = 5;
const REASON_ANR: i32 = 6;
const ANDROID_R: i32 = 30;

static RECORDED: AtomicBool = AtomicBool::new(false);

fn trace_bytes(env: &mut JNIEnv, exit: &JObject, limit: usize) -> Result<Vec<u8>> {
    let stream = match env.call_method(exit, "getTraceInputStream", "()Ljava/io/InputStream;", &[])
    {
        Ok(stream) => stream.l()?,
        Err(Error::JavaException) => {
            env.exception_clear()?;
            return Ok(Vec::new());
        }
        Err(other) => return Err(other),
    };
    if stream.is_null() {
        return Ok(Vec::new());
    }
    let limit = i32::try_from(limit).unwrap_or(i32::MAX);
    let read = env.call_method(&stream, "readNBytes", "(I)[B", &[JValue::Int(limit)]);
    let _ = env.call_method(&stream, "close", "()V", &[]);
    let bytes = match read {
        Ok(bytes) => JByteArray::from(bytes.l()?),
        Err(Error::JavaException) => {
            env.exception_clear()?;
            return Ok(Vec::new());
        }
        Err(other) => return Err(other),
    };
    env.convert_byte_array(bytes)
}

fn tombstone_text(bytes: &[u8]) -> String {
    let mut lines = Vec::new();
    let mut run = String::new();
    for byte in bytes {
        if (0x20..=0x7e).contains(byte) {
            run.push(char::from(*byte));
            continue;
        }
        if run.len() >= MINIMUM_TOMBSTONE_TEXT {
            lines.push(std::mem::take(&mut run));
        }
        run.clear();
        if lines.len() >= MAXIMUM_TOMBSTONE_LINES {
            break;
        }
    }
    lines.join("\n").chars().take(MAXIMUM_TRACE_BYTES).collect()
}

fn native_trace(bytes: &[u8]) -> String {
    tombstone::describe(bytes)
        .unwrap_or_else(|| tombstone_text(bytes))
        .chars()
        .take(MAXIMUM_TRACE_BYTES)
        .collect()
}

fn trace(env: &mut JNIEnv, exit: &JObject, reason: i32, timestamp_ms: i64) -> Result<String> {
    Ok(match reason {
        REASON_ANR => {
            String::from_utf8_lossy(&trace_bytes(env, exit, MAXIMUM_TRACE_BYTES)?).into_owned()
        }
        REASON_CRASH_NATIVE => native_trace(&trace_bytes(env, exit, MAXIMUM_TOMBSTONE_BYTES)?),
        _ => startup::take_java_crash(timestamp_ms),
    })
}

fn record_exit(env: &mut JNIEnv, exit: &JObject) -> Result<()> {
    let reason = env.call_method(exit, "getReason", "()I", &[])?.i()?;
    let kind = match reason {
        REASON_CRASH | REASON_CRASH_NATIVE => "crash",
        REASON_ANR => "hang",
        _ => return Ok(()),
    };
    let timestamp = env.call_method(exit, "getTimestamp", "()J", &[])?.j()?;
    let description = env
        .call_method(exit, "getDescription", "()Ljava/lang/String;", &[])?
        .l()?;
    let description = java::text(env, &description)?;
    let trace = trace(env, exit, reason, timestamp)?;
    app::record_exit_report(
        kind,
        timestamp / 1000,
        i64::from(reason),
        &description,
        &trace,
    );
    Ok(())
}

pub fn record(env: &mut JNIEnv, context: &JObject) -> Result<()> {
    if java::sdk_level(env)? < ANDROID_R || RECORDED.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let manager_class = java::framework_class(env, "android/app/ActivityManager")?;
    let manager = env
        .call_method(
            context,
            "getSystemService",
            "(Ljava/lang/Class;)Ljava/lang/Object;",
            &[JValue::Object(&manager_class)],
        )?
        .l()?;
    if manager.is_null() {
        return Ok(());
    }
    let package = env.new_string(DISCORD_PACKAGE)?;
    let exits = env
        .call_method(
            &manager,
            "getHistoricalProcessExitReasons",
            "(Ljava/lang/String;II)Ljava/util/List;",
            &[
                JValue::Object(&package),
                JValue::Int(0),
                JValue::Int(MAXIMUM_EXITS),
            ],
        )?
        .l()?;
    let count = env.call_method(&exits, "size", "()I", &[])?.i()?;
    for index in 0..count {
        let exit = env
            .call_method(
                &exits,
                "get",
                "(I)Ljava/lang/Object;",
                &[JValue::Int(index)],
            )?
            .l()?;
        record_exit(env, &exit)?;
        env.delete_local_ref(exit)?;
    }
    Ok(())
}
