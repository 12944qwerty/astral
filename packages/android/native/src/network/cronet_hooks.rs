use std::collections::HashSet;
use std::sync::Mutex;

use astral_core::app::{self, exchange};
use astral_core::network::host_requests::path_of;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JClass, JObject};

use crate::runtime::bridge::log;
use crate::{runtime::java, runtime::reflection};

const ENGINE_BUILDER: &str = "org.chromium.net.CronetEngine$Builder";
const NEW_REQUEST: &str = "newUrlRequestBuilder";

static HOOKED_ENGINES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn first_hook_of(engine: &str) -> bool {
    HOOKED_ENGINES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(engine.to_owned())
}

fn blocked_replacement(url: &str) -> Option<String> {
    if exchange::plan_flags("POST", url, false) & exchange::BLOCK == 0 {
        return None;
    }
    Some(app::sink_url()).filter(|sink| !sink.is_empty())
}

fn answered_replacement(url: &str) -> Option<String> {
    if exchange::plan_flags("GET", url, false) & exchange::INTERCEPT == 0 {
        return None;
    }
    app::answered_get_url(url)
}

fn record_blocked(url: &str) {
    app::note_blocked_request();
    log(&format!("Blocked telemetry request {}", path_of(url)));
}

fn replacement(url: &str) -> Option<String> {
    if let Some(sink) = blocked_replacement(url) {
        record_blocked(url);
        return Some(sink);
    }
    answered_replacement(url)
}

fn redirect<'local>(env: &mut JNIEnv<'local>, chain: &JObject<'local>) -> Result<JObject<'local>> {
    let url = java::argument(env, chain, 0)?;
    if url.is_null() || !env.is_instance_of(&url, "java/lang/String")? {
        return java::proceed(env, chain);
    }
    let address = java::text(env, &url)?;
    let Some(replaced) = replacement(&address) else {
        return java::proceed(env, chain);
    };
    let replaced = java::string(env, &replaced)?;
    reflection::proceed_replacing(env, chain, 0, &replaced)
}

fn is_request_builder(env: &mut JNIEnv, method: &JObject, string: &JClass) -> Result<bool> {
    if reflection::member_name(env, method)? != NEW_REQUEST || reflection::is_abstract(env, method)?
    {
        return Ok(false);
    }
    let parameters = reflection::parameter_types(env, method)?;
    match parameters.first() {
        Some(first) => reflection::same(env, first, string),
        None => Ok(false),
    }
}

fn hook_engine(env: &mut JNIEnv, engine: &JObject) -> Result<()> {
    let class = reflection::class_of(env, engine)?;
    if !first_hook_of(&reflection::class_name(env, &class)?) {
        return Ok(());
    }
    let string = env.find_class("java/lang/String")?;
    let mut current = Some(class);
    while let Some(class) = current {
        let name = reflection::class_name(env, &class)?;
        if name == "java.lang.Object" {
            break;
        }
        for method in reflection::declared_methods(env, &class)? {
            if !is_request_builder(env, &method, &string)? {
                continue;
            }
            java::hook(env, &method, redirect)?;
            let count = reflection::parameter_types(env, &method)?.len();
            log(&format!("Hooked {name}.{NEW_REQUEST}({count})"));
        }
        current = reflection::superclass(env, &class)?;
    }
    Ok(())
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let builder = java::discord_class(env, ENGINE_BUILDER, false)?
        .ok_or_else(|| reflection::missing(ENGINE_BUILDER))?;
    let build = java::declared_method(env, &builder, "buildExperimental", &[])?;
    java::hook(env, &build, |env, chain| {
        let engine = java::proceed(env, chain)?;
        if !engine.is_null() {
            let hooked = hook_engine(env, &engine);
            java::log_failure(env, "hook Cronet", hooked);
        }
        Ok(engine)
    })?;
    log("Hooked CronetEngine.Builder.buildExperimental");
    Ok(())
}
