use std::cell::Cell;
use std::sync::{Arc, Mutex, OnceLock};

use astral_core::app::exchange::{self, Decision};
use astral_core::app::{self, CompletedRequest};
use astral_core::lua::host::http::{HttpRequest, HttpResponse};
use astral_core::network::gateway_url;
use astral_core::network::host_requests::{host_of, path_of};
use jni::errors::{Error, Result};
use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JThrowable, JValue};
use jni::{JNIEnv, JavaVM};
use serde_json::{Map, Value};

use crate::bridge::log;
use crate::phoenix_classes::{self, local};
use crate::{content, java, reflection};

const CARRIED: &str = "astral carried failure";
const INTERCEPTOR_FIELD: &str = "c";
const STAGES: u32 = exchange::BLOCK | exchange::MARK_STAFF | exchange::INTERCEPT;
const MAX_BODY_WRAPPERS: usize = 4;
const API_PREFIX: &str = "/api/v";
const NOT_READY: &str = "Discord has not called its API yet";
const DROPPED_TEMPLATE_HEADERS: [&str; 9] = [
    "content-length",
    "content-type",
    "content-encoding",
    "x-context-properties",
    "x-audit-log-reason",
    "if-none-match",
    "if-modified-since",
    "range",
    "idempotency-key",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Before,
    Proceeded,
    ProceedFailed,
}

thread_local! {
    static PROGRESS: Cell<Progress> = const { Cell::new(Progress::Before) };
}

struct Shape {
    chain_request: GlobalRef,
    chain_proceed: GlobalRef,
    request_url: GlobalRef,
    request_method: GlobalRef,
    request_headers: GlobalRef,
    request_body: GlobalRef,
    builder_request: GlobalRef,
    builder_protocol: GlobalRef,
    builder_code: GlobalRef,
    builder_message: GlobalRef,
    builder_body: GlobalRef,
    build: GlobalRef,
    response: GlobalRef,
    body_base: GlobalRef,
    http11: GlobalRef,
    source_of_stream: GlobalRef,
    buffered_source: GlobalRef,
    body_constructor: GlobalRef,
}

#[derive(Clone)]
struct Template {
    request: GlobalRef,
    client: GlobalRef,
    call_class: GlobalRef,
}

static SHAPE: OnceLock<Shape> = OnceLock::new();
static TEMPLATE: Mutex<Option<Template>> = Mutex::new(None);
static BUFFER_CLASS: OnceLock<GlobalRef> = OnceLock::new();

fn shape() -> Result<&'static Shape> {
    SHAPE
        .get()
        .ok_or(Error::NullPtr("Phoenix's OkHttp shape is not verified"))
}

fn global(env: &mut JNIEnv, object: &JObject) -> Result<GlobalRef> {
    env.new_global_ref(object)
}

fn typed_global(env: &mut JNIEnv, class: &JObject, kind: &JObject) -> Result<GlobalRef> {
    let field = reflection::typed_field(env, class, kind)?;
    env.new_global_ref(field)
}

fn string_class<'local>(env: &mut JNIEnv<'local>) -> Result<JClass<'local>> {
    env.find_class("java/lang/String")
}

fn int_class<'local>(env: &mut JNIEnv<'local>) -> Result<JClass<'local>> {
    reflection::primitive(env, "java/lang/Integer")
}

fn has_string_array_constructor(env: &mut JNIEnv, class: &JObject) -> Result<bool> {
    let strings = env.find_class("[Ljava/lang/String;")?;
    for constructor in reflection::declared_constructors(env, class)? {
        let parameters = reflection::parameter_types(env, &constructor)?;
        if parameters.len() == 1 && reflection::same(env, &parameters[0], &strings)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn headers_field<'local>(
    env: &mut JNIEnv<'local>,
    class: &JObject,
) -> Result<Option<JObject<'local>>> {
    for field in reflection::instance_fields(env, class)? {
        let kind = reflection::field_type(env, &field)?;
        if has_string_array_constructor(env, &kind)? {
            return Ok(Some(field));
        }
    }
    Ok(None)
}

fn body_field<'local>(env: &mut JNIEnv<'local>, request: &JObject) -> Result<JObject<'local>> {
    for field in reflection::instance_fields(env, request)? {
        let kind = reflection::field_type(env, &field)?;
        if reflection::is_abstract(env, &kind)? && !reflection::is_interface(env, &kind)? {
            return Ok(field);
        }
    }
    Err(reflection::missing("Phoenix's request body field"))
}

fn http11<'local>(env: &mut JNIEnv<'local>, protocol: &JClass) -> Result<JObject<'local>> {
    let constants = env
        .call_method(protocol, "getEnumConstants", "()[Ljava/lang/Object;", &[])?
        .l()?;
    if constants.is_null() {
        return Err(reflection::missing("Phoenix HTTP/1.1 protocol"));
    }
    let constants = JObjectArray::from(constants);
    for index in 0..env.get_array_length(&constants)? {
        let value = env.get_object_array_element(&constants, index)?;
        let text = reflection::to_text(env, &value)?;
        let name = env
            .call_method(&value, "name", "()Ljava/lang/String;", &[])?
            .l()?;
        let name = java::text(env, &name)?;
        if text.eq_ignore_ascii_case("http/1.1") || name == "HTTP_1_1" {
            return Ok(value);
        }
    }
    Err(reflection::missing("Phoenix HTTP/1.1 protocol"))
}

fn buffered_source_factory<'local>(
    env: &mut JNIEnv<'local>,
    okio: &JClass,
    source: &JObject,
) -> Result<JObject<'local>> {
    for method in reflection::public_methods(env, okio)? {
        if !reflection::is_static(env, &method)? || reflection::member_name(env, &method)? != "d" {
            continue;
        }
        let parameters = reflection::parameter_types(env, &method)?;
        if parameters.len() == 1 && reflection::is_instance(env, &parameters[0], source)? {
            return Ok(method);
        }
    }
    Err(reflection::missing("Phoenix's buffered source factory"))
}

fn body_constructor<'local>(
    env: &mut JNIEnv<'local>,
    body: &JClass,
    source: &JClass,
) -> Result<JObject<'local>> {
    let long = reflection::primitive(env, "java/lang/Long")?;
    let int = int_class(env)?;
    for constructor in reflection::declared_constructors(env, body)? {
        let parameters = reflection::parameter_types(env, &constructor)?;
        if parameters.len() == 4
            && !reflection::is_primitive(env, &parameters[0])?
            && reflection::same(env, &parameters[1], &long)?
            && reflection::same(env, &parameters[2], source)?
            && reflection::same(env, &parameters[3], &int)?
        {
            return Ok(constructor);
        }
    }
    Err(reflection::missing("Phoenix's response body constructor"))
}

