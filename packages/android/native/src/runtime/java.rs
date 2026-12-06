use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::JNIEnv;
use jni::errors::{Error, Result};
use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jint, jlong};

const OBJECT: &str = "java/lang/Object";
const INVOKE: &str = "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;";

pub type Callback = dyn for<'local> Fn(&mut JNIEnv<'local>, &Invocation<'local>) -> Result<JObject<'local>>
    + Send
    + Sync;

pub struct Invocation<'local> {
    pub proxy: JObject<'local>,
    pub method: String,
    pub arguments: JObjectArray<'local>,
}

struct Context {
    module: GlobalRef,
    loader: GlobalRef,
    handler: GlobalRef,
}

struct Xposed {
    hook: GlobalRef,
    set_exception_mode: GlobalRef,
    protective: GlobalRef,
    passthrough: GlobalRef,
    intercept: GlobalRef,
    hooker: GlobalRef,
}

static CONTEXT: OnceLock<Context> = OnceLock::new();
static XPOSED: OnceLock<Xposed> = OnceLock::new();
static HANDLERS: Mutex<Option<HashMap<jlong, Arc<Callback>>>> = Mutex::new(None);
static NEXT_HANDLER: AtomicI64 = AtomicI64::new(1);

pub fn prepare(
    env: &mut JNIEnv,
    module: &JObject,
    loader: &JObject,
    handler: &JClass,
) -> Result<()> {
    let context = Context {
        module: env.new_global_ref(module)?,
        loader: env.new_global_ref(loader)?,
        handler: env.new_global_ref(handler)?,
    };
    let _ = CONTEXT.set(context);
    Ok(())
}

fn context() -> Result<&'static Context> {
    CONTEXT
        .get()
        .ok_or(Error::NullPtr("astral's Java context is not prepared"))
}

pub fn module<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    env.new_local_ref(context()?.module.as_obj())
}

pub fn class_in<'local>(
    env: &mut JNIEnv<'local>,
    loader: &JObject,
    name: &str,
    initialize: bool,
) -> Result<JClass<'local>> {
    let name = env.new_string(name)?;
    let found = env
        .call_static_method(
            "java/lang/Class",
            "forName",
            "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
            &[
                JValue::Object(&name),
                JValue::Bool(u8::from(initialize)),
                JValue::Object(loader),
            ],
        )?
        .l()?;
    Ok(JClass::from(found))
}

pub fn first_discord_class<'local>(
    env: &mut JNIEnv<'local>,
    names: &[&str],
    initialize: bool,
) -> Result<JClass<'local>> {
    let loader = env.new_local_ref(context()?.loader.as_obj())?;
    for name in names {
        match class_in(env, &loader, name, initialize) {
            Ok(found) => return Ok(found),
            Err(Error::JavaException) => env.exception_clear()?,
            Err(other) => return Err(other),
        }
    }
    Err(Error::NullPtr("none of the Discord classes was found"))
}

pub fn text(env: &mut JNIEnv, value: &JObject) -> Result<String> {
    if value.is_null() {
        return Ok(String::new());
    }
    let value: &JString = value.into();
    Ok(env.get_string(value)?.into())
}

pub fn string<'local>(env: &mut JNIEnv<'local>, value: &str) -> Result<JObject<'local>> {
    Ok(env.new_string(value)?.into())
}

pub fn boxed_bool<'local>(env: &mut JNIEnv<'local>, value: bool) -> Result<JObject<'local>> {
    env.call_static_method(
        "java/lang/Boolean",
        "valueOf",
        "(Z)Ljava/lang/Boolean;",
        &[JValue::Bool(u8::from(value))],
    )?
    .l()
}

pub fn boxed_int<'local>(env: &mut JNIEnv<'local>, value: jint) -> Result<JObject<'local>> {
    env.call_static_method(
        "java/lang/Integer",
        "valueOf",
        "(I)Ljava/lang/Integer;",
        &[JValue::Int(value)],
    )?
    .l()
}

