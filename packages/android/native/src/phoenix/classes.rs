use std::path::Path;
use std::sync::OnceLock;

use jni::JNIEnv;
use jni::errors::{Error, Result};
use jni::objects::{GlobalRef, JClass, JObject};
use serde_json::{Value, json};

use crate::runtime::bridge::log;
use crate::{runtime::java, runtime::reflection};

const CACHE: &str = "files/astral/phoenix-classes.json";
const CLIENT_ANCHOR: &str = "Null interceptor: ";
const REQUEST_ANCHOR: &str = "Request{method=";
const CHAIN_ANCHOR: &str = "network interceptor ";
const RESPONSE_BUILDER_ANCHOR: &str = "code < 0: ";
const PROTOCOL_ANCHOR: &str = "h2_prior_knowledge";
const ANCHORS: [&str; 5] = [
    CLIENT_ANCHOR,
    REQUEST_ANCHOR,
    CHAIN_ANCHOR,
    RESPONSE_BUILDER_ANCHOR,
    PROTOCOL_ANCHOR,
];

struct Names {
    client: String,
    builder: String,
    interceptor: String,
    chain: String,
    request: String,
    url: String,
    response_builder: String,
    response_body: String,
    protocol: String,
    okio: String,
    okio_source: String,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            client: "g90.i0".into(),
            builder: "g90.h0".into(),
            interceptor: "g90.c0".into(),
            chain: "m90.e".into(),
            request: "g90.k0".into(),
            url: "g90.b0".into(),
            response_builder: "g90.p0".into(),
            response_body: "g90.r0".into(),
            protocol: "g90.j0".into(),
            okio: "w90.b".into(),
            okio_source: "w90.j".into(),
        }
    }
}

pub struct Classes {
    pub client: GlobalRef,
    pub builder: GlobalRef,
    pub interceptor: GlobalRef,
    pub chain: GlobalRef,
    pub request: GlobalRef,
    pub url: GlobalRef,
    pub response_builder: GlobalRef,
    pub response_body: GlobalRef,
    pub protocol: GlobalRef,
    pub okio: GlobalRef,
    pub okio_source: GlobalRef,
    pub okio_package: String,
}

static CLASSES: OnceLock<Classes> = OnceLock::new();

pub fn classes() -> Result<&'static Classes> {
    CLASSES
        .get()
        .ok_or(Error::NullPtr("Phoenix's OkHttp classes are not resolved"))
}

pub fn local<'local>(env: &mut JNIEnv<'local>, class: &GlobalRef) -> Result<JClass<'local>> {
    Ok(JClass::from(env.new_local_ref(class.as_obj())?))
}

fn apk_key(apk: &Path) -> Option<String> {
    let metadata = std::fs::metadata(apk).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some(format!("{}:{modified}", metadata.len()))
}

fn cached(cache: &Path, key: &str) -> Option<Value> {
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(cache).ok()?).ok()?;
    (stored.get("key")?.as_str()? == key).then(|| stored.get("classes").cloned())?
}

fn anchored(source_dir: &str, data_dir: &str) -> Value {
    let apk = Path::new(source_dir);
    let cache = Path::new(data_dir).join(CACHE);
    let key = apk_key(apk).unwrap_or_default();
    if let Some(found) = cached(&cache, &key) {
        return found;
    }
    let classes = astral_core::support::dex::anchored_classes(source_dir, &ANCHORS);
    let stored = json!({ "key": key, "classes": classes });
    if let Err(error) = std::fs::write(&cache, stored.to_string()) {
        log(&format!("Failed to cache Discord's classes: {error}"));
    }
    classes
}

fn first_anchored<'local>(
    env: &mut JNIEnv<'local>,
    found: &Value,
    anchor: &str,
    accept: fn(&mut JNIEnv, &JClass) -> Result<bool>,
) -> Result<Option<JClass<'local>>> {
    let Some(names) = found.get(anchor).and_then(Value::as_array) else {
        return Ok(None);
    };
    for name in names.iter().filter_map(Value::as_str) {
        let Some(class) = java::discord_class(env, name, false)? else {
            continue;
        };
        if accept(env, &class)? {
            return Ok(Some(class));
        }
    }
    Ok(None)
}

fn any_class(_: &mut JNIEnv, _: &JClass) -> Result<bool> {
    Ok(true)
}

fn enum_class(env: &mut JNIEnv, class: &JClass) -> Result<bool> {
    reflection::is_enum(env, class)
}

fn builder_of<'local>(env: &mut JNIEnv<'local>, client: &JClass) -> Result<Option<JClass<'local>>> {
    for constructor in reflection::declared_constructors(env, client)? {
        let mut parameters = reflection::parameter_types(env, &constructor)?;
        if parameters.len() != 1 {
            continue;
        }
        let parameter = parameters.remove(0);
        if !reflection::is_primitive(env, &parameter)?
            && reflection::same_package(env, &parameter, client)?
        {
            return Ok(Some(parameter));
        }
    }
    Ok(None)
}

