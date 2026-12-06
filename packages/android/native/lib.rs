use workspace_hack as _;

mod activities;
mod apk_signer;
mod bitmaps;
mod bridge;
mod cutout_overlay;
mod dex_classes;
mod environment_facts;
mod exchange;
mod exit_diagnostics;
mod facts;
mod font_packs;
mod fps_overlay;
mod host_events;
mod host_names;
mod java;
mod navigation_back;
mod phoenix_access;
mod picture_in_picture;
mod property_table;
mod resource_images;
mod screen_geometry;
mod shapes;
mod startup;
mod tooltips;
mod web_scripts;
mod window_controls;

use std::sync::{Arc, OnceLock};

use astral_core::app::state::Platform;
use astral_core::app::{
    self, CompletedRequest, FILE_PICK_LIMIT, FILE_TOO_LARGE, FILE_UNREADABLE, Launch,
};
use jni::JNIEnv;
use jni::JavaVM;
use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString};
use jni::sys::{
    JNI_FALSE, JNI_TRUE, JNI_VERSION_1_6, jboolean, jbyteArray, jdouble, jint, jlong, jobject,
    jobjectArray, jstring,
};

use self::bridge::JniBridge;

const MAX_PROPERTY_NAMES: i32 = 2048;

static VM: OnceLock<JavaVM> = OnceLock::new();

fn text(env: &mut JNIEnv, value: &JString) -> String {
    if value.is_null() {
        return String::new();
    }
    env.get_string(value).map(String::from).unwrap_or_default()
}

fn optional_text(env: &mut JNIEnv, value: &JString) -> Option<String> {
    (!value.is_null()).then(|| text(env, value))
}

fn texts(env: &mut JNIEnv, array: &JObjectArray) -> Vec<String> {
    texts_up_to(env, array, MAX_PROPERTY_NAMES)
}

fn texts_up_to(env: &mut JNIEnv, array: &JObjectArray, limit: i32) -> Vec<String> {
    if array.is_null() {
        return Vec::new();
    }
    let count = env.get_array_length(array).unwrap_or(0).min(limit);
    let mut values = Vec::new();
    for index in 0..count {
        let Ok(element) = env.get_object_array_element(array, index) else {
            values.push(String::new());
            continue;
        };
        let value = JString::from(element);
        values.push(text(env, &value));
        let _ = env.delete_local_ref(value);
    }
    values
}

fn bytes(env: &mut JNIEnv, array: &JByteArray) -> Vec<u8> {
    if array.is_null() {
        return Vec::new();
    }
    env.convert_byte_array(array).unwrap_or_default()
}

fn java_text(env: &mut JNIEnv, value: &str) -> jstring {
    env.new_string(value)
        .map_or(core::ptr::null_mut(), JString::into_raw)
}

fn optional_java_text(env: &mut JNIEnv, value: Option<String>) -> jstring {
    value.map_or(core::ptr::null_mut(), |value| java_text(env, &value))
}

fn java_bytes(env: &mut JNIEnv, value: Option<Vec<u8>>) -> jbyteArray {
    value
        .filter(|value| !value.is_empty())
        .and_then(|value| env.byte_array_from_slice(&value).ok())
        .map_or(core::ptr::null_mut(), JByteArray::into_raw)
}

const fn flag(value: bool) -> jboolean {
    if value { JNI_TRUE } else { JNI_FALSE }
}

