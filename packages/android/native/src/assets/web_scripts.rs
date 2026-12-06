use std::collections::HashSet;
use std::sync::Mutex;

use jni::JNIEnv;
use jni::errors::{Error, Result};
use jni::objects::{JClass, JObject, JValue};

use crate::runtime::java;

static HOOKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn page_started<'local>(
    env: &mut JNIEnv<'local>,
    client: &JObject,
) -> Result<Option<JObject<'local>>> {
    let web_view = java::framework_class(env, "android/webkit/WebView")?;
    let string = java::framework_class(env, "java/lang/String")?;
    let bitmap = java::framework_class(env, "android/graphics/Bitmap")?;
    let mut current = env.get_object_class(client)?;
    while !current.is_null() {
        match java::declared_method(
            env,
            &current,
            "onPageStarted",
            &[&web_view, &string, &bitmap],
        ) {
            Ok(method) => return Ok(Some(method)),
            Err(Error::JavaException) => env.exception_clear()?,
            Err(other) => return Err(other),
        }
        current = JClass::from(
            env.call_method(&current, "getSuperclass", "()Ljava/lang/Class;", &[])?
                .l()?,
        );
    }
    Ok(None)
}

fn first_time(env: &mut JNIEnv, method: &JObject) -> Result<bool> {
    let described = env
        .call_method(method, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    let described = java::text(env, &described)?;
    Ok(HOOKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(described))
}

fn run_script(env: &mut JNIEnv, chain: &JObject) -> Result<()> {
    let view = java::argument(env, chain, 0)?;
    let script = astral_core::lua::host::web_scripts::running_document_script();
    if view.is_null() || script.is_empty() {
        return Ok(());
    }
    let script = env.new_string(script)?;
    env.call_method(
        &view,
        "evaluateJavascript",
        "(Ljava/lang/String;Landroid/webkit/ValueCallback;)V",
        &[JValue::Object(&script), JValue::Object(&JObject::null())],
    )?;
    Ok(())
}

fn hook_page_start(env: &mut JNIEnv, client: &JObject) -> Result<()> {
    if client.is_null() {
        return Ok(());
    }
    let Some(method) = page_started(env, client)? else {
        return Ok(());
    };
    if !first_time(env, &method)? {
        return Ok(());
    }
    java::hook(env, &method, |env, chain| {
        let result = java::proceed(env, chain)?;
        let ran = run_script(env, chain);
        java::log_failure(env, "run plugin web scripts", ran);
        Ok(result)
    })
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let web_view = env.find_class("android/webkit/WebView")?;
    let client = env.find_class("android/webkit/WebViewClient")?;
    let set_client = java::declared_method(env, &web_view, "setWebViewClient", &[&client])?;
    java::hook(env, &set_client, |env, chain| {
        let client = java::argument(env, chain, 0)?;
        let hooked = hook_page_start(env, &client);
        java::log_failure(env, "hook a web page's start", hooked);
        java::proceed(env, chain)
    })
}