fn empty_stream<'local>(env: &mut JNIEnv<'local>, bytes: &[u8]) -> Result<JObject<'local>> {
    let array = env.byte_array_from_slice(bytes)?;
    env.new_object(
        "java/io/ByteArrayInputStream",
        "([B)V",
        &[JValue::Object(&array)],
    )
}

fn verify_shape(env: &mut JNIEnv) -> Result<Shape> {
    let classes = phoenix_classes::classes()?;
    let chain = local(env, &classes.chain)?;
    let request = local(env, &classes.request)?;
    let url = local(env, &classes.url)?;
    let builder = local(env, &classes.response_builder)?;
    let protocol = local(env, &classes.protocol)?;
    let okio = local(env, &classes.okio)?;
    let okio_source = local(env, &classes.okio_source)?;
    let response_body = local(env, &classes.response_body)?;
    let string = string_class(env)?;
    let int = int_class(env)?;
    let body_base = reflection::superclass(env, &response_body)?
        .ok_or_else(|| reflection::missing("Phoenix's response body base class"))?;
    let chain_request = reflection::typed_field(env, &chain, &request)?;
    let chain_proceed = reflection::method_named(env, &chain, "b", &[&request])?;
    let request_url = reflection::typed_field(env, &request, &url)?;
    let request_method = reflection::typed_field(env, &request, &string)?;
    let request_headers = headers_field(env, &request)?
        .ok_or_else(|| reflection::missing("Phoenix's request headers field"))?;
    let request_body = body_field(env, &request)?;
    let build = reflection::method_named(env, &builder, "a", &[])?;
    let response = reflection::return_type(env, &build)?;
    let input_stream = env.find_class("java/io/InputStream")?;
    let source_of_stream = reflection::method_named(env, &okio, "m", &[&input_stream])?;
    let stream = empty_stream(env, &[])?;
    let source = reflection::invoke(env, &source_of_stream, &JObject::null(), &[&stream])?;
    let buffered_source = buffered_source_factory(env, &okio, &source)?;
    let body_constructor = body_constructor(env, &response_body, &okio_source)?;
    let http11 = http11(env, &protocol)?;
    Ok(Shape {
        chain_request: global(env, &chain_request)?,
        chain_proceed: global(env, &chain_proceed)?,
        request_url: global(env, &request_url)?,
        request_method: global(env, &request_method)?,
        request_headers: global(env, &request_headers)?,
        request_body: global(env, &request_body)?,
        builder_request: typed_global(env, &builder, &request)?,
        builder_protocol: typed_global(env, &builder, &protocol)?,
        builder_code: typed_global(env, &builder, &int)?,
        builder_message: typed_global(env, &builder, &string)?,
        builder_body: typed_global(env, &builder, &body_base)?,
        build: global(env, &build)?,
        response: global(env, &response)?,
        body_base: global(env, &body_base)?,
        http11: global(env, &http11)?,
        source_of_stream: global(env, &source_of_stream)?,
        buffered_source: global(env, &buffered_source)?,
        body_constructor: global(env, &body_constructor)?,
    })
}

fn set_progress(progress: Progress) {
    PROGRESS.with(|cell| cell.set(progress));
}

fn progress() -> Progress {
    PROGRESS.with(Cell::get)
}

fn proceed<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    request: &JObject,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    match reflection::invoke(env, shape.chain_proceed.as_obj(), chain, &[request]) {
        Ok(response) => {
            set_progress(Progress::Proceeded);
            Ok(response)
        }
        Err(error) => {
            set_progress(Progress::ProceedFailed);
            Err(error)
        }
    }
}

fn header_texts(env: &mut JNIEnv, headers: &JObject) -> Result<Vec<String>> {
    if headers.is_null() {
        return Ok(Vec::new());
    }
    let class = reflection::class_of(env, headers)?;
    let strings = env.find_class("[Ljava/lang/String;")?;
    let field = reflection::typed_field(env, &class, &strings)?;
    let values = JObjectArray::from(reflection::get(env, &field, headers)?);
    if values.is_null() {
        return Ok(Vec::new());
    }
    let mut texts = Vec::new();
    for index in 0..env.get_array_length(&values)? {
        let value = env.get_object_array_element(&values, index)?;
        texts.push(java::text(env, &value)?);
    }
    Ok(texts)
}

fn pairs(texts: &[String]) -> Vec<(String, String)> {
    let (pairs, _) = texts.as_chunks::<2>();
    pairs
        .iter()
        .map(|[name, value]| (name.clone(), value.clone()))
        .collect()
}

fn header_value<'value>(headers: &'value [(String, String)], name: &str) -> Option<&'value str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn request_headers(env: &mut JNIEnv, request: &JObject) -> Result<Vec<(String, String)>> {
    let shape = shape()?;
    let headers = reflection::get(env, shape.request_headers.as_obj(), request)?;
    Ok(pairs(&header_texts(env, &headers)?))
}

fn int_values(env: &mut JNIEnv, body: &JObject, fields: &[JObject]) -> Result<Vec<i32>> {
    let int = int_class(env)?;
    let mut numbers = Vec::new();
    for field in fields {
        let kind = reflection::field_type(env, field)?;
        if reflection::same(env, &kind, &int)? {
            numbers.push(reflection::get_int(env, field, body)?);
        }
    }
    Ok(numbers)
}

fn window(numbers: &[i32], length: usize) -> (usize, usize) {
    let [first, second] = numbers else {
        return (0, length);
    };
    let (low, high) = ((*first).min(*second), (*first).max(*second));
    let (Ok(low), Ok(high)) = (usize::try_from(low), usize::try_from(high)) else {
        return (0, length);
    };
    if low == 0 && low + high <= length {
        (low, high)
    } else {
        (0, length)
    }
}

fn held_bytes(env: &mut JNIEnv, body: &JObject, depth: usize) -> Result<Option<Vec<u8>>> {
    let class = reflection::class_of(env, body)?;
    let fields = reflection::instance_fields(env, &class)?;
    let bytes_class = env.find_class("[B")?;
    let mut held = None;
    for field in &fields {
        let kind = reflection::field_type(env, field)?;
        if reflection::same(env, &kind, &bytes_class)? {
            held = Some(reflection::get(env, field, body)?);
            break;
        }
    }
    let Some(array) = held.filter(|array| !array.is_null()) else {
        if depth >= MAX_BODY_WRAPPERS {
            return Ok(None);
        }
        for field in &fields {
            let kind = reflection::field_type(env, field)?;
            if reflection::is_abstract(env, &kind)?
                && !reflection::is_interface(env, &kind)?
                && reflection::is_instance(env, &kind, body)?
            {
                let inner = reflection::get(env, field, body)?;
                if inner.is_null() {
                    return Ok(None);
                }
                return held_bytes(env, &inner, depth + 1);
            }
        }
        return Ok(None);
    };
    let bytes = env.convert_byte_array(jni::objects::JByteArray::from(array))?;
    let (offset, count) = window(&int_values(env, body, &fields)?, bytes.len());
    let end = (offset + count).min(bytes.len());
    Ok(Some(bytes.get(offset..end).unwrap_or_default().to_vec()))
}