pub fn class_array<'local>(
    env: &mut JNIEnv<'local>,
    classes: &[&JClass],
) -> Result<JObjectArray<'local>> {
    let length = jint::try_from(classes.len()).unwrap_or(jint::MAX);
    let array = env.new_object_array(length, "java/lang/Class", JObject::null())?;
    for (index, class) in classes.iter().enumerate() {
        env.set_object_array_element(&array, jint::try_from(index).unwrap_or(jint::MAX), class)?;
    }
    Ok(array)
}

pub fn declared_method<'local>(
    env: &mut JNIEnv<'local>,
    class: &JClass,
    name: &str,
    parameters: &[&JClass],
) -> Result<JObject<'local>> {
    let name = env.new_string(name)?;
    let parameters = class_array(env, parameters)?;
    env.call_method(
        class,
        "getDeclaredMethod",
        "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
        &[JValue::Object(&name), JValue::Object(&parameters)],
    )?
    .l()
}

pub fn declared_methods_named<'local>(
    env: &mut JNIEnv<'local>,
    class: &JClass,
    names: &[&str],
) -> Result<Vec<(String, JObject<'local>)>> {
    let methods = JObjectArray::from(
        env.call_method(
            class,
            "getDeclaredMethods",
            "()[Ljava/lang/reflect/Method;",
            &[],
        )?
        .l()?,
    );
    let mut matching = Vec::new();
    for index in 0..env.get_array_length(&methods)? {
        let method = env.get_object_array_element(&methods, index)?;
        let name = env
            .call_method(&method, "getName", "()Ljava/lang/String;", &[])?
            .l()?;
        let name = text(env, &name)?;
        if names.contains(&name.as_str()) {
            matching.push((name, method));
        }
    }
    Ok(matching)
}

pub fn element<'local>(
    env: &mut JNIEnv<'local>,
    array: &JObjectArray,
    index: jint,
) -> Result<JObject<'local>> {
    if array.is_null() || index >= env.get_array_length(array)? {
        return Ok(JObject::null());
    }
    env.get_object_array_element(array, index)
}

fn register(callback: Arc<Callback>) -> jlong {
    let handle = NEXT_HANDLER.fetch_add(1, Ordering::Relaxed);
    HANDLERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(handle, callback);
    handle
}

fn handler_for(handle: jlong) -> Option<Arc<Callback>> {
    HANDLERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|handlers| handlers.get(&handle).cloned())
}

pub fn release(handle: jlong) {
    if let Some(handlers) = HANDLERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        handlers.remove(&handle);
    }
}

pub fn proxy<'local>(
    env: &mut JNIEnv<'local>,
    interface: &JClass,
    callback: Arc<Callback>,
) -> Result<JObject<'local>> {
    let handler_class = JClass::from(env.new_local_ref(context()?.handler.as_obj())?);
    let handle = register(callback);
    let handler = env.new_object(&handler_class, "(J)V", &[JValue::Long(handle)])?;
    let loader = env
        .call_method(
            interface,
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        )?
        .l()?;
    let interfaces = class_array(env, &[interface])?;
    env.call_static_method(
        "java/lang/reflect/Proxy",
        "newProxyInstance",
        "(Ljava/lang/ClassLoader;[Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;",
        &[JValue::Object(&loader), JValue::Object(&interfaces), JValue::Object(&handler)],
    )?
    .l()
}

fn object_method<'local>(
    env: &mut JNIEnv<'local>,
    handle: jlong,
    invocation: &Invocation<'local>,
) -> Result<Option<JObject<'local>>> {
    Ok(Some(match invocation.method.as_str() {
        "hashCode" => boxed_int(
            env,
            jint::try_from(handle % i64::from(jint::MAX)).unwrap_or(0),
        )?,
        "equals" => {
            let other = element(env, &invocation.arguments, 0)?;
            let same = env.is_same_object(&invocation.proxy, &other)?;
            boxed_bool(env, same)?
        }
        "toString" => string(env, &format!("astral proxy {handle}"))?,
        _ => return Ok(None),
    }))
}

fn throw_failure(env: &mut JNIEnv, error: &Error) {
    if !matches!(error, Error::JavaException) || !env.exception_check().unwrap_or(false) {
        let _ = env.throw_new("java/lang/RuntimeException", format!("astral: {error}"));
    }
}

