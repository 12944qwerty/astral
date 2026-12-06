use workspace_hack as _;

mod assets;
mod host;
mod interface;
mod launch;
mod network;
mod phoenix;
mod runtime;

use self::runtime::{bridge, java};

use jni::JNIEnv;
use jni::JavaVM;
use jni::objects::{JClass, JObject, JObjectArray, JString};
use jni::sys::{JNI_VERSION_1_6, jint, jlong, jobject};

#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(_: JavaVM, _: *mut core::ffi::c_void) -> jint {
    JNI_VERSION_1_6
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_start<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    module: JObject<'local>,
    param: JObject<'local>,
    handler: JClass<'local>,
) {
    if let Err(error) = launch::start(&mut env, &module, &param, &handler) {
        bridge::log(&format!("Failed to start astral: {error}"));
    }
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
pub extern "system" fn Java_app_astral_android_Native_invokeNamed<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    handle: jlong,
    receiver: JObject<'local>,
    method: JString<'local>,
    arguments: JObject<'local>,
) -> jobject {
    let method = java::text(&mut env, &method).unwrap_or_default();
    let invocation = java::Invocation {
        proxy: receiver,
        method,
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