fn obfuscated_names() -> impl Iterator<Item = String> {
    let letters = || (b'a'..=b'z').map(char::from);
    letters().map(String::from).chain(
        letters().flat_map(move |first| letters().map(move |second| format!("{first}{second}"))),
    )
}

fn find_buffer_class(env: &mut JNIEnv) -> Result<GlobalRef> {
    let package = &phoenix_classes::classes()?.okio_package;
    let channel = env.find_class("java/nio/channels/ByteChannel")?;
    for name in obfuscated_names() {
        let Some(class) = java::discord_class(env, &format!("{package}.{name}"), false)? else {
            continue;
        };
        if reflection::is_interface(env, &class)? || !reflection::assignable(env, &channel, &class)?
        {
            continue;
        }
        for constructor in reflection::declared_constructors(env, &class)? {
            if reflection::parameter_types(env, &constructor)?.is_empty() {
                return global(env, &class);
            }
        }
    }
    Err(reflection::missing(&format!(
        "Phoenix's okio Buffer in {package}"
    )))
}

fn buffer_class<'local>(env: &mut JNIEnv<'local>) -> Result<JClass<'local>> {
    if let Some(found) = BUFFER_CLASS.get() {
        return local(env, found);
    }
    let found = find_buffer_class(env)?;
    local(env, BUFFER_CLASS.get_or_init(|| found))
}

fn written_body(env: &mut JNIEnv, body: &JObject) -> Result<Vec<u8>> {
    let shape = shape()?;
    let buffer_type = buffer_class(env)?;
    let buffer = env.new_object(&buffer_type, "()V", &[])?;
    let body_type = reflection::field_type(env, shape.request_body.as_obj())?;
    let void = reflection::primitive(env, "java/lang/Void")?;
    let mut writer = None;
    for method in reflection::declared_methods(env, &body_type)? {
        if !reflection::is_abstract(env, &method)? {
            continue;
        }
        let parameters = reflection::parameter_types(env, &method)?;
        let returned = reflection::return_type(env, &method)?;
        if parameters.len() == 1
            && reflection::same(env, &returned, &void)?
            && reflection::assignable(env, &parameters[0], &buffer_type)?
        {
            writer = Some(method);
            break;
        }
    }
    let writer = writer.ok_or_else(|| reflection::missing("Phoenix's request body writer"))?;
    reflection::invoke(env, &writer, body, &[&buffer])?;
    let input = env.find_class("java/io/InputStream")?;
    for method in reflection::public_methods(env, &buffer_type)? {
        let returned = reflection::return_type(env, &method)?;
        if reflection::parameter_types(env, &method)?.is_empty()
            && reflection::same(env, &returned, &input)?
        {
            let stream = reflection::invoke(env, &method, &buffer, &[])?;
            return content::read_stream(env, &stream);
        }
    }
    Err(reflection::missing("Phoenix's buffer input stream"))
}

fn body_bytes(env: &mut JNIEnv, body: &JObject) -> Result<Vec<u8>> {
    if let Some(held) = held_bytes(env, body, 0)? {
        return Ok(held);
    }
    written_body(env, body)
}

fn response_body<'local>(
    env: &mut JNIEnv<'local>,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let stream = empty_stream(env, bytes)?;
    let source = reflection::invoke(
        env,
        shape.source_of_stream.as_obj(),
        &JObject::null(),
        &[&stream],
    )?;
    let buffered = reflection::invoke(
        env,
        shape.buffered_source.as_obj(),
        &JObject::null(),
        &[&source],
    )?;
    let content_type = match content_type {
        Some(kind) => java::string(env, kind)?,
        None => JObject::null(),
    };
    let length = reflection::boxed_long(env, i64::try_from(bytes.len()).unwrap_or(i64::MAX))?;
    let one = java::boxed_int(env, 1)?;
    reflection::construct(
        env,
        shape.body_constructor.as_obj(),
        &[&content_type, &length, &buffered, &one],
    )
}

fn response<'local>(
    env: &mut JNIEnv<'local>,
    request: &JObject,
    status: i32,
    message: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let classes = phoenix_classes::classes()?;
    let builder_class = local(env, &classes.response_builder)?;
    let builder = env.new_object(&builder_class, "()V", &[])?;
    reflection::set(env, shape.builder_request.as_obj(), &builder, request)?;
    reflection::set(
        env,
        shape.builder_protocol.as_obj(),
        &builder,
        shape.http11.as_obj(),
    )?;
    reflection::set_int(env, shape.builder_code.as_obj(), &builder, status)?;
    let message = java::string(env, message)?;
    reflection::set(env, shape.builder_message.as_obj(), &builder, &message)?;
    let body = response_body(env, content_type, body)?;
    reflection::set(env, shape.builder_body.as_obj(), &builder, &body)?;
    reflection::invoke(env, shape.build.as_obj(), &builder, &[])
}

fn no_content<'local>(env: &mut JNIEnv<'local>, request: &JObject) -> Result<JObject<'local>> {
    response(env, request, 204, "No Content", None, &[])
}

fn local_response<'local>(
    env: &mut JNIEnv<'local>,
    request: &JObject,
    answer: &HttpResponse,
) -> Result<JObject<'local>> {
    let status = i32::try_from(answer.status).unwrap_or(200);
    response(
        env,
        request,
        status,
        "OK",
        header_value(&answer.headers, "content-type"),
        &answer.body,
    )
}

fn is_compression_pair(env: &mut JNIEnv, list: &JObject, index: i32) -> Result<bool> {
    let name = env
        .call_method(list, "get", "(I)Ljava/lang/Object;", &[JValue::Int(index)])?
        .l()?;
    if name.is_null() || !env.is_instance_of(&name, "java/lang/String")? {
        return Ok(false);
    }
    Ok(gateway_url::is_compression_parameter(&java::text(
        env, &name,
    )?))
}

fn list_size(env: &mut JNIEnv, list: &JObject) -> Result<i32> {
    env.call_method(list, "size", "()I", &[])?.i()
}

