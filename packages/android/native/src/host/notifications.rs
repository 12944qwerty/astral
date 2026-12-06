use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use serde_json::Value;

use crate::runtime::bridge::log;
use crate::{host::content, host::intents, runtime::java};

const CHANNEL: &str = "astral";
const IMPORTANCE_DEFAULT: i32 = 3;
const FLAG_MUTABLE: i32 = 0x0200_0000;
const FLAG_IMMUTABLE: i32 = 0x0400_0000;
const FLAG_UPDATE_CURRENT: i32 = 0x0800_0000;
const RECEIVER_NOT_EXPORTED: i32 = 4;
const REPLY_ACTION: &str = "app.astral.android.NOTIFICATION_REPLY";
const REPLY_TEXT: &str = "astral_reply_text";
const EXTRA_ID: &str = "astral_notification";
const EXTRA_PLUGIN: &str = "astral_plugin";
const EXTRA_CHANNEL: &str = "astral_channel";
const EXTRA_MESSAGE: &str = "astral_message";
const FIRST_ID: i32 = 0x7a57;

static NEXT_ID: AtomicI32 = AtomicI32::new(FIRST_ID);
static RECEIVING: AtomicBool = AtomicBool::new(false);

fn manager<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<JObject<'local>> {
    intents::system_service(env, context, "notification")
}

fn reply_text(env: &mut JNIEnv, intent: &JObject) -> Result<String> {
    let results = env
        .call_static_method(
            "android/app/RemoteInput",
            "getResultsFromIntent",
            "(Landroid/content/Intent;)Landroid/os/Bundle;",
            &[JValue::Object(intent)],
        )?
        .l()?;
    if results.is_null() {
        return Ok(String::new());
    }
    let key = env.new_string(REPLY_TEXT)?;
    let text = env
        .call_method(
            &results,
            "getCharSequence",
            "(Ljava/lang/String;)Ljava/lang/CharSequence;",
            &[JValue::Object(&key)],
        )?
        .l()?;
    if text.is_null() {
        return Ok(String::new());
    }
    let text = env
        .call_method(&text, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &text)
}

fn received(env: &mut JNIEnv, context: &JObject, intent: &JObject) -> Result<()> {
    let text = reply_text(env, intent)?;
    let id = intents::int_extra(env, intent, EXTRA_ID)?;
    let manager = manager(env, context)?;
    if !manager.is_null() {
        env.call_method(&manager, "cancel", "(I)V", &[JValue::Int(id)])?;
    }
    if text.trim().is_empty() {
        return Ok(());
    }
    let plugin = intents::text_extra(env, intent, EXTRA_PLUGIN)?;
    let channel = intents::text_extra(env, intent, EXTRA_CHANNEL)?;
    let message = intents::text_extra(env, intent, EXTRA_MESSAGE)?;
    app::notification_reply(plugin, channel, message, text);
    Ok(())
}

fn register_receiver(env: &mut JNIEnv, context: &JObject) -> Result<()> {
    if RECEIVING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let receiver = java::shim(
        env,
        "app.astral.android.NativeBroadcastReceiver",
        Arc::new(|env, invocation| {
            let context = java::element(env, &invocation.arguments, 0)?;
            let intent = java::element(env, &invocation.arguments, 1)?;
            let delivered = received(env, &context, &intent);
            java::log_failure(env, "deliver a notification reply", delivered);
            Ok(JObject::null())
        }),
    )?;
    let action = env.new_string(REPLY_ACTION)?;
    let filter = env.new_object(
        "android/content/IntentFilter",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&action)],
    )?;
    let registered = env.call_method(
        context,
        "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;",
        &[
            JValue::Object(&receiver),
            JValue::Object(&filter),
            JValue::Int(RECEIVER_NOT_EXPORTED),
        ],
    );
    if registered.is_err() {
        RECEIVING.store(false, Ordering::SeqCst);
    }
    registered.map(|_| ())
}