pub fn invoke<'local>(
    env: &mut JNIEnv<'local>,
    handle: jlong,
    invocation: &Invocation<'local>,
) -> JObject<'local> {
    let answer = match object_method(env, handle, invocation) {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => match handler_for(handle) {
            Some(callback) => callback(env, invocation),
            None => Ok(JObject::null()),
        },
        Err(error) => Err(error),
    };
    answer.unwrap_or_else(|error| {
        throw_failure(env, &error);
        JObject::null()
    })
}

pub fn this_object<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObject<'local>> {
    env.call_method(chain, "getThisObject", "()Ljava/lang/Object;", &[])?
        .l()
}

pub fn argument<'local>(
    env: &mut JNIEnv<'local>,
    chain: &JObject,
    index: jint,
) -> Result<JObject<'local>> {
    env.call_method(
        chain,
        "getArg",
        "(I)Ljava/lang/Object;",
        &[JValue::Int(index)],
    )?
    .l()
}

pub fn proceed<'local>(env: &mut JNIEnv<'local>, chain: &JObject) -> Result<JObject<'local>> {
    env.call_method(chain, "proceed", "()Ljava/lang/Object;", &[])?
        .l()
}

pub fn public_method<'local>(
    env: &mut JNIEnv<'local>,
    class: &JObject,
    name: &str,
) -> Result<JObject<'local>> {
    let methods = JObjectArray::from(
        env.call_method(class, "getMethods", "()[Ljava/lang/reflect/Method;", &[])?
            .l()?,
    );
    for index in 0..env.get_array_length(&methods)? {
        let method = env.get_object_array_element(&methods, index)?;
        let found = env
            .call_method(&method, "getName", "()Ljava/lang/String;", &[])?
            .l()?;
        if text(env, &found)? == name {
            return Ok(method);
        }
    }
    Err(Error::MethodNotFound {
        name: name.to_owned(),
        sig: String::from("(reflected)"),
    })
}

fn first_parameter<'local>(env: &mut JNIEnv<'local>, method: &JObject) -> Result<JObject<'local>> {
    let types = JObjectArray::from(
        env.call_method(method, "getParameterTypes", "()[Ljava/lang/Class;", &[])?
            .l()?,
    );
    env.get_object_array_element(&types, 0)
}

fn exception_mode<'local>(
    env: &mut JNIEnv<'local>,
    mode: &JObject,
    name: &str,
) -> Result<JObject<'local>> {
    let name = env.new_string(name)?;
    env.call_static_method(
        "java/lang/Enum",
        "valueOf",
        "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
        &[JValue::Object(mode), JValue::Object(&name)],
    )?
    .l()
}

fn reflect_xposed(env: &mut JNIEnv) -> Result<Xposed> {
    let module = module(env)?;
    let module_class = env
        .call_method(&module, "getClass", "()Ljava/lang/Class;", &[])?
        .l()?;
    let hook = public_method(env, &module_class, "hook")?;
    let builder = env
        .call_method(&hook, "getReturnType", "()Ljava/lang/Class;", &[])?
        .l()?;
    let set_exception_mode = public_method(env, &builder, "setExceptionMode")?;
    let mode = first_parameter(env, &set_exception_mode)?;
    let protective = exception_mode(env, &mode, "PROTECTIVE")?;
    let passthrough = exception_mode(env, &mode, "PASSTHROUGH")?;
    let intercept = public_method(env, &builder, "intercept")?;
    let hooker = first_parameter(env, &intercept)?;
    Ok(Xposed {
        hook: env.new_global_ref(hook)?,
        set_exception_mode: env.new_global_ref(set_exception_mode)?,
        protective: env.new_global_ref(protective)?,
        passthrough: env.new_global_ref(passthrough)?,
        intercept: env.new_global_ref(intercept)?,
        hooker: env.new_global_ref(hooker)?,
    })
}

fn xposed(env: &mut JNIEnv) -> Result<&'static Xposed> {
    if let Some(xposed) = XPOSED.get() {
        return Ok(xposed);
    }
    let reflected = reflect_xposed(env)?;
    Ok(XPOSED.get_or_init(|| reflected))
}