fn has_compression(env: &mut JNIEnv, list: &JObject) -> Result<bool> {
    let size = list_size(env, list)?;
    for index in (0..size).step_by(2) {
        if is_compression_pair(env, list, index)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn without_compression_pairs<'local>(
    env: &mut JNIEnv<'local>,
    list: &JObject,
) -> Result<JObject<'local>> {
    let kept = env.new_object("java/util/ArrayList", "()V", &[])?;
    let size = list_size(env, list)?;
    for index in (0..size).step_by(2) {
        if is_compression_pair(env, list, index)? {
            continue;
        }
        for offset in index..(index + 2).min(size) {
            let value = env
                .call_method(list, "get", "(I)Ljava/lang/Object;", &[JValue::Int(offset)])?
                .l()?;
            env.call_method(
                &kept,
                "add",
                "(Ljava/lang/Object;)Z",
                &[JValue::Object(&value)],
            )?;
        }
    }
    Ok(kept)
}

fn single<'local>(found: Vec<JObject<'local>>, what: &str) -> Result<JObject<'local>> {
    let mut found = found;
    if found.len() != 1 {
        return Err(reflection::missing(what));
    }
    Ok(found.remove(0))
}

fn remove_gateway_compression(env: &mut JNIEnv, url: &JObject, address: &str) -> Result<()> {
    let Some(changed) = gateway_url::without_compression(address) else {
        return Ok(());
    };
    let class = reflection::class_of(env, url)?;
    let string = string_class(env)?;
    let list = env.find_class("java/util/List")?;
    let mut address_fields = Vec::new();
    let mut query_fields = Vec::new();
    for field in reflection::instance_fields(env, &class)? {
        let kind = reflection::field_type(env, &field)?;
        let value = reflection::get(env, &field, url)?;
        if reflection::same(env, &kind, &string)? {
            if reflection::to_text(env, &value)? == address && !value.is_null() {
                address_fields.push(field);
            }
        } else if reflection::assignable(env, &list, &kind)?
            && !value.is_null()
            && has_compression(env, &value)?
        {
            query_fields.push(field);
        }
    }
    let name = reflection::class_name(env, &class)?;
    let address_field = single(
        address_fields,
        &format!("{name} has no single field holding its address"),
    )?;
    let query_field = single(query_fields, &format!("{name} has no single query list"))?;
    let query = reflection::get(env, &query_field, url)?;
    let kept = without_compression_pairs(env, &query)?;
    reflection::set(env, &query_field, url, &kept)?;
    let changed = java::string(env, &changed)?;
    reflection::set(env, &address_field, url, &changed)
}

fn decoded(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .filter(|_| bytes[index] == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                decoded.push(byte);
                index += 3;
            }
            None => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn raw_path_and_query(address: &str) -> (String, Option<String>) {
    let after_scheme = address.split_once("://").map_or(address, |(_, rest)| rest);
    let without_fragment = after_scheme.split('#').next().unwrap_or_default();
    let (authority_and_path, query) = match without_fragment.split_once('?') {
        Some((before, query)) => (before, Some(query.to_owned())),
        None => (without_fragment, None),
    };
    let path = authority_and_path.find('/').map_or_else(
        || "/".to_owned(),
        |start| authority_and_path[start..].to_owned(),
    );
    (path, query)
}

fn string_list<'local>(
    env: &mut JNIEnv<'local>,
    values: &[Option<String>],
) -> Result<JObject<'local>> {
    let list = env.new_object("java/util/ArrayList", "()V", &[])?;
    for value in values {
        let element = match value {
            Some(value) => java::string(env, value)?,
            None => JObject::null(),
        };
        env.call_method(
            &list,
            "add",
            "(Ljava/lang/Object;)Z",
            &[JValue::Object(&element)],
        )?;
    }
    Ok(list)
}

fn url_constructor<'local>(env: &mut JNIEnv<'local>, url_type: &JClass) -> Result<JObject<'local>> {
    let int = int_class(env)?;
    let list = env.find_class("java/util/ArrayList")?;
    let string = string_class(env)?;
    for constructor in reflection::declared_constructors(env, url_type)? {
        let mut counts = [0usize; 3];
        for parameter in reflection::parameter_types(env, &constructor)? {
            for (slot, kind) in [&int, &list, &string].into_iter().enumerate() {
                if reflection::same(env, &parameter, kind)? {
                    counts[slot] += 1;
                }
            }
        }
        if counts == [1, 2, 6] {
            return Ok(constructor);
        }
    }
    Err(reflection::missing("Phoenix's URL constructor"))
}

fn url_like<'local>(
    env: &mut JNIEnv<'local>,
    template: &JObject,
    address: &str,
) -> Result<JObject<'local>> {
    let classes = phoenix_classes::classes()?;
    let url_type = local(env, &classes.url)?;
    let (path, query) = raw_path_and_query(address);
    let segments: Vec<Option<String>> = path
        .trim_start_matches('/')
        .split('/')
        .map(|segment| Some(decoded(segment)))
        .collect();
    let query: Option<Vec<Option<String>>> = query.map(|query| {
        query
            .split('&')
            .flat_map(|pair| match pair.split_once('=') {
                Some((name, value)) => [Some(decoded(name)), Some(decoded(value))],
                None => [Some(decoded(pair)), None],
            })
            .collect()
    });
    let string = string_class(env)?;
    let int = int_class(env)?;
    let list = env.find_class("java/util/ArrayList")?;
    let mut identity = Vec::new();
    for field in reflection::instance_fields(env, &url_type)? {
        let kind = reflection::field_type(env, &field)?;
        if identity.len() < 4 && reflection::same(env, &kind, &string)? {
            identity.push(reflection::get(env, &field, template)?);
        }
    }
    let port_field = reflection::typed_field(env, &url_type, &int)?;
    let port = reflection::get_int(env, &port_field, template)?;
    let port = java::boxed_int(env, port)?;
    let segments = string_list(env, &segments)?;
    let query = match &query {
        Some(query) => string_list(env, query)?,
        None => JObject::null(),
    };
    let address = java::string(env, address)?;
    let constructor = url_constructor(env, &url_type)?;
    let mut arguments: Vec<JObject> = Vec::new();
    let (mut strings, mut lists) = (0usize, 0usize);
    for parameter in reflection::parameter_types(env, &constructor)? {
        let argument = if reflection::same(env, &parameter, &int)? {
            env.new_local_ref(&port)?
        } else if reflection::same(env, &parameter, &list)? {
            lists += 1;
            env.new_local_ref(if lists == 1 { &segments } else { &query })?
        } else {
            strings += 1;
            match strings - 1 {
                index @ 0..=3 => match identity.get(index) {
                    Some(value) => env.new_local_ref(value)?,
                    None => JObject::null(),
                },
                4 => JObject::null(),
                _ => env.new_local_ref(&address)?,
            }
        };
        arguments.push(argument);
    }
    let references: Vec<&JObject> = arguments.iter().collect();
    reflection::construct(env, &constructor, &references)
}

