use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use astral_core::app::{self, web_auth};
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue, WeakRef};

use crate::runtime::bridge::log;
use crate::{interface::dialogs, launch::activities, runtime::java, runtime::reflection};

const CLIENT_SHIM: &str = "app.astral.android.NativeWebViewClient";
const CANCEL_LISTENER: &str = "android/content/DialogInterface$OnCancelListener";
const DISMISS_LISTENER: &str = "android/content/DialogInterface$OnDismissListener";
const MATCH_PARENT: i32 = -1;
const HEIGHT_FRACTION: f32 = 0.68;
const CANCELLED: &str = "cancelled";
const UNAVAILABLE: &str = "unavailable";

struct Session {
    activity: WeakRef,
    dialog: GlobalRef,
    webview: GlobalRef,
}

static SESSIONS: Mutex<Option<HashMap<u64, Session>>> = Mutex::new(None);

fn take_session(request: u64) -> Option<Session> {
    SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
        .and_then(|sessions| sessions.remove(&request))
}

fn keep_session(request: u64, session: Session) {
    SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(request, session);
}

fn close_session(env: &mut JNIEnv, session: &Session) -> Result<()> {
    env.call_method(session.webview.as_obj(), "stopLoading", "()V", &[])?;
    env.call_method(session.dialog.as_obj(), "dismiss", "()V", &[])?;
    env.call_method(session.webview.as_obj(), "destroy", "()V", &[])?;
    Ok(())
}

fn finish(
    env: &mut JNIEnv,
    request: u64,
    url: Option<String>,
    cookies: Option<String>,
    error: Option<&str>,
) {
    let Some(session) = take_session(request) else {
        return;
    };
    let closed = close_session(env, &session);
    java::log_failure(env, "close the sign-in window", closed);
    app::complete_web_auth(request, url, cookies, error.map(str::to_owned));
}

fn cookie_header(env: &mut JNIEnv, url: &str) -> Result<String> {
    let manager = env
        .call_static_method(
            "android/webkit/CookieManager",
            "getInstance",
            "()Landroid/webkit/CookieManager;",
            &[],
        )?
        .l()?;
    let url = env.new_string(url)?;
    let cookies = env
        .call_method(
            &manager,
            "getCookie",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&url)],
        )?
        .l()?;
    java::text(env, &cookies)
}

fn accept_cookies(env: &mut JNIEnv) -> Result<()> {
    let manager = env
        .call_static_method(
            "android/webkit/CookieManager",
            "getInstance",
            "()Landroid/webkit/CookieManager;",
            &[],
        )?
        .l()?;
    env.call_method(&manager, "setAcceptCookie", "(Z)V", &[JValue::Bool(1)])?;
    Ok(())
}

fn web_view<'local>(env: &mut JNIEnv<'local>, activity: &JObject) -> Result<JObject<'local>> {
    let view = env.new_object(
        "android/webkit/WebView",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity)],
    )?;
    let resources = env
        .call_method(
            activity,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let metrics = env
        .call_method(
            &resources,
            "getDisplayMetrics",
            "()Landroid/util/DisplayMetrics;",
            &[],
        )?
        .l()?;
    let height = env.get_field(&metrics, "heightPixels", "I")?.i()?;
    let height = (height as f32 * HEIGHT_FRACTION) as i32;
    let parameters = env.new_object(
        "android/view/ViewGroup$LayoutParams",
        "(II)V",
        &[JValue::Int(MATCH_PARENT), JValue::Int(height)],
    )?;
    env.call_method(
        &view,
        "setLayoutParams",
        "(Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(&parameters)],
    )?;
    let settings = env
        .call_method(&view, "getSettings", "()Landroid/webkit/WebSettings;", &[])?
        .l()?;
    env.call_method(
        &settings,
        "setJavaScriptEnabled",
        "(Z)V",
        &[JValue::Bool(1)],
    )?;
    env.call_method(
        &settings,
        "setDomStorageEnabled",
        "(Z)V",
        &[JValue::Bool(1)],
    )?;
    Ok(view)
}

fn navigation_url(env: &mut JNIEnv, navigation: &JObject) -> Result<String> {
    let uri = env
        .call_method(navigation, "getUrl", "()Landroid/net/Uri;", &[])?
        .l()?;
    reflection::to_text(env, &uri)
}

fn intercepted(env: &mut JNIEnv, request: u64, navigation: &JObject) -> Result<bool> {
    let main_frame = env
        .call_method(navigation, "isForMainFrame", "()Z", &[])?
        .z()?;
    let address = navigation_url(env, navigation)?;
    if !main_frame || !web_auth::is_callback(request, &address) {
        return Ok(false);
    }
    let cookies = web_auth::new_cookies(request, &cookie_header(env, &address)?);
    finish(env, request, Some(address), Some(cookies), None);
    Ok(true)
}