fn reflective_call<'local>(
    env: &mut JNIEnv<'local>,
    method: &JObject,
    target: &JObject,
    arguments: &[&JObject],
) -> Result<JObject<'local>> {
    let length = jint::try_from(arguments.len()).unwrap_or(jint::MAX);
    let array = env.new_object_array(length, OBJECT, JObject::null())?;
    for (index, argument) in arguments.iter().enumerate() {
        env.set_object_array_element(&array, jint::try_from(index).unwrap_or(jint::MAX), argument)?;
    }
    env.call_method(
        method,
        "invoke",
        INVOKE,
        &[JValue::Object(target), JValue::Object(&array)],
    )?
    .l()
}

pub fn hook<F>(env: &mut JNIEnv, executable: &JObject, interceptor: F) -> Result<()>
where
    F: for<'local> Fn(&mut JNIEnv<'local>, &JObject<'local>) -> Result<JObject<'local>>
        + Send
        + Sync
        + 'static,
{
    hook_in_mode(env, executable, false, interceptor)
}

pub fn hook_passthrough<F>(env: &mut JNIEnv, executable: &JObject, interceptor: F) -> Result<()>
where
    F: for<'local> Fn(&mut JNIEnv<'local>, &JObject<'local>) -> Result<JObject<'local>>
        + Send
        + Sync
        + 'static,
{
    hook_in_mode(env, executable, true, interceptor)
}

fn hook_in_mode<F>(
    env: &mut JNIEnv,
    executable: &JObject,
    passthrough: bool,
    interceptor: F,
) -> Result<()>
where
    F: for<'local> Fn(&mut JNIEnv<'local>, &JObject<'local>) -> Result<JObject<'local>>
        + Send
        + Sync
        + 'static,
{
    let xposed = xposed(env)?;
    let module = module(env)?;
    let mode = if passthrough {
        xposed.passthrough.as_obj()
    } else {
        xposed.protective.as_obj()
    };
    let builder = reflective_call(env, xposed.hook.as_obj(), &module, &[executable])?;
    let builder = reflective_call(env, xposed.set_exception_mode.as_obj(), &builder, &[mode])?;
    let hooker_class = JClass::from(env.new_local_ref(xposed.hooker.as_obj())?);
    let callback: Arc<Callback> = Arc::new(move |env, invocation| {
        let chain = element(env, &invocation.arguments, 0)?;
        interceptor(env, &chain)
    });
    let hooker = proxy(env, &hooker_class, callback)?;
    reflective_call(env, xposed.intercept.as_obj(), &builder, &[&hooker])?;
    Ok(())
}

pub fn describe_failure(env: &mut JNIEnv, error: &Error) -> String {
    if matches!(error, Error::JavaException) && env.exception_check().unwrap_or(false) {
        let thrown = env.exception_occurred();
        let _ = env.exception_clear();
        if let Ok(thrown) = thrown {
            let described = env
                .call_method(&thrown, "toString", "()Ljava/lang/String;", &[])
                .and_then(|value| value.l())
                .and_then(|value| text(env, &value));
            if let Ok(described) = described {
                return described;
            }
        }
    }
    error.to_string()
}

static FRAMEWORK_CLASSES: Mutex<Option<HashMap<&'static str, GlobalRef>>> = Mutex::new(None);
static MAIN_HANDLER: OnceLock<GlobalRef> = OnceLock::new();

pub fn framework_class<'local>(
    env: &mut JNIEnv<'local>,
    name: &'static str,
) -> Result<JClass<'local>> {
    let cached = FRAMEWORK_CLASSES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|classes| classes.get(name).cloned());
    let global = match cached {
        Some(global) => global,
        None => {
            let found = env.find_class(name)?;
            let global = env.new_global_ref(found)?;
            FRAMEWORK_CLASSES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_or_insert_with(HashMap::new)
                .insert(name, global.clone());
            global
        }
    };
    Ok(JClass::from(env.new_local_ref(global.as_obj())?))
}

pub fn runnable<'local, F>(env: &mut JNIEnv<'local>, work: F) -> Result<JObject<'local>>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<()> + Send + 'static,
{
    let pending = Mutex::new(Some(work));
    let interface = framework_class(env, "java/lang/Runnable")?;
    proxy(
        env,
        &interface,
        Arc::new(move |env, _| {
            let work = pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(work) = work {
                work(env)?;
            }
            Ok(JObject::null())
        }),
    )
}