fn body_factory_matches(env: &mut JNIEnv, method: &JObject, body_type: &JClass) -> Result<bool> {
    let string = string_class(env)?;
    let parameters = reflection::parameter_types(env, method)?;
    if parameters.len() != 2 {
        return Ok(false);
    }
    let mut strings = 0;
    for parameter in &parameters {
        if reflection::is_primitive(env, parameter)? {
            return Ok(false);
        }
        if reflection::same(env, parameter, &string)? {
            strings += 1;
        }
    }
    let returned = reflection::return_type(env, method)?;
    Ok(strings == 1 && reflection::assignable(env, body_type, &returned)?)
}

fn body_factory<'local>(
    env: &mut JNIEnv<'local>,
    body_type: &JClass,
) -> Result<(JObject<'local>, JObject<'local>)> {
    for method in reflection::declared_methods(env, body_type)? {
        if reflection::is_static(env, &method)? && body_factory_matches(env, &method, body_type)? {
            return Ok((JObject::null(), method));
        }
    }
    let type_name = reflection::class_name(env, body_type)?;
    for field in reflection::declared_fields(env, body_type)? {
        if !reflection::is_static(env, &field)? {
            continue;
        }
        let kind = reflection::field_type(env, &field)?;
        if reflection::same(env, &kind, body_type)?
            || !reflection::class_name(env, &kind)?.starts_with(&type_name)
        {
            continue;
        }
        env.call_method(&field, "setAccessible", "(Z)V", &[JValue::Bool(1)])?;
        let companion = reflection::get(env, &field, &JObject::null())?;
        if companion.is_null() {
            continue;
        }
        let companion_class = reflection::class_of(env, &companion)?;
        for method in reflection::declared_methods(env, &companion_class)? {
            if !reflection::is_static(env, &method)?
                && body_factory_matches(env, &method, body_type)?
            {
                return Ok((companion, method));
            }
        }
    }
    Err(reflection::missing("Phoenix's request body factory"))
}

fn request_body<'local>(
    env: &mut JNIEnv<'local>,
    body_type: &JClass,
    content: &str,
) -> Result<JObject<'local>> {
    let (owner, factory) = body_factory(env, body_type)?;
    let string = string_class(env)?;
    let content = java::string(env, content)?;
    let mut arguments = Vec::new();
    for parameter in reflection::parameter_types(env, &factory)? {
        arguments.push(if reflection::same(env, &parameter, &string)? {
            env.new_local_ref(&content)?
        } else {
            JObject::null()
        });
    }
    let references: Vec<&JObject> = arguments.iter().collect();
    reflection::invoke(env, &factory, &owner, &references)
}

fn string_array<'local>(
    env: &mut JNIEnv<'local>,
    headers: &[(String, String)],
) -> Result<JObject<'local>> {
    let flat: Vec<&str> = headers
        .iter()
        .flat_map(|(name, value)| [name.as_str(), value.as_str()])
        .collect();
    Ok(JObject::from(content::strings(env, &flat)?))
}

fn new_request<'local>(
    env: &mut JNIEnv<'local>,
    template: &JObject,
    address: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let classes = phoenix_classes::classes()?;
    let request_type = local(env, &classes.request)?;
    let url_type = local(env, &classes.url)?;
    let url = url_like(env, template, address)?;
    let headers_type = reflection::field_type(env, shape.request_headers.as_obj())?;
    let strings_class = env.find_class("[Ljava/lang/String;")?;
    let mut header_constructor = None;
    for constructor in reflection::declared_constructors(env, &headers_type)? {
        let parameters = reflection::parameter_types(env, &constructor)?;
        if parameters.len() == 1 && reflection::same(env, &parameters[0], &strings_class)? {
            header_constructor = Some(constructor);
            break;
        }
    }
    let header_constructor =
        header_constructor.ok_or_else(|| reflection::missing("Phoenix's headers constructor"))?;
    let header_values = string_array(env, headers)?;
    let header_object = reflection::construct(env, &header_constructor, &[&header_values])?;
    let body_type = reflection::field_type(env, shape.request_body.as_obj())?;
    let body = match body {
        Some(body) => request_body(env, &body_type, body)?,
        None => JObject::null(),
    };
    let string = string_class(env)?;
    let map = env.find_class("java/util/Map")?;
    let method = java::string(env, method)?;
    for constructor in reflection::declared_constructors(env, &request_type)? {
        let parameters = reflection::parameter_types(env, &constructor)?;
        let mut seen = [false; 4];
        for parameter in &parameters {
            for (slot, kind) in [&url_type, &string, &headers_type, &body_type]
                .into_iter()
                .enumerate()
            {
                if reflection::same(env, parameter, kind)? {
                    seen[slot] = true;
                }
            }
        }
        if seen != [true; 4] {
            continue;
        }
        let mut arguments = Vec::new();
        for parameter in &parameters {
            let argument = if reflection::same(env, parameter, &url_type)? {
                env.new_local_ref(&url)?
            } else if reflection::same(env, parameter, &string)? {
                env.new_local_ref(&method)?
            } else if reflection::same(env, parameter, &headers_type)? {
                env.new_local_ref(&header_object)?
            } else if reflection::same(env, parameter, &body_type)? {
                env.new_local_ref(&body)?
            } else if reflection::assignable(env, &map, parameter)? {
                env.new_object("java/util/LinkedHashMap", "()V", &[])?
            } else {
                JObject::null()
            };
            arguments.push(argument);
        }
        let references: Vec<&JObject> = arguments.iter().collect();
        return reflection::construct(env, &constructor, &references);
    }
    Err(reflection::missing("Phoenix's request constructor"))
}

fn rebuilt_request<'local>(
    env: &mut JNIEnv<'local>,
    request: &JObject,
    changed: &HttpRequest,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let template = reflection::get(env, shape.request_url.as_obj(), request)?;
    if template.is_null() {
        return Err(reflection::missing("Phoenix request URL"));
    }
    let body = String::from_utf8_lossy(&changed.body).into_owned();
    let body = (!body.is_empty()).then_some(body.as_str());
    new_request(
        env,
        &template,
        &changed.url,
        &changed.method,
        &changed.headers,
        body,
    )
}

fn body_text(env: &mut JNIEnv, body: &JObject) -> Result<String> {
    if body.is_null() {
        return Ok(String::new());
    }
    let class = reflection::class_of(env, body)?;
    let read = reflection::method_named(env, &class, "n", &[])?;
    let text = reflection::invoke(env, &read, body, &[])?;
    java::text(env, &text)
}

fn body_content_type(env: &mut JNIEnv, body: &JObject) -> Result<Option<String>> {
    let class = reflection::class_of(env, body)?;
    let kind = reflection::method_named(env, &class, "i", &[])?;
    let kind = reflection::invoke(env, &kind, body, &[])?;
    (!kind.is_null())
        .then(|| reflection::to_text(env, &kind))
        .transpose()
}