fn client<'local>(env: &mut JNIEnv<'local>, request: u64) -> Result<JObject<'local>> {
    java::shim(
        env,
        CLIENT_SHIM,
        Arc::new(move |env, invocation| {
            if invocation.method != "shouldOverrideUrlLoading" {
                return java::boxed_bool(env, false);
            }
            let navigation = java::element(env, &invocation.arguments, 1)?;
            let handled = !navigation.is_null() && intercepted(env, request, &navigation)?;
            java::boxed_bool(env, handled)
        }),
    )
}

fn cancel_on(
    env: &mut JNIEnv,
    dialog: &JObject,
    setter: &str,
    interface: &'static str,
    request: u64,
) -> Result<()> {
    let vm = env.get_java_vm()?;
    dialogs::on_dialog(env, dialog, setter, interface, move || {
        if let Ok(mut env) = vm.attach_current_thread() {
            finish(&mut env, request, None, None, Some(CANCELLED));
        }
    })
}

fn show(
    env: &mut JNIEnv,
    activity: &JObject,
    request: u64,
    url: &str,
    callback_url: &str,
) -> Result<()> {
    let view = web_view(env, activity)?;
    accept_cookies(env)?;
    web_auth::note_initial_cookies(request, &cookie_header(env, callback_url)?);
    let builder = dialogs::builder(env, activity)?;
    dialogs::set_text(env, &builder, "setTitle", "Authorize")?;
    dialogs::set_view(env, &builder, &view)?;
    dialogs::button(env, &builder, "setNegativeButton", "Cancel", move |env| {
        finish(env, request, None, None, Some(CANCELLED));
    })?;
    let dialog = env
        .call_method(&builder, "create", "()Landroid/app/AlertDialog;", &[])?
        .l()?;
    let client = client(env, request)?;
    env.call_method(
        &view,
        "setWebViewClient",
        "(Landroid/webkit/WebViewClient;)V",
        &[JValue::Object(&client)],
    )?;
    cancel_on(
        env,
        &dialog,
        "setOnCancelListener",
        CANCEL_LISTENER,
        request,
    )?;
    cancel_on(
        env,
        &dialog,
        "setOnDismissListener",
        DISMISS_LISTENER,
        request,
    )?;
    let activity_ref = env
        .new_weak_ref(activity)?
        .ok_or(jni::errors::Error::NullPtr("the sign-in activity is gone"))?;
    keep_session(
        request,
        Session {
            activity: activity_ref,
            dialog: env.new_global_ref(&dialog)?,
            webview: env.new_global_ref(&view)?,
        },
    );
    env.call_method(&dialog, "show", "()V", &[])?;
    let url = env.new_string(url)?;
    env.call_method(
        &view,
        "loadUrl",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&url)],
    )?;
    Ok(())
}

pub fn open(env: &mut JNIEnv, request: u64, url: String, callback_url: String) -> Result<()> {
    java::on_main(env, move |env| {
        let Some(activity) = activities::usable_main(env)? else {
            app::complete_web_auth(request, None, None, Some(UNAVAILABLE.to_owned()));
            return Ok(());
        };
        if let Err(error) = show(env, &activity, request, &url, &callback_url) {
            let described = java::describe_failure(env, &error);
            log(&format!(
                "Failed to open the sign-in window {request}: {described}"
            ));
            take_session(request);
            app::complete_web_auth(request, None, None, Some(UNAVAILABLE.to_owned()));
        }
        Ok(())
    })
}

pub fn cancel(env: &mut JNIEnv, request: u64) -> Result<()> {
    java::on_main(env, move |env| {
        finish(env, request, None, None, Some(CANCELLED));
        Ok(())
    })
}

fn sessions_of(env: &mut JNIEnv, activity: &JObject) -> Result<Vec<u64>> {
    let held: Vec<(u64, WeakRef)> = SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|sessions| {
            sessions
                .iter()
                .map(|(request, session)| (*request, session.activity.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut matching = Vec::new();
    for (request, weak) in held {
        if weak.is_same_object(env, activity)? {
            matching.push(request);
        }
    }
    Ok(matching)
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let activity = env.find_class("android/app/Activity")?;
    let destroy = java::declared_method(env, &activity, "onDestroy", &[])?;
    java::hook(env, &destroy, |env, chain| {
        let activity = java::this_object(env, chain)?;
        if let Some(requests) = java::attempt(env, |env| sessions_of(env, &activity)) {
            for request in requests {
                finish(env, request, None, None, Some(CANCELLED));
            }
        }
        java::proceed(env, chain)
    })
}
