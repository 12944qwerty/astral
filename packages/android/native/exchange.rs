use astral_core::app::exchange::{self, Decision};
use astral_core::lua::host::http::{HttpRequest, HttpResponse};
use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jint, jlong, jobject};

use crate::{flag, text, texts_up_to};

const PLAIN_CLASS: &str = "app/astral/android/NetworkExchange$Plain";
const PLAIN_SIGNATURE: &str = "(Ljava/lang/String;Ljava/lang/String;I[Ljava/lang/String;[B)V";
const DECISION_CLASS: &str = "app/astral/android/NetworkExchange$Decision";
const DECISION_SIGNATURE: &str =
    "(ZLapp/astral/android/NetworkExchange$Plain;Lapp/astral/android/NetworkExchange$Plain;J)V";
const MAX_HEADER_TEXTS: i32 = 4096;
const NO_EXCHANGE: jlong = 0;

fn header_pairs(env: &mut JNIEnv, headers: &JObjectArray) -> Vec<(String, String)> {
    let texts = texts_up_to(env, headers, MAX_HEADER_TEXTS);
    let (pairs, _) = texts.as_chunks::<2>();
    pairs
        .iter()
        .map(|[name, value]| (name.clone(), value.clone()))
        .collect()
}

fn bytes(env: &JNIEnv, body: &JByteArray) -> Vec<u8> {
    if body.is_null() {
        return Vec::new();
    }
    env.convert_byte_array(body).unwrap_or_default()
}

fn header_texts<'local>(
    env: &mut JNIEnv<'local>,
    headers: &[(String, String)],
) -> jni::errors::Result<JObjectArray<'local>> {
    let length = i32::try_from(headers.len() * 2).unwrap_or(0);
    let array = env.new_object_array(length, "java/lang/String", JObject::null())?;
    for (index, value) in headers
        .iter()
        .flat_map(|(name, value)| [name, value])
        .enumerate()
    {
        let value = env.new_string(value)?;
        env.set_object_array_element(&array, i32::try_from(index).unwrap_or(0), value)?;
    }
    Ok(array)
}

fn plain<'local>(
    env: &mut JNIEnv<'local>,
    method: &str,
    url: &str,
    status: i64,
    headers: &[(String, String)],
    body: &[u8],
) -> jni::errors::Result<JObject<'local>> {
    let method = env.new_string(method)?;
    let url = env.new_string(url)?;
    let headers = header_texts(env, headers)?;
    let body = env.byte_array_from_slice(body)?;
    env.new_object(
        PLAIN_CLASS,
        PLAIN_SIGNATURE,
        &[
            JValue::Object(&method),
            JValue::Object(&url),
            JValue::Int(jint::try_from(status).unwrap_or(0)),
            JValue::Object(&headers),
            JValue::Object(&body),
        ],
    )
}

fn request_plain<'local>(
    env: &mut JNIEnv<'local>,
    request: &HttpRequest,
) -> jni::errors::Result<JObject<'local>> {
    plain(
        env,
        &request.method,
        &request.url,
        0,
        &request.headers,
        &request.body,
    )
}

fn response_plain<'local>(
    env: &mut JNIEnv<'local>,
    response: &HttpResponse,
) -> jni::errors::Result<JObject<'local>> {
    plain(
        env,
        "GET",
        "",
        response.status,
        &response.headers,
        &response.body,
    )
}

fn decision<'local>(
    env: &mut JNIEnv<'local>,
    decision: &Decision,
) -> jni::errors::Result<JObject<'local>> {
    let (block, respond, request, exchange) = match decision {
        Decision::Block => (true, None, None, NO_EXCHANGE),
        Decision::Respond(response) => (
            false,
            Some(response_plain(env, response)?),
            None,
            NO_EXCHANGE,
        ),
        Decision::Forward { request, exchange } => {
            let request = request
                .as_ref()
                .map(|request| request_plain(env, request))
                .transpose()?;
            let exchange = exchange
                .and_then(|id| jlong::try_from(id).ok())
                .unwrap_or(NO_EXCHANGE);
            (false, None, request, exchange)
        }
    };
    let none = JObject::null();
    env.new_object(
        DECISION_CLASS,
        DECISION_SIGNATURE,
        &[
            JValue::Bool(flag(block)),
            JValue::Object(respond.as_ref().unwrap_or(&none)),
            JValue::Object(request.as_ref().unwrap_or(&none)),
            JValue::Long(exchange),
        ],
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_networkBegin<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    method: JString<'local>,
    url: JString<'local>,
    headers: JObjectArray<'local>,
    body: JByteArray<'local>,
    stages: jint,
) -> jobject {
    let request = HttpRequest {
        method: text(&mut env, &method),
        url: text(&mut env, &url),
        path: String::new(),
        headers: header_pairs(&mut env, &headers),
        body: bytes(&env, &body),
    };
    let outcome = exchange::begin_request(request, u32::try_from(stages).unwrap_or_default());
    decision(&mut env, &outcome).map_or(core::ptr::null_mut(), JObject::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_networkFinish<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    exchange: jlong,
    status: jint,
    headers: JObjectArray<'local>,
    body: JByteArray<'local>,
) -> jobject {
    let response = HttpResponse {
        status: i64::from(status),
        headers: header_pairs(&mut env, &headers),
        body: bytes(&env, &body),
    };
    exchange::finish_response(u64::try_from(exchange).unwrap_or_default(), response)
        .and_then(|response| response_plain(&mut env, &response).ok())
        .map_or(core::ptr::null_mut(), JObject::into_raw)
}