struct ReadResponse<'local> {
    body: JObject<'local>,
    status: i32,
    headers: Vec<(String, String)>,
}

fn read_response<'local>(
    env: &mut JNIEnv<'local>,
    response: &JObject,
) -> Result<ReadResponse<'local>> {
    let shape = shape()?;
    let class = reflection::class_of(env, response)?;
    let body_base = local(env, &shape.body_base)?;
    let body_field = reflection::typed_field(env, &class, &body_base)?;
    let body = reflection::get(env, &body_field, response)?;
    let int = int_class(env)?;
    let status_field = reflection::typed_field(env, &class, &int)?;
    let status = reflection::get_int(env, &status_field, response)?;
    let headers = match headers_field(env, &class)? {
        Some(field) => {
            let headers = reflection::get(env, &field, response)?;
            pairs(&header_texts(env, &headers)?)
        }
        None => Vec::new(),
    };
    Ok(ReadResponse {
        body,
        status,
        headers,
    })
}

fn rebuilt_response<'local>(
    env: &mut JNIEnv<'local>,
    response: JObject<'local>,
    status: i32,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let class = reflection::class_of(env, &response)?;
    let new_builder = reflection::method_named(env, &class, "i", &[])?;
    let builder = reflection::invoke(env, &new_builder, &response, &[])?;
    if builder.is_null() {
        return Ok(response);
    }
    let builder_class = reflection::class_of(env, &builder)?;
    let headers_field = reflection::named_field(env, &builder_class, "f")?;
    let headers = reflection::get(env, &headers_field, &builder)?;
    let headers_class = reflection::class_of(env, &headers)?;
    let string = string_class(env)?;
    let remove = reflection::method_named(env, &headers_class, "g", &[&string])?;
    for name in ["Content-Encoding", "Content-Length"] {
        let name = java::string(env, name)?;
        reflection::invoke(env, &remove, &headers, &[&name])?;
    }
    let int = int_class(env)?;
    let code = reflection::typed_field(env, &builder_class, &int)?;
    reflection::set_int(env, &code, &builder, status)?;
    let body_base = local(env, &shape.body_base)?;
    let body_field = reflection::typed_field(env, &builder_class, &body_base)?;
    let replacement = response_body(env, content_type, body)?;
    reflection::set(env, &body_field, &builder, &replacement)?;
    let build = reflection::method_named(env, &builder_class, "a", &[])?;
    let built = reflection::invoke(env, &build, &builder, &[])?;
    Ok(if built.is_null() { response } else { built })
}

fn finished_response<'local>(
    env: &mut JNIEnv<'local>,
    response: JObject<'local>,
    exchange_id: u64,
) -> Result<JObject<'local>> {
    let read = read_response(env, &response)?;
    if read.body.is_null() {
        exchange::abandon(exchange_id);
        return Ok(response);
    }
    let content = body_text(env, &read.body)?.into_bytes();
    let content_type = body_content_type(env, &read.body)?;
    let unchanged = HttpResponse {
        status: i64::from(read.status),
        headers: read.headers,
        body: content.clone(),
    };
    match exchange::finish_response(exchange_id, unchanged) {
        None => rebuilt_response(
            env,
            response,
            read.status,
            content_type.as_deref(),
            &content,
        ),
        Some(changed) => {
            let kind = header_value(&changed.headers, "content-type")
                .map(str::to_owned)
                .or(content_type);
            let status = i32::try_from(changed.status).unwrap_or(read.status);
            rebuilt_response(env, response, status, kind.as_deref(), &changed.body)
        }
    }
}

fn read_exchange(env: &mut JNIEnv, request: &JObject, method: &str) -> Result<Decision> {
    let shape = shape()?;
    let url = reflection::get(env, shape.request_url.as_obj(), request)?;
    if url.is_null() {
        return Err(reflection::missing("Phoenix request URL"));
    }
    let url = reflection::to_text(env, &url)?;
    let headers = request_headers(env, request)?;
    let body = reflection::get(env, shape.request_body.as_obj(), request)?;
    let body = if body.is_null() {
        Vec::new()
    } else {
        body_bytes(env, &body)?
    };
    let outgoing = HttpRequest {
        method: method.to_owned(),
        url,
        path: String::new(),
        headers,
        body,
    };
    Ok(exchange::begin_request(outgoing, STAGES))
}

fn logged<T>(env: &mut JNIEnv, operation: &str, outcome: Result<T>) -> Option<T> {
    match outcome {
        Ok(value) => Some(value),
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to {operation}: {described}"));
            None
        }
    }
}

fn forward<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    request: &JObject,
    changed: Option<&HttpRequest>,
    exchange_id: Option<u64>,
) -> Result<JObject<'local>> {
    let rebuilt = changed.and_then(|changed| {
        let outcome = rebuilt_request(env, request, changed);
        logged(env, "rewrite a Discord request for a plugin", outcome)
    });
    let outgoing = match &rebuilt {
        Some(rebuilt) => rebuilt,
        None => request,
    };
    let response = match proceed(env, chain, outgoing) {
        Ok(response) => response,
        Err(error) => {
            if let Some(id) = exchange_id {
                exchange::abandon(id);
            }
            return Err(error);
        }
    };
    let Some(id) = exchange_id else {
        return Ok(response);
    };
    if response.is_null() {
        exchange::abandon(id);
        return Ok(response);
    }
    let kept = env.new_local_ref(&response)?;
    let finished = finished_response(env, response, id);
    match logged(env, "change a Discord response for a plugin", finished) {
        Some(finished) => Ok(finished),
        None => {
            exchange::abandon(id);
            Ok(kept)
        }
    }
}

fn exchange_request<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    request: &JObject,
    method: &str,
) -> Result<JObject<'local>> {
    let decision = read_exchange(env, request, method);
    let Some(decision) = logged(env, "read a Discord request for plugins", decision) else {
        return proceed(env, chain, request);
    };
    match decision {
        Decision::Block => no_content(env, request),
        Decision::Respond(answer) => {
            let answered = local_response(env, request, &answer);
            match logged(env, "answer a Discord request for a plugin", answered) {
                Some(answered) => Ok(answered),
                None => proceed(env, chain, request),
            }
        }
        Decision::Forward {
            request: changed,
            exchange,
        } => forward(
            env,
            chain,
            request,
            changed.as_ref(),
            exchange.filter(|id| *id != 0),
        ),
    }
}