fn main_handler<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    if let Some(handler) = MAIN_HANDLER.get() {
        return env.new_local_ref(handler.as_obj());
    }
    let looper = env
        .call_static_method(
            "android/os/Looper",
            "getMainLooper",
            "()Landroid/os/Looper;",
            &[],
        )?
        .l()?;
    let handler = env.new_object(
        "android/os/Handler",
        "(Landroid/os/Looper;)V",
        &[JValue::Object(&looper)],
    )?;
    let global = env.new_global_ref(&handler)?;
    let _ = MAIN_HANDLER.set(global);
    Ok(handler)
}

pub fn on_main_after<F>(env: &mut JNIEnv, delay_ms: jlong, work: F) -> Result<()>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<()> + Send + 'static,
{
    let handler = main_handler(env)?;
    let task = runnable(env, move |env| {
        let outcome = work(env);
        if let Err(error) = &outcome {
            let described = describe_failure(env, error);
            crate::runtime::bridge::log(&format!(
                "Failed to run work on the main thread: {described}"
            ));
        }
        Ok(())
    })?;
    env.call_method(
        &handler,
        "postDelayed",
        "(Ljava/lang/Runnable;J)Z",
        &[JValue::Object(&task), JValue::Long(delay_ms)],
    )?;
    Ok(())
}

pub fn on_main<F>(env: &mut JNIEnv, work: F) -> Result<()>
where
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<()> + Send + 'static,
{
    on_main_after(env, 0, work)
}

pub fn log_failure(env: &mut JNIEnv, operation: &str, outcome: Result<()>) {
    if let Err(error) = outcome {
        let described = describe_failure(env, &error);
        crate::runtime::bridge::log(&format!("Failed to {operation}: {described}"));
    }
}

const STATIC: jint = 0x8;
const ABSTRACT: jint = 0x400;

pub struct StaticField<'local> {
    pub field: JObject<'local>,
    pub kind: JObject<'local>,
    pub name: String,
}

pub fn discord_class<'local>(
    env: &mut JNIEnv<'local>,
    name: &str,
    initialize: bool,
) -> Result<Option<JClass<'local>>> {
    let loader = env.new_local_ref(context()?.loader.as_obj())?;
    match class_in(env, &loader, name, initialize) {
        Ok(found) => Ok(Some(found)),
        Err(Error::JavaException) => {
            env.exception_clear()?;
            Ok(None)
        }
        Err(other) => Err(other),
    }
}

pub fn is_abstract(env: &mut JNIEnv, class: &JClass) -> Result<bool> {
    let modifiers = env.call_method(class, "getModifiers", "()I", &[])?.i()?;
    Ok(modifiers & ABSTRACT != 0)
}

pub fn static_fields<'local>(
    env: &mut JNIEnv<'local>,
    class: &JClass,
) -> Result<Vec<StaticField<'local>>> {
    let fields = match env.call_method(
        class,
        "getDeclaredFields",
        "()[Ljava/lang/reflect/Field;",
        &[],
    ) {
        Ok(fields) => JObjectArray::from(fields.l()?),
        Err(Error::JavaException) => {
            env.exception_clear()?;
            return Ok(Vec::new());
        }
        Err(other) => return Err(other),
    };
    let mut found = Vec::new();
    for index in 0..env.get_array_length(&fields)? {
        let field = env.get_object_array_element(&fields, index)?;
        if env.call_method(&field, "getModifiers", "()I", &[])?.i()? & STATIC == 0 {
            continue;
        }
        let kind = env
            .call_method(&field, "getType", "()Ljava/lang/Class;", &[])?
            .l()?;
        let name = env
            .call_method(&field, "getName", "()Ljava/lang/String;", &[])?
            .l()?;
        let name = text(env, &name)?;
        found.push(StaticField { field, kind, name });
    }
    Ok(found)
}