fn unsigned(value: jlong) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(vm: JavaVM, _: *mut core::ffi::c_void) -> jint {
    let _ = VM.set(vm);
    JNI_VERSION_1_6
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_initialize<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    names: JObjectArray<'local>,
    data_directory: JString<'local>,
    resource_directory: JString<'local>,
    languages: JObjectArray<'local>,
    discord_version: JString<'local>,
    environment: JString<'local>,
) -> jint {
    let launch = Launch {
        platform: Platform::Android,
        version: env!("ASTRAL_VERSION").to_owned(),
        commit: env!("ASTRAL_COMMIT").to_owned(),
        property_names: texts(&mut env, &names),
        state_directory: format!("{}/files/astral", text(&mut env, &data_directory)),
        discord_directory: format!("{}/files", text(&mut env, &data_directory)),
        resource_directory: text(&mut env, &resource_directory),
        languages: texts(&mut env, &languages),
        discord_version: text(&mut env, &discord_version),
        environment: serde_json::from_str(&text(&mut env, &environment))
            .unwrap_or(serde_json::Value::Null),
    };
    jint::try_from(app::initialize_in_background(launch)).unwrap_or(jint::MAX)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_attachBridge<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    bridge_class: JClass<'local>,
) {
    let Some(vm) = env.get_java_vm().ok() else {
        return;
    };
    let Some(methods) = JniBridge::resolve(&mut env, &bridge_class) else {
        return;
    };
    let Ok(reference) = env.new_global_ref(&bridge_class) else {
        return;
    };
    let bridge = Arc::new(JniBridge::new(vm, reference, methods));
    let _ = HOST_BRIDGE.set(Arc::clone(&bridge));
    astral_core::wire::host_send::astral_host_calls_set_invoker(Some(invoke_host));
    app::set_bridge(bridge);
}

static HOST_BRIDGE: OnceLock<Arc<JniBridge>> = OnceLock::new();