fn find_call<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    client: &JClass,
) -> Result<Option<JObject<'local>>> {
    let chain_class = reflection::class_of(env, chain)?;
    for field in reflection::instance_fields(env, &chain_class)? {
        let value = reflection::get(env, &field, chain)?;
        if value.is_null() {
            continue;
        }
        let value_class = reflection::class_of(env, &value)?;
        if !reflection::fields_of_type(env, &value_class, client)?.is_empty() {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn remember_template(
    env: &mut JNIEnv,
    chain: &JObject,
    request: &JObject,
    host: &str,
    path: &str,
) -> Result<()> {
    if host != "discord.com" || !path.starts_with(API_PREFIX) {
        return Ok(());
    }
    let headers = request_headers(env, request)?;
    if header_value(&headers, "authorization").is_none_or(str::is_empty) {
        return Ok(());
    }
    let request = global(env, request)?;
    let mut held = TEMPLATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(template) = held.as_mut() {
        template.request = request;
        return Ok(());
    }
    drop(held);
    let classes = phoenix_classes::classes()?;
    let client_class = local(env, &classes.client)?;
    let Some(call) = find_call(env, chain, &client_class)? else {
        return Ok(());
    };
    let call_class = reflection::class_of(env, &call)?;
    let client_field = reflection::fields_of_type(env, &call_class, &client_class)?.remove(0);
    let client = reflection::get(env, &client_field, &call)?;
    let template = Template {
        request,
        client: global(env, &client)?,
        call_class: global(env, &call_class)?,
    };
    *TEMPLATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(template);
    Ok(())
}

fn intercept<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    request: &JObject,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let url = reflection::get(env, shape.request_url.as_obj(), request)?;
    if url.is_null() {
        return proceed(env, chain, request);
    }
    let address = reflection::to_text(env, &url)?;
    let host = host_of(&address).to_ascii_lowercase();
    let path = path_of(&address);
    let remembered = remember_template(env, chain, request, &host, &path);
    logged(env, "remember Discord's API request shape", remembered);
    let method = reflection::get(env, shape.request_method.as_obj(), request)?;
    let method = Some(java::text(env, &method)?)
        .filter(|method| !method.is_empty())
        .unwrap_or_else(|| "GET".into());
    let flags = exchange::plan_flags(&method, &address, false);
    if flags & exchange::BLOCK != 0 {
        app::note_blocked_request();
        log(&format!("Blocked telemetry request {path}"));
        return no_content(env, request);
    }
    if flags & exchange::PLAIN_GATEWAY != 0 {
        let removed = remove_gateway_compression(env, &url, &address);
        logged(env, "remove gateway compression", removed);
    }
    if flags & (exchange::MARK_STAFF | exchange::INTERCEPT) == 0 {
        return proceed(env, chain, request);
    }
    exchange_request(env, chain, request, &method)
}

fn carry_checked(env: &mut JNIEnv) -> Result<()> {
    let Some(thrown) = reflection::take_exception(env)? else {
        return Ok(());
    };
    if env.is_instance_of(&thrown, "java/lang/RuntimeException")?
        || env.is_instance_of(&thrown, "java/lang/Error")?
    {
        return env.throw(thrown);
    }
    let message = env.new_string(CARRIED)?;
    let carried = env.new_object(
        "java/lang/RuntimeException",
        "(Ljava/lang/String;Ljava/lang/Throwable;)V",
        &[JValue::Object(&message), JValue::Object(&thrown)],
    )?;
    env.throw(JThrowable::from(carried))
}

fn intercept_carrying<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let request = reflection::get(env, shape.chain_request.as_obj(), chain)?;
    if request.is_null() {
        return Ok(JObject::null());
    }
    set_progress(Progress::Before);
    let outcome = intercept(env, chain, &request);
    match (outcome, progress()) {
        (Ok(response), _) => Ok(response),
        (Err(error), Progress::ProceedFailed) => {
            carry_checked(env)?;
            Err(error)
        }
        (Err(error), Progress::Before) => {
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to process a Phoenix request: {described}"));
            proceed(env, chain, &request).inspect_err(|_| {
                let _ = carry_checked(env);
            })
        }
        (Err(error), Progress::Proceeded) => Err(error),
    }
}

fn unwrap_carried(env: &mut JNIEnv) -> Result<()> {
    let Some(thrown) = reflection::take_exception(env)? else {
        return Ok(());
    };
    if !env.is_instance_of(&thrown, "java/lang/RuntimeException")? {
        return env.throw(thrown);
    }
    let message = env
        .call_method(&thrown, "getMessage", "()Ljava/lang/String;", &[])?
        .l()?;
    if java::text(env, &message)? != CARRIED {
        return env.throw(thrown);
    }
    let cause = env
        .call_method(&thrown, "getCause", "()Ljava/lang/Throwable;", &[])?
        .l()?;
    if cause.is_null() {
        return env.throw(thrown);
    }
    env.throw(JThrowable::from(cause))
}

fn install_unwrapping(env: &mut JNIEnv) -> Result<()> {
    let shape = shape()?;
    java::hook_passthrough(
        env,
        shape.chain_proceed.as_obj(),
        |env, chain| match java::proceed(env, chain) {
            Ok(response) => Ok(response),
            Err(Error::JavaException) => {
                unwrap_carried(env)?;
                Err(Error::JavaException)
            }
            Err(other) => Err(other),
        },
    )
}

fn add_interceptor(
    env: &mut JNIEnv,
    builder: &JObject,
    field: &JObject,
    interceptor: &JObject,
) -> Result<()> {
    if builder.is_null() {
        return Ok(());
    }
    let configured = reflection::get(env, field, builder)?;
    if configured.is_null() {
        return Ok(());
    }
    let present = env
        .call_method(
            &configured,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[JValue::Object(interceptor)],
        )?
        .z()?;
    if present {
        return Ok(());
    }
    let replacement = env.new_object(
        "java/util/ArrayList",
        "(Ljava/util/Collection;)V",
        &[JValue::Object(&configured)],
    )?;
    env.call_method(
        &replacement,
        "add",
        "(Ljava/lang/Object;)Z",
        &[JValue::Object(interceptor)],
    )?;
    reflection::set(env, field, builder, &replacement)
}