pub fn static_texts(env: &mut JNIEnv, field: &JObject) -> Result<Option<Vec<String>>> {
    env.call_method(field, "setAccessible", "(Z)V", &[JValue::Bool(1)])?;
    let value = match env.call_method(
        field,
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[JValue::Object(&JObject::null())],
    ) {
        Ok(value) => value.l()?,
        Err(Error::JavaException) => {
            env.exception_clear()?;
            return Ok(None);
        }
        Err(other) => return Err(other),
    };
    if value.is_null() || !env.is_instance_of(&value, "[Ljava/lang/String;")? {
        return Ok(None);
    }
    let array = JObjectArray::from(value);
    let length = env.get_array_length(&array)?;
    let mut texts = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
    for index in 0..length {
        let element = env.get_object_array_element(&array, index)?;
        texts.push(text(env, &element)?);
        env.delete_local_ref(element)?;
    }
    Ok(Some(texts))
}

pub fn sdk_level(env: &mut JNIEnv) -> Result<jint> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
        .i()
}

pub fn class_name(env: &mut JNIEnv, object: &JObject) -> Result<String> {
    let class = env.get_object_class(object)?;
    let name = env
        .call_method(&class, "getName", "()Ljava/lang/String;", &[])?
        .l()?;
    text(env, &name)
}

pub struct WeakSlot(Mutex<Option<jni::objects::WeakRef>>);

impl WeakSlot {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn get<'local>(&self, env: &mut JNIEnv<'local>) -> Result<Option<JObject<'local>>> {
        let weak = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        match weak {
            Some(weak) => weak.upgrade_local(env),
            None => Ok(None),
        }
    }

    pub fn set(&self, env: &mut JNIEnv, object: Option<&JObject>) -> Result<()> {
        let weak = match object {
            Some(object) => env.new_weak_ref(object)?,
            None => None,
        };
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = weak;
        Ok(())
    }

    pub fn holds(&self, env: &mut JNIEnv, object: &JObject) -> Result<bool> {
        match self.get(env)? {
            Some(held) => env.is_same_object(&held, object),
            None => Ok(false),
        }
    }
}

pub fn is_main_thread(env: &mut JNIEnv) -> Result<bool> {
    let current = env
        .call_static_method(
            "android/os/Looper",
            "myLooper",
            "()Landroid/os/Looper;",
            &[],
        )?
        .l()?;
    let main = env
        .call_static_method(
            "android/os/Looper",
            "getMainLooper",
            "()Landroid/os/Looper;",
            &[],
        )?
        .l()?;
    env.is_same_object(&current, &main)
}

pub fn on_main_sync<T, F>(
    env: &mut JNIEnv,
    timeout: std::time::Duration,
    work: F,
) -> Result<Option<T>>
where
    T: Send + 'static,
    F: for<'any> FnOnce(&mut JNIEnv<'any>) -> Result<T> + Send + 'static,
{
    if is_main_thread(env)? {
        return work(env).map(Some);
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    on_main(env, move |env| {
        let outcome = work(env);
        let failed = outcome
            .as_ref()
            .err()
            .map(|error| describe_failure(env, error));
        let _ = sender.send(outcome.ok());
        match failed {
            Some(described) => {
                crate::runtime::bridge::log(&format!(
                    "Failed to run work on the main thread: {described}"
                ));
                Ok(())
            }
            None => Ok(()),
        }
    })?;
    Ok(receiver.recv_timeout(timeout).ok().flatten())
}

pub fn attempt<'local, T>(
    env: &mut JNIEnv<'local>,
    work: impl FnOnce(&mut JNIEnv<'local>) -> Result<T>,
) -> Option<T> {
    match work(env) {
        Ok(value) => Some(value),
        Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            None
        }
    }
}

pub fn module_class<'local>(env: &mut JNIEnv<'local>, name: &str) -> Result<JClass<'local>> {
    let handler = env.new_local_ref(context()?.handler.as_obj())?;
    let loader = env
        .call_method(&handler, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    class_in(env, &loader, name, true)
}

pub fn shim<'local>(
    env: &mut JNIEnv<'local>,
    class_name: &str,
    callback: Arc<Callback>,
) -> Result<JObject<'local>> {
    let class = module_class(env, class_name)?;
    let handle = register(callback);
    env.new_object(&class, "(J)V", &[JValue::Long(handle)])
}