unsafe extern "C" fn invoke_host(frame: *const u8, length: usize) -> core::ffi::c_int {
    let Some(bridge) = HOST_BRIDGE.get() else {
        return 0;
    };
    if frame.is_null() || length == 0 {
        return 0;
    }
    let frame = unsafe { core::slice::from_raw_parts(frame, length) };
    core::ffi::c_int::from(bridge.invoke_host(frame))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_syncChosen<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) {
    app::sync::chosen();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_renderSvg<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    svg: JByteArray<'local>,
    width: jint,
    height: jint,
) -> jbyteArray {
    let svg = bytes(&mut env, &svg);
    let size = |value: jint| u32::try_from(value).unwrap_or(0);
    let png = astral_core::render::svg::png(&svg, size(width), size(height));
    java_bytes(&mut env, png)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_fetchHttps<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    url: JString<'local>,
    limit: jint,
) -> jbyteArray {
    let url = text(&mut env, &url);
    let limit = u64::try_from(limit).unwrap_or(0);
    java_bytes(
        &mut env,
        astral_core::network::http::fetch_https(&url, limit),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_cachedImage<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    url: JString<'local>,
) -> jbyteArray {
    let url = text(&mut env, &url);
    java_bytes(&mut env, astral_core::support::image_cache::read(&url))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_rewrite<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    ops: JByteArray<'local>,
    length: jint,
) -> jbyteArray {
    let all = bytes(&mut env, &ops);
    let Some(length) = usize::try_from(length)
        .ok()
        .filter(|length| *length > 0 && *length <= all.len())
    else {
        return core::ptr::null_mut();
    };
    let rewritten = app::rewrite(&all[..length]);
    java_bytes(&mut env, rewritten)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_plugins<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
) -> jstring {
    java_text(&mut env, &app::plugins())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_setEnabled<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    identifier: JString<'local>,
    enabled: jboolean,
) {
    app::set_enabled(&text(&mut env, &identifier), enabled == JNI_TRUE);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_eval<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    identifier: JString<'local>,
    code: JString<'local>,
) -> jstring {
    let result = app::eval(&text(&mut env, &identifier), &text(&mut env, &code));
    java_text(&mut env, &result)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_composerEvent<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    event: JByteArray<'local>,
) -> jbyteArray {
    let event = bytes(&mut env, &event);
    let before = app::composer_event(&event);
    java_bytes(&mut env, before)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_pendingUpdates<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
) -> jbyteArray {
    let updates = app::pending_updates();
    java_bytes(&mut env, Some(updates))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_tweensActive<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) -> jboolean {
    flag(app::tweens_active())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_tweenFrame<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    now_ms: jdouble,
) -> jbyteArray {
    let frame = app::tween_frame(now_ms);
    java_bytes(&mut env, Some(frame))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_refreshDecorations<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) {
    app::refresh_decorations();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeRequest<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    status: jint,
    ok: jboolean,
    url: JString<'local>,
    headers: JString<'local>,
    body: JString<'local>,
    body_base64: JString<'local>,
    error: JString<'local>,
) {
    app::complete_request(CompletedRequest {
        request: unsigned(request),
        status: i64::from(status),
        ok: ok == JNI_TRUE,
        url: text(&mut env, &url),
        headers: text(&mut env, &headers),
        body: text(&mut env, &body),
        body_base64: optional_text(&mut env, &body_base64),
        error: optional_text(&mut env, &error),
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_sheetEvent<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    sheet: jlong,
    action: JString<'local>,
    value: JString<'local>,
    closed: jboolean,
) {
    app::sheet_event(
        unsigned(sheet),
        text(&mut env, &action),
        text(&mut env, &value),
        closed == JNI_TRUE,
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_notificationReply<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    plugin: JString<'local>,
    channel: JString<'local>,
    message: JString<'local>,
    reply: JString<'local>,
) {
    app::notification_reply(
        text(&mut env, &plugin),
        text(&mut env, &channel),
        text(&mut env, &message),
        text(&mut env, &reply),
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeMediaEdit<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    saved: jboolean,
) {
    app::complete_media_edit(unsigned(request), saved == JNI_TRUE);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeDate<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    picked: jlong,
    chosen: jboolean,
) {
    app::complete_date(unsigned(request), (chosen == JNI_TRUE).then_some(picked));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeConfirm<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    accepted: jboolean,
) {
    app::complete_confirm(unsigned(request), accepted == JNI_TRUE);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeWebAuth<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    url: JString<'local>,
    cookies: JString<'local>,
    error: JString<'local>,
) {
    app::complete_web_auth(
        unsigned(request),
        optional_text(&mut env, &url),
        optional_text(&mut env, &cookies),
        optional_text(&mut env, &error),
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeFilePick<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    name: JString<'local>,
    data: JByteArray<'local>,
    error: JString<'local>,
) {
    let file_name = optional_text(&mut env, &name);
    let mut failure = optional_text(&mut env, &error);
    let mut contents = None;
    if !data.is_null() {
        let length = env
            .get_array_length(&data)
            .ok()
            .and_then(|length| usize::try_from(length).ok())
            .unwrap_or(0);
        if length > FILE_PICK_LIMIT {
            failure.get_or_insert_with(|| FILE_TOO_LARGE.to_owned());
        } else {
            match env.convert_byte_array(&data) {
                Ok(bytes) => contents = Some(bytes),
                Err(_) => {
                    let _ = env.exception_clear();
                    failure.get_or_insert_with(|| FILE_UNREADABLE.to_owned());
                }
            }
        }
    }
    app::complete_file_pick(
        unsigned(request),
        file_name.as_deref().map(str::as_bytes),
        contents.as_deref(),
        failure.as_deref(),
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeFilePickDescriptor<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    name: JString<'local>,
    descriptor: jint,
) {
    let file_name = optional_text(&mut env, &name).unwrap_or_else(|| "file".to_owned());
    if descriptor < 0 {
        app::complete_file_pick(unsigned(request), None, None, Some(FILE_UNREADABLE));
        return;
    }
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(descriptor) };
    app::complete_file_pick_from(unsigned(request), &file_name, file);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_completeTextEdit<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jlong,
    value: JString<'local>,
) {
    app::complete_text_edit(unsigned(request), optional_text(&mut env, &value));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_emitEvent<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    event: JString<'local>,
) {
    app::emit_event(&text(&mut env, &event));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_exportBackup<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
) -> jstring {
    java_text(&mut env, &app::export_backup())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_applyBackup<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    contents: JString<'local>,
) -> jstring {
    let failure = app::apply_backup(&text(&mut env, &contents));
    optional_java_text(&mut env, failure)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_hostRequestWanted<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    frame: JByteArray<'local>,
) -> jboolean {
    let frame = bytes(&mut env, &frame);
    flag(app::host_request_wanted(&frame))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_interceptHostRequest<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    frame: JByteArray<'local>,
) -> jbyteArray {
    let frame = bytes(&mut env, &frame);
    let rewritten = app::intercept_host_request(&frame);
    java_bytes(&mut env, rewritten)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_rewriteHostCall<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    frame: JByteArray<'local>,
) -> jbyteArray {
    let frame = bytes(&mut env, &frame);
    let rewritten = app::rewrite_host_call(&frame);
    java_bytes(&mut env, rewritten)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_hostCallClaimed<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    frame: JByteArray<'local>,
) -> jboolean {
    let frame = bytes(&mut env, &frame);
    jboolean::from(astral_core::wire::host_calls::claimed(&frame))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_needsGatewayEvents<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) -> jboolean {
    flag(app::needs_gateway_events())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_processGatewayMessage<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    message: JString<'local>,
) -> jstring {
    let processed = app::process_gateway_message(&text(&mut env, &message));
    optional_java_text(&mut env, processed)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_processOutgoingGateway<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    message: JString<'local>,
) -> jstring {
    let processed = app::process_outgoing_gateway(&text(&mut env, &message));
    optional_java_text(&mut env, processed)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_staffDevToolsEnabled<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) -> jboolean {
    flag(app::staff_dev_tools_enabled())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_withStaffReady<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    message: JString<'local>,
) -> jstring {
    let transformed = app::with_staff_ready(&text(&mut env, &message));
    optional_java_text(&mut env, transformed)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_withoutGatewayCompression<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    address: JString<'local>,
) -> jstring {
    let changed = astral_core::network::gateway_url::without_compression(&text(&mut env, &address));
    optional_java_text(&mut env, changed)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_isCompressionParameter<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    name: JString<'local>,
) -> jboolean {
    jboolean::from(astral_core::network::gateway_url::is_compression_parameter(
        &text(&mut env, &name),
    ))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_noteBlockedRequest<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
) {
    app::note_blocked_request();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_answeredGetUrl<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    url: JString<'local>,
) -> jstring {
    let url = text(&mut env, &url);
    match app::answered_get_url(&url) {
        Some(answered) => java_text(&mut env, &answered),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_sinkUrl<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
) -> jstring {
    java_text(&mut env, &app::sink_url())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_anchoredClasses<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    apk: JString<'local>,
    anchors: JString<'local>,
) -> jstring {
    let apk = text(&mut env, &apk);
    let anchors: Vec<String> = serde_json::from_str(&text(&mut env, &anchors)).unwrap_or_default();
    let anchors: Vec<&str> = anchors.iter().map(String::as_str).collect();
    let found = astral_core::support::dex::anchored_classes(&apk, &anchors);
    java_text(&mut env, &found.to_string())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_iconPath<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    name: JString<'local>,
) -> jstring {
    let path = app::icon_path(&text(&mut env, &name));
    java_text(&mut env, &path)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_emojiURL<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    codepoints: JString<'local>,
) -> jstring {
    let url = if codepoints.is_null() {
        String::new()
    } else {
        app::emoji_url(&text(&mut env, &codepoints))
    };
    java_text(&mut env, &url)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_composerStyles<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    value: JString<'local>,
) -> jstring {
    let styles = if value.is_null() {
        "[]".to_owned()
    } else {
        app::composer_styles(&text(&mut env, &value))
    };
    java_text(&mut env, &styles)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_networkPlan<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    method: JString<'local>,
    url: JString<'local>,
) -> jni::sys::jint {
    let flags = app::exchange::plan_flags(&text(&mut env, &method), &text(&mut env, &url), false);
    jni::sys::jint::try_from(flags).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_networkAbandon<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
    exchange: jni::sys::jlong,
) {
    app::exchange::abandon(u64::try_from(exchange).unwrap_or_default());
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_guestEvent<'local>(
    env: JNIEnv<'local>,
    _: JClass<'local>,
    event: JByteArray<'local>,
) -> jni::sys::jint {
    let bytes = env.convert_byte_array(&event).unwrap_or_default();
    app::guest_event::handle(&bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_pickedMediaFetched<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    entries: JString<'local>,
) {
    app::picked_media_fetched(&text(&mut env, &entries));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_webAuthInitialCookies<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jni::sys::jlong,
    header: JString<'local>,
) {
    app::web_auth::note_initial_cookies(
        u64::try_from(request).unwrap_or_default(),
        &text(&mut env, &header),
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_webAuthIsCallback<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jni::sys::jlong,
    url: JString<'local>,
) -> jboolean {
    flag(app::web_auth::is_callback(
        u64::try_from(request).unwrap_or_default(),
        &text(&mut env, &url),
    ))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_webAuthNewCookies<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    request: jni::sys::jlong,
    header: JString<'local>,
) -> jstring {
    let cookies = app::web_auth::new_cookies(
        u64::try_from(request).unwrap_or_default(),
        &text(&mut env, &header),
    );
    java_text(&mut env, &cookies)
}

fn throw_state(env: &mut JNIEnv, message: &str) {
    let _ = env.throw_new("java/lang/IllegalStateException", message);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_prepare<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    module: JObject<'local>,
    loader: JObject<'local>,
    handler: JClass<'local>,
) {
    let prepared = java::prepare(&mut env, &module, &loader, &handler);
    java::log_failure(&mut env, "prepare astral's Java context", prepared);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_invokeHandler<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    handle: jlong,
    proxy: JObject<'local>,
    method: JObject<'local>,
    arguments: JObject<'local>,
) -> jobject {
    let name = env
        .call_method(&method, "getName", "()Ljava/lang/String;", &[])
        .and_then(|name| name.l())
        .and_then(|name| java::text(&mut env, &name))
        .unwrap_or_default();
    let invocation = java::Invocation {
        proxy,
        method: name,
        arguments: JObjectArray::from(arguments),
    };
    java::invoke(&mut env, handle, &invocation).into_raw()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_releaseHandler<'local>(
    _: JNIEnv<'local>,
    _: JClass<'local>,
    handle: jlong,
) {
    java::release(handle);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_keepPhoenix<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    data_directory: JString<'local>,
) {
    if let Err(error) = startup::keep_phoenix(&text(&mut env, &data_directory)) {
        bridge::log(&format!(
            "Failed to keep Phoenix as Discord's client: {error}"
        ));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_openPhoenixGate<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    native_directory: JString<'local>,
    apks: JObjectArray<'local>,
) {
    let directory = text(&mut env, &native_directory);
    let apks = texts(&mut env, &apks);
    if let Err(error) = startup::open_phoenix_access(&mut env, &directory, &apks) {
        bridge::log(&format!("Failed to prepare Phoenix access: {error}"));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_extractResources<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    module_apk: JString<'local>,
    data_directory: JString<'local>,
) -> jstring {
    let module_apk = text(&mut env, &module_apk);
    let data_directory = text(&mut env, &data_directory);
    match startup::extract_resources(&module_apk, &data_directory) {
        Ok(folder) => {
            cutout_overlay::set_logo(&folder);
            java_text(&mut env, &folder)
        }
        Err(error) => {
            throw_state(
                &mut env,
                &format!("Failed to extract astral's resources: {error}"),
            );
            core::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_installStartupHooks<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    data_directory: JString<'local>,
    property_names: JObjectArray<'local>,
) -> jboolean {
    let data_directory = text(&mut env, &data_directory);
    let crashes = startup::record_java_crashes(&mut env, &data_directory);
    java::log_failure(&mut env, "record Java crashes", crashes);
    let names = texts(&mut env, &property_names);
    let capturing = startup::configure_capture(&data_directory, &names);
    let guest = startup::watch_guest_source(&mut env);
    java::log_failure(&mut env, "watch where Phoenix loads its app code", guest);
    let safe_start = startup::watch_safe_start(&mut env);
    java::log_failure(&mut env, "watch for safe start", safe_start);
    let links = startup::route_incoming_links(&mut env);
    java::log_failure(&mut env, "route incoming astral links", links);
    let followed = activities::install(&mut env);
    java::log_failure(&mut env, "follow Discord's activities", followed);
    let back = navigation_back::install(&mut env);
    java::log_failure(&mut env, "route system back", back);
    let pip = picture_in_picture::install(&mut env);
    java::log_failure(&mut env, "install picture in picture", pip);
    let touches = tooltips::watch_touches(&mut env);
    java::log_failure(&mut env, "watch touches for tooltips", touches);
    let fonts = font_packs::install(&mut env);
    java::log_failure(&mut env, "install font packs", fonts);
    let web = web_scripts::install(&mut env);
    java::log_failure(&mut env, "install web scripts", web);
    flag(capturing)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_captureBatch<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    batch: JByteArray<'local>,
    length: jint,
) {
    let batch = bytes(&mut env, &batch);
    let length = usize::try_from(length).unwrap_or(0).min(batch.len());
    startup::capture_batch(&batch[..length]);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_propertyNames<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    data_directory: JString<'local>,
    source_directory: JString<'local>,
) -> jobjectArray {
    let data_directory = text(&mut env, &data_directory);
    let source_directory = text(&mut env, &source_directory);
    let names = match property_table::names(&mut env, &data_directory, &source_directory) {
        Ok(Some(names)) => names,
        Ok(None) => {
            bridge::log(
                "Phoenix's property table was not found; astral uses its built-in property ids",
            );
            return core::ptr::null_mut();
        }
        Err(error) => {
            let described = java::describe_failure(&mut env, &error);
            bridge::log(&format!(
                "Failed to read Phoenix's property table: {described}"
            ));
            return core::ptr::null_mut();
        }
    };
    java_texts(&mut env, &names)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_resolveHostNames<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    data_directory: JString<'local>,
    source_directory: JString<'local>,
) {
    let data_directory = text(&mut env, &data_directory);
    let source_directory = text(&mut env, &source_directory);
    let Ok(vm) = env.get_java_vm() else { return };
    host_names::resolve_in_background(vm, data_directory, source_directory);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_refreshBack<'local>(
    env: JNIEnv<'local>,
    _: JClass<'local>,
) {
    if let Ok(vm) = env.get_java_vm() {
        navigation_back::refresh_from(&vm);
    }
}

fn java_texts(env: &mut JNIEnv, values: &[String]) -> jobjectArray {
    let build = |env: &mut JNIEnv| -> jni::errors::Result<jobjectArray> {
        let length = jint::try_from(values.len()).unwrap_or(jint::MAX);
        let array = env.new_object_array(length, "java/lang/String", JObject::null())?;
        for (index, value) in values.iter().enumerate() {
            let value = env.new_string(value)?;
            env.set_object_array_element(
                &array,
                jint::try_from(index).unwrap_or(jint::MAX),
                &value,
            )?;
            env.delete_local_ref(value)?;
        }
        Ok(array.into_raw())
    };
    build(env).unwrap_or(core::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_invokeNamed<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    handle: jlong,
    receiver: JObject<'local>,
    method: JString<'local>,
    arguments: JObject<'local>,
) -> jobject {
    let invocation = java::Invocation {
        proxy: receiver,
        method: text(&mut env, &method),
        arguments: JObjectArray::from(arguments),
    };
    java::invoke(&mut env, handle, &invocation).into_raw()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_installResourceImages<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    source_directory: JString<'local>,
    package_name: JString<'local>,
) {
    let source_directory = text(&mut env, &source_directory);
    let package_name = text(&mut env, &package_name);
    let installed = resource_images::install(&mut env, &source_directory, &package_name);
    java::log_failure(&mut env, "install astral's images", installed);
}
