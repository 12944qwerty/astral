use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};

use crate::runtime::bridge::log;
use crate::{host::content, runtime::java};

const SPEECH_SUCCESS: i32 = 0;
const QUEUE_ADD: i32 = 1;
const PERMILLE: f32 = 1000.0;
const SLOWEST_RATE: f32 = 0.5;
const RATE_SPAN: f32 = 1.5;

struct Utterance {
    rate_permille: i64,
    text: String,
    language: String,
}

#[derive(Default)]
struct Speech {
    engine: Option<GlobalRef>,
    ready: bool,
    queue: Vec<Utterance>,
}

static SPEECH: Mutex<Option<Speech>> = Mutex::new(None);
static PLAYER: Mutex<Option<GlobalRef>> = Mutex::new(None);
static UTTERANCES: AtomicI64 = AtomicI64::new(0);

fn with_speech<T>(work: impl FnOnce(&mut Speech) -> T) -> T {
    let mut guard = SPEECH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    work(guard.get_or_insert_with(Speech::default))
}

fn say(env: &mut JNIEnv, engine: &JObject, utterance: &Utterance) -> Result<()> {
    if !utterance.language.is_empty() {
        let tag = env.new_string(&utterance.language)?;
        let locale = env
            .call_static_method(
                "java/util/Locale",
                "forLanguageTag",
                "(Ljava/lang/String;)Ljava/util/Locale;",
                &[JValue::Object(&tag)],
            )?
            .l()?;
        env.call_method(
            engine,
            "setLanguage",
            "(Ljava/util/Locale;)I",
            &[JValue::Object(&locale)],
        )?;
    }
    let rate = SLOWEST_RATE + utterance.rate_permille as f32 / PERMILLE * RATE_SPAN;
    env.call_method(engine, "setSpeechRate", "(F)I", &[JValue::Float(rate)])?;
    let text = env.new_string(&utterance.text)?;
    let identifier = env.new_string(format!(
        "astral.{}",
        UTTERANCES.fetch_add(1, Ordering::Relaxed) + 1
    ))?;
    env.call_method(
        engine,
        "speak",
        "(Ljava/lang/CharSequence;ILandroid/os/Bundle;Ljava/lang/String;)I",
        &[
            JValue::Object(&text),
            JValue::Int(QUEUE_ADD),
            JValue::Object(&JObject::null()),
            JValue::Object(&identifier),
        ],
    )?;
    Ok(())
}

fn speech_started(env: &mut JNIEnv, status: i32) -> Result<()> {
    let (engine, pending) = with_speech(|speech| {
        speech.ready = status == SPEECH_SUCCESS;
        let pending = std::mem::take(&mut speech.queue);
        (speech.engine.clone().filter(|_| speech.ready), pending)
    });
    let Some(engine) = engine else {
        log(&format!("Failed to start text to speech: status {status}"));
        return Ok(());
    };
    for utterance in &pending {
        say(env, engine.as_obj(), utterance)?;
    }
    Ok(())
}

fn start_engine(env: &mut JNIEnv) -> Result<()> {
    let context = content::application(env)?;
    let interface = java::framework_class(env, "android/speech/tts/TextToSpeech$OnInitListener")?;
    let listener = java::proxy(
        env,
        &interface,
        Arc::new(|env, invocation| {
            let boxed = java::element(env, &invocation.arguments, 0)?;
            let status = env.call_method(&boxed, "intValue", "()I", &[])?.i()?;
            java::on_main(env, move |env| speech_started(env, status))?;
            Ok(JObject::null())
        }),
    )?;
    let engine = env.new_object(
        "android/speech/tts/TextToSpeech",
        "(Landroid/content/Context;Landroid/speech/tts/TextToSpeech$OnInitListener;)V",
        &[JValue::Object(&context), JValue::Object(&listener)],
    )?;
    let engine = env.new_global_ref(&engine)?;
    with_speech(|speech| speech.engine = Some(engine));
    Ok(())
}

pub fn speak(env: &mut JNIEnv, rate_permille: i64, text: String, language: String) -> Result<()> {
    java::on_main(env, move |env| {
        let utterance = Utterance {
            rate_permille,
            text,
            language,
        };
        let (ready, needs_engine) = with_speech(|speech| {
            let ready = speech.engine.clone().filter(|_| speech.ready);
            let needs_engine = speech.engine.is_none();
            (ready, needs_engine)
        });
        if let Some(engine) = ready {
            return say(env, engine.as_obj(), &utterance);
        }
        with_speech(|speech| speech.queue.push(utterance));
        if needs_engine {
            start_engine(env)?;
        }
        Ok(())
    })
}

fn release_player(env: &mut JNIEnv) {
    let previous = PLAYER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(previous) = previous {
        let _ = java::attempt(env, |env| {
            env.call_method(previous.as_obj(), "release", "()V", &[])
        });
    }
}

fn start_player(env: &mut JNIEnv, volume: f32, path: &str) -> Result<GlobalRef> {
    let player = env.new_object("android/media/MediaPlayer", "()V", &[])?;
    let path = env.new_string(path)?;
    env.call_method(
        &player,
        "setDataSource",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&path)],
    )?;
    env.call_method(
        &player,
        "setVolume",
        "(FF)V",
        &[JValue::Float(volume), JValue::Float(volume)],
    )?;
    let interface = java::framework_class(env, "android/media/MediaPlayer$OnCompletionListener")?;
    let listener = java::proxy(
        env,
        &interface,
        Arc::new(|env, invocation| {
            let finished = java::element(env, &invocation.arguments, 0)?;
            env.call_method(&finished, "release", "()V", &[])?;
            let mut current = PLAYER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let same = current
                .as_ref()
                .map(|held| env.is_same_object(held.as_obj(), &finished))
                .transpose()?
                .unwrap_or(false);
            if same {
                *current = None;
            }
            Ok(JObject::null())
        }),
    )?;
    env.call_method(
        &player,
        "setOnCompletionListener",
        "(Landroid/media/MediaPlayer$OnCompletionListener;)V",
        &[JValue::Object(&listener)],
    )?;
    env.call_method(&player, "prepare", "()V", &[])?;
    env.call_method(&player, "start", "()V", &[])?;
    env.new_global_ref(&player)
}

pub fn play_sound(env: &mut JNIEnv, volume_permille: i64, path: String) -> Result<()> {
    java::on_main(env, move |env| {
        release_player(env);
        let volume = volume_permille as f32 / PERMILLE;
        match start_player(env, volume, &path) {
            Ok(player) => {
                *PLAYER
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(player);
            }
            Err(error) => {
                let described = java::describe_failure(env, &error);
                log(&format!("Failed to play {path}: {described}"));
            }
        }
        Ok(())
    })
}

pub fn stop(env: &mut JNIEnv) -> Result<()> {
    java::on_main(env, |env| {
        let engine = with_speech(|speech| speech.engine.clone());
        if let Some(engine) = engine {
            env.call_method(engine.as_obj(), "stop", "()I", &[])?;
        }
        release_player(env);
        Ok(())
    })
}