pub fn install(env: &mut JNIEnv) -> Result<()> {
    let verified = verify_shape(env)?;
    let _ = SHAPE.set(verified);
    let classes = phoenix_classes::classes()?;
    let interceptor_type = local(env, &classes.interceptor)?;
    let interceptor = java::proxy(
        env,
        &interceptor_type,
        Arc::new(|env, invocation| {
            if invocation.method != "a" {
                return Ok(JObject::null());
            }
            let chain = java::element(env, &invocation.arguments, 0)?;
            if chain.is_null() {
                return Ok(JObject::null());
            }
            intercept_carrying(env, &chain)
        }),
    )?;
    let interceptor = global(env, &interceptor)?;
    install_unwrapping(env)?;
    let builder_type = local(env, &classes.builder)?;
    let client_type = local(env, &classes.client)?;
    let field = reflection::named_field(env, &builder_type, INTERCEPTOR_FIELD)?;
    let field = global(env, &field)?;
    let parameters = java::class_array(env, &[&builder_type])?;
    let constructor = env
        .call_method(
            &client_type,
            "getDeclaredConstructor",
            "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;",
            &[JValue::Object(&parameters)],
        )?
        .l()?;
    java::hook(env, &constructor, move |env, chain| {
        let builder = java::argument(env, chain, 0)?;
        let added = add_interceptor(env, &builder, field.as_obj(), interceptor.as_obj());
        java::log_failure(env, "add the Phoenix network interceptor", added);
        java::proceed(env, chain)
    })?;
    log("Hooked Phoenix's shaded OkHttp client");
    Ok(())
}

struct DiscordAnswer {
    status: i32,
    url: String,
    headers: String,
    body: String,
}

fn api_base(template_url: &str) -> Option<String> {
    let address = template_url.split('?').next().unwrap_or_default();
    let start = address.find(API_PREFIX)?;
    let after = start + API_PREFIX.len();
    let end = address[after..]
        .find('/')
        .map_or(address.len(), |offset| after + offset);
    Some(address[..end].to_owned())
}

fn template_headers(
    env: &mut JNIEnv,
    template: &JObject,
    body: &str,
) -> Result<Vec<(String, String)>> {
    let mut headers: Vec<(String, String)> = request_headers(env, template)?
        .into_iter()
        .filter(|(name, _)| !DROPPED_TEMPLATE_HEADERS.contains(&name.to_ascii_lowercase().as_str()))
        .collect();
    if !body.is_empty() {
        headers.push(("Content-Type".into(), "application/json".into()));
    }
    Ok(headers)
}

fn new_call<'local>(
    env: &mut JNIEnv<'local>,
    template: &Template,
    request: &JObject,
) -> Result<JObject<'local>> {
    let classes = phoenix_classes::classes()?;
    let client_type = local(env, &classes.client)?;
    let request_type = local(env, &classes.request)?;
    let boolean = reflection::primitive(env, "java/lang/Boolean")?;
    let call_class = local(env, &template.call_class)?;
    for constructor in reflection::declared_constructors(env, &call_class)? {
        let parameters = reflection::parameter_types(env, &constructor)?;
        if parameters.len() == 3
            && reflection::same(env, &parameters[0], &client_type)?
            && reflection::same(env, &parameters[1], &request_type)?
            && reflection::same(env, &parameters[2], &boolean)?
        {
            let no = java::boxed_bool(env, false)?;
            return reflection::construct(
                env,
                &constructor,
                &[template.client.as_obj(), request, &no],
            );
        }
    }
    Err(reflection::missing("Phoenix's call constructor"))
}

fn execute_method<'local>(
    env: &mut JNIEnv<'local>,
    call_class: &JObject,
) -> Result<JObject<'local>> {
    let shape = shape()?;
    let response = local(env, &shape.response)?;
    let mut candidates = Vec::new();
    for method in reflection::declared_methods(env, call_class)? {
        if reflection::is_static(env, &method)?
            || !reflection::parameter_types(env, &method)?.is_empty()
        {
            continue;
        }
        let returned = reflection::return_type(env, &method)?;
        if reflection::same(env, &returned, &response)? {
            let name = reflection::member_name(env, &method)?;
            candidates.push((name, method));
        }
    }
    candidates.sort_by(|first, second| first.0.cmp(&second.0));
    candidates
        .into_iter()
        .next()
        .map(|(_, method)| method)
        .ok_or_else(|| reflection::missing("Phoenix's call execute method"))
}

fn headers_json(headers: &[(String, String)]) -> String {
    let fields: Map<String, Value> = headers
        .iter()
        .map(|(name, value)| (name.clone(), Value::String(value.clone())))
        .collect();
    Value::Object(fields).to_string()
}

fn execute_discord_request(
    env: &mut JNIEnv,
    method: &str,
    path: &str,
    body: &str,
) -> Result<Option<DiscordAnswer>> {
    let Some(template) = TEMPLATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    else {
        return Ok(None);
    };
    let shape = shape()?;
    let template_url = reflection::get(env, shape.request_url.as_obj(), template.request.as_obj())?;
    if template_url.is_null() {
        return Ok(None);
    }
    let Some(base) = api_base(&reflection::to_text(env, &template_url)?) else {
        return Ok(None);
    };
    let address = format!("{base}{path}");
    let headers = template_headers(env, template.request.as_obj(), body)?;
    let request = new_request(
        env,
        &template_url,
        &address,
        method,
        &headers,
        (!body.is_empty()).then_some(body),
    )?;
    let call = new_call(env, &template, &request)?;
    let call_class = local(env, &template.call_class)?;
    let execute = execute_method(env, &call_class)?;
    let response = reflection::invoke(env, &execute, &call, &[])?;
    if response.is_null() {
        return Ok(None);
    }
    let read = read_response(env, &response).and_then(|read| {
        let text = body_text(env, &read.body)?;
        Ok(DiscordAnswer {
            status: read.status,
            url: address,
            headers: headers_json(&read.headers),
            body: text,
        })
    });
    if env.is_instance_of(&response, "java/io/Closeable")? {
        content::close(env, &response);
    }
    read.map(Some)
}

fn not_ready(request: u64) -> CompletedRequest {
    CompletedRequest {
        request,
        status: 0,
        ok: false,
        url: String::new(),
        headers: "{}".into(),
        body: String::new(),
        body_base64: None,
        error: Some(NOT_READY.into()),
    }
}

fn discord_request(
    vm: &JavaVM,
    request: u64,
    method: &str,
    path: &str,
    body: &str,
) -> CompletedRequest {
    let Ok(mut env) = vm.attach_current_thread() else {
        return not_ready(request);
    };
    let outcome = execute_discord_request(&mut env, method, path, body);
    let Some(Some(answer)) = logged(
        &mut env,
        &format!("send Discord request {request}"),
        outcome,
    ) else {
        return not_ready(request);
    };
    CompletedRequest {
        request,
        status: i64::from(answer.status),
        ok: (200..300).contains(&answer.status),
        url: answer.url,
        headers: answer.headers,
        body: answer.body,
        body_base64: None,
        error: None,
    }
}

pub fn send_discord_request(vm: JavaVM, request: u64, method: String, path: String, body: String) {
    let spawned = std::thread::Builder::new()
        .name("astral-discord-request".into())
        .spawn(move || app::complete_request(discord_request(&vm, request, &method, &path, &body)));
    if spawned.is_err() {
        app::complete_request(not_ready(request));
    }
}