fn interceptor_of<'local>(
    env: &mut JNIEnv<'local>,
    builder: &JClass,
) -> Result<Option<JClass<'local>>> {
    for method in reflection::declared_methods(env, builder)? {
        let returned = reflection::return_type(env, &method)?;
        let mut parameters = reflection::parameter_types(env, &method)?;
        if parameters.len() != 1 || !reflection::same(env, &returned, builder)? {
            continue;
        }
        let parameter = parameters.remove(0);
        if reflection::is_interface(env, &parameter)?
            && reflection::same_package(env, &parameter, builder)?
        {
            return Ok(Some(parameter));
        }
    }
    Ok(None)
}

fn plain_type(env: &mut JNIEnv, kind: &JClass, owner: &JClass) -> Result<bool> {
    let iterable = env.find_class("java/lang/Iterable")?;
    Ok(reflection::same_package(env, kind, owner)?
        && !reflection::is_interface(env, kind)?
        && !reflection::is_abstract(env, kind)?
        && !reflection::assignable(env, &iterable, kind)?
        && !reflection::is_enum(env, kind)?)
}

fn url_of<'local>(env: &mut JNIEnv<'local>, request: &JClass) -> Result<Option<JClass<'local>>> {
    for field in reflection::declared_fields(env, request)? {
        if reflection::is_static(env, &field)? {
            continue;
        }
        let kind = reflection::field_type(env, &field)?;
        if plain_type(env, &kind, request)? {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

fn named(env: &mut JNIEnv, class: &JClass) -> Result<String> {
    reflection::class_name(env, class)
}

fn refine(env: &mut JNIEnv, names: &mut Names, found: &Value) -> Result<()> {
    if let Some(client) = first_anchored(env, found, CLIENT_ANCHOR, any_class)? {
        names.client = named(env, &client)?;
        if let Some(builder) = builder_of(env, &client)? {
            names.builder = named(env, &builder)?;
            if let Some(interceptor) = interceptor_of(env, &builder)? {
                names.interceptor = named(env, &interceptor)?;
            }
        }
    }
    if let Some(request) = first_anchored(env, found, REQUEST_ANCHOR, any_class)? {
        names.request = named(env, &request)?;
        if let Some(url) = url_of(env, &request)? {
            names.url = named(env, &url)?;
        }
    }
    if let Some(chain) = first_anchored(env, found, CHAIN_ANCHOR, any_class)? {
        names.chain = named(env, &chain)?;
    }
    if let Some(builder) = first_anchored(env, found, RESPONSE_BUILDER_ANCHOR, any_class)? {
        names.response_builder = named(env, &builder)?;
    }
    if let Some(protocol) = first_anchored(env, found, PROTOCOL_ANCHOR, enum_class)? {
        names.protocol = named(env, &protocol)?;
    }
    Ok(())
}

fn load(env: &mut JNIEnv, name: &str) -> Result<GlobalRef> {
    let class = java::discord_class(env, name, false)?.ok_or_else(|| reflection::missing(name))?;
    env.new_global_ref(JObject::from(class))
}

fn loaded(env: &mut JNIEnv, names: &Names) -> Result<Classes> {
    Ok(Classes {
        client: load(env, &names.client)?,
        builder: load(env, &names.builder)?,
        interceptor: load(env, &names.interceptor)?,
        chain: load(env, &names.chain)?,
        request: load(env, &names.request)?,
        url: load(env, &names.url)?,
        response_builder: load(env, &names.response_builder)?,
        response_body: load(env, &names.response_body)?,
        protocol: load(env, &names.protocol)?,
        okio: load(env, &names.okio)?,
        okio_source: load(env, &names.okio_source)?,
        okio_package: reflection::package_of(&names.okio).to_owned(),
    })
}

pub fn resolve(env: &mut JNIEnv, source_dir: &str, data_dir: &str) -> Result<()> {
    let mut names = Names::default();
    let found = anchored(source_dir, data_dir);
    let refined = refine(env, &mut names, &found);
    java::log_failure(env, "scan Discord's classes", refined);
    log(&format!(
        "Found Phoenix's OkHttp classes: client {}, builder {}, interceptor {}, request {}, url {}, chain {}, response builder {}, protocol {}",
        names.client,
        names.builder,
        names.interceptor,
        names.request,
        names.url,
        names.chain,
        names.response_builder,
        names.protocol
    ));
    let classes = loaded(env, &names)?;
    let _ = CLASSES.set(classes);
    Ok(())
}