fn char_sequence<'local>(env: &mut JNIEnv<'local>, text: &str) -> Result<JObject<'local>> {
    Ok(JObject::from(env.new_string(text)?))
}

fn builder_call(
    env: &mut JNIEnv,
    builder: &JObject,
    name: &str,
    argument_type: &str,
    value: JValue,
) -> Result<()> {
    let signature = format!("({argument_type})Landroid/app/Notification$Builder;");
    env.call_method(builder, name, &signature, &[value])?;
    Ok(())
}

fn app_icon(env: &mut JNIEnv, context: &JObject) -> Result<i32> {
    let info = env
        .call_method(
            context,
            "getApplicationInfo",
            "()Landroid/content/pm/ApplicationInfo;",
            &[],
        )?
        .l()?;
    env.get_field(&info, "icon", "I")?.i()
}

fn attach_reply(
    env: &mut JNIEnv,
    context: &JObject,
    builder: &JObject,
    id: i32,
    reply: &Value,
) -> Result<()> {
    register_receiver(env, context)?;
    let field = |name: &str| reply[name].as_str().unwrap_or_default().to_owned();
    let intent = intents::new(env, REPLY_ACTION)?;
    let package = intents::package_name(env, context)?;
    intents::set_package(env, &intent, &package)?;
    intents::put_int(env, &intent, EXTRA_ID, id)?;
    intents::put_text(env, &intent, EXTRA_PLUGIN, &field("plugin"))?;
    intents::put_text(env, &intent, EXTRA_CHANNEL, &field("channel_id"))?;
    intents::put_text(env, &intent, EXTRA_MESSAGE, &field("message_id"))?;
    let pending = env
        .call_static_method(
            "android/app/PendingIntent",
            "getBroadcast",
            "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
            &[
                JValue::Object(context),
                JValue::Int(id),
                JValue::Object(&intent),
                JValue::Int(FLAG_MUTABLE | FLAG_UPDATE_CURRENT),
            ],
        )?
        .l()?;
    let key = env.new_string(REPLY_TEXT)?;
    let input = env.new_object(
        "android/app/RemoteInput$Builder",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&key)],
    )?;
    let placeholder = field("placeholder");
    let label = if placeholder.is_empty() {
        JObject::null()
    } else {
        char_sequence(env, &placeholder)?
    };
    env.call_method(
        &input,
        "setLabel",
        "(Ljava/lang/CharSequence;)Landroid/app/RemoteInput$Builder;",
        &[JValue::Object(&label)],
    )?;
    let input = env
        .call_method(&input, "build", "()Landroid/app/RemoteInput;", &[])?
        .l()?;
    let icon_id = app_icon(env, context)?;
    let icon = env
        .call_static_method(
            "android/graphics/drawable/Icon",
            "createWithResource",
            "(Landroid/content/Context;I)Landroid/graphics/drawable/Icon;",
            &[JValue::Object(context), JValue::Int(icon_id)],
        )?
        .l()?;
    let title = char_sequence(env, &field("title"))?;
    let action = env.new_object(
        "android/app/Notification$Action$Builder",
        "(Landroid/graphics/drawable/Icon;Ljava/lang/CharSequence;Landroid/app/PendingIntent;)V",
        &[
            JValue::Object(&icon),
            JValue::Object(&title),
            JValue::Object(&pending),
        ],
    )?;
    env.call_method(
        &action,
        "addRemoteInput",
        "(Landroid/app/RemoteInput;)Landroid/app/Notification$Action$Builder;",
        &[JValue::Object(&input)],
    )?;
    env.call_method(
        &action,
        "setAllowGeneratedReplies",
        "(Z)Landroid/app/Notification$Action$Builder;",
        &[JValue::Bool(1)],
    )?;
    let action = env
        .call_method(&action, "build", "()Landroid/app/Notification$Action;", &[])?
        .l()?;
    builder_call(
        env,
        builder,
        "addAction",
        "Landroid/app/Notification$Action;",
        JValue::Object(&action),
    )
}

fn open_link(
    env: &mut JNIEnv,
    context: &JObject,
    builder: &JObject,
    id: i32,
    link: &str,
) -> Result<()> {
    let open = intents::view(env, link)?;
    let package = intents::package_name(env, context)?;
    intents::set_package(env, &open, &package)?;
    let pending = env
        .call_static_method(
            "android/app/PendingIntent",
            "getActivity",
            "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
            &[
                JValue::Object(context),
                JValue::Int(id),
                JValue::Object(&open),
                JValue::Int(FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT),
            ],
        )?
        .l()?;
    builder_call(
        env,
        builder,
        "setContentIntent",
        "Landroid/app/PendingIntent;",
        JValue::Object(&pending),
    )
}

fn post(env: &mut JNIEnv, title: &str, options: &Value) -> Result<()> {
    let context = content::application(env)?;
    let manager = manager(env, &context)?;
    if manager.is_null() {
        return Ok(());
    }
    let channel_id = env.new_string(CHANNEL)?;
    let channel_name = char_sequence(env, CHANNEL)?;
    let channel = env.new_object(
        "android/app/NotificationChannel",
        "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
        &[
            JValue::Object(&channel_id),
            JValue::Object(&channel_name),
            JValue::Int(IMPORTANCE_DEFAULT),
        ],
    )?;
    env.call_method(
        &manager,
        "createNotificationChannel",
        "(Landroid/app/NotificationChannel;)V",
        &[JValue::Object(&channel)],
    )?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let body = options["body"].as_str().unwrap_or_default();
    let builder = env.new_object(
        "android/app/Notification$Builder",
        "(Landroid/content/Context;Ljava/lang/String;)V",
        &[JValue::Object(&context), JValue::Object(&channel_id)],
    )?;
    let icon = app_icon(env, &context)?;
    builder_call(env, &builder, "setSmallIcon", "I", JValue::Int(icon))?;
    let title_text = char_sequence(env, title)?;
    builder_call(
        env,
        &builder,
        "setContentTitle",
        "Ljava/lang/CharSequence;",
        JValue::Object(&title_text),
    )?;
    let body_text = char_sequence(env, body)?;
    builder_call(
        env,
        &builder,
        "setContentText",
        "Ljava/lang/CharSequence;",
        JValue::Object(&body_text),
    )?;
    let style = env.new_object("android/app/Notification$BigTextStyle", "()V", &[])?;
    env.call_method(
        &style,
        "bigText",
        "(Ljava/lang/CharSequence;)Landroid/app/Notification$BigTextStyle;",
        &[JValue::Object(&body_text)],
    )?;
    builder_call(
        env,
        &builder,
        "setStyle",
        "Landroid/app/Notification$Style;",
        JValue::Object(&style),
    )?;
    builder_call(env, &builder, "setAutoCancel", "Z", JValue::Bool(1))?;
    let link = options["link"].as_str().unwrap_or_default();
    if !link.is_empty() {
        open_link(env, &context, &builder, id, link)?;
    }
    if options["reply"].is_object() {
        attach_reply(env, &context, &builder, id, &options["reply"])?;
    }
    let notification = env
        .call_method(&builder, "build", "()Landroid/app/Notification;", &[])?
        .l()?;
    let posted = env.call_method(
        &manager,
        "notify",
        "(ILandroid/app/Notification;)V",
        &[JValue::Int(id), JValue::Object(&notification)],
    );
    if let Err(error) = posted {
        let described = java::describe_failure(env, &error);
        log(&format!("Failed to post notification {title}: {described}"));
    }
    Ok(())
}

pub fn notify(env: &mut JNIEnv, delay_ms: i64, title: String, payload: &str) -> Result<()> {
    let Ok(options) = serde_json::from_str::<Value>(payload) else {
        return Ok(());
    };
    java::on_main_after(env, delay_ms.max(0), move |env| post(env, &title, &options))
}
