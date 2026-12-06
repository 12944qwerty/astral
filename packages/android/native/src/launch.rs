pub mod activities;
pub mod environment_facts;
pub mod exit_diagnostics;
pub mod facts;
pub mod startup;
pub mod tombstone;

use std::sync::{Arc, OnceLock};

use astral_core::app::state::Platform;
use astral_core::app::{self, Launch};
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JClass, JObject, JObjectArray};
use serde_json::{Value, json};

use crate::runtime::bridge::{self, JniBridge};
use crate::{
    assets::font_packs, assets::resource_images, assets::web_scripts, host::web_auth,
    interface::composer, interface::cutout_overlay, interface::documents,
    interface::navigation_back, interface::picture_in_picture, interface::tooltips,
    network::cronet_hooks, network::gateway_session, network::host_names, network::okhttp,
    phoenix::classes, phoenix::guest_host, phoenix::property_table, runtime::java,
};

const DISCORD_PACKAGE: &str = "com.discord";
const APPLICATION_INFO: &str = "()Landroid/content/pm/ApplicationInfo;";

static HOST_BRIDGE: OnceLock<Arc<JniBridge>> = OnceLock::new();

struct Application {
    data_directory: String,
    source_directory: String,
    split_sources: Vec<String>,
    native_directory: String,
    package_name: String,
}

fn string_field(env: &mut JNIEnv, object: &JObject, name: &str) -> Result<String> {
    let value = env.get_field(object, name, "Ljava/lang/String;")?.l()?;
    java::text(env, &value)
}

fn strings_field(env: &mut JNIEnv, object: &JObject, name: &str) -> Result<Vec<String>> {
    let value = env.get_field(object, name, "[Ljava/lang/String;")?.l()?;
    strings(env, &JObjectArray::from(value))
}

fn strings(env: &mut JNIEnv, array: &JObjectArray) -> Result<Vec<String>> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    let length = env.get_array_length(array)?;
    let mut values = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
    for index in 0..length {
        let element = env.get_object_array_element(array, index)?;
        values.push(java::text(env, &element)?);
        env.delete_local_ref(element)?;
    }
    Ok(values)
}

impl Application {
    fn read(env: &mut JNIEnv, info: &JObject) -> Result<Self> {
        Ok(Self {
            data_directory: string_field(env, info, "dataDir")?,
            source_directory: string_field(env, info, "sourceDir")?,
            split_sources: strings_field(env, info, "splitSourceDirs")?,
            native_directory: string_field(env, info, "nativeLibraryDir")?,
            package_name: string_field(env, info, "packageName")?,
        })
    }

    fn apks(&self) -> Vec<String> {
        std::iter::once(self.source_directory.clone())
            .chain(self.split_sources.iter().cloned())
            .collect()
    }
}

fn build_text(env: &mut JNIEnv, class: &str, name: &str) -> String {
    java::attempt(env, |env| {
        let value = env
            .get_static_field(class, name, "Ljava/lang/String;")?
            .l()?;
        java::text(env, &value)
    })
    .unwrap_or_default()
}

fn first_abi(env: &mut JNIEnv) -> String {
    java::attempt(env, |env| {
        let value = env
            .get_static_field("android/os/Build", "SUPPORTED_ABIS", "[Ljava/lang/String;")?
            .l()?;
        strings(env, &JObjectArray::from(value))
    })
    .and_then(|abis| abis.into_iter().next())
    .unwrap_or_default()
}

fn language_tag(env: &mut JNIEnv, locale: &JObject) -> Result<String> {
    let tag = env
        .call_method(locale, "toLanguageTag", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &tag)
}

fn default_locale(env: &mut JNIEnv) -> String {
    java::attempt(env, |env| {
        let locale = env
            .call_static_method(
                "java/util/Locale",
                "getDefault",
                "()Ljava/util/Locale;",
                &[],
            )?
            .l()?;
        language_tag(env, &locale)
    })
    .unwrap_or_default()
}

fn languages(env: &mut JNIEnv) -> Vec<String> {
    java::attempt(env, |env| {
        let list = env
            .call_static_method(
                "android/os/LocaleList",
                "getDefault",
                "()Landroid/os/LocaleList;",
                &[],
            )?
            .l()?;
        let size = env.call_method(&list, "size", "()I", &[])?.i()?;
        let mut tags = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        for index in 0..size {
            let locale = env
                .call_method(
                    &list,
                    "get",
                    "(I)Ljava/util/Locale;",
                    &[jni::objects::JValue::Int(index)],
                )?
                .l()?;
            tags.push(language_tag(env, &locale)?);
            env.delete_local_ref(locale)?;
        }
        Ok(tags)
    })
    .unwrap_or_default()
}

fn environment(env: &mut JNIEnv) -> Value {
    let manufacturer = build_text(env, "android/os/Build", "MANUFACTURER");
    let model = build_text(env, "android/os/Build", "MODEL");
    let release = build_text(env, "android/os/Build$VERSION", "RELEASE");
    let sdk = java::attempt(env, java::sdk_level).unwrap_or_default();
    let abi = first_abi(env);
    json!({
        "schema": 2,
        "platform": "android",
        "install_mode": "injected",
        "device": format!("{manufacturer} {model}").trim(),
        "system": format!("Android {release} (API {sdk})"),
        "os_build": build_text(env, "android/os/Build", "ID"),
        "architecture": abi,
        "abi": abi,
        "locale": default_locale(env),
    })
}

fn discord_version(env: &mut JNIEnv) -> String {
    java::attempt(env, |env| {
        let thread = env
            .call_static_method(
                "android/app/ActivityThread",
                "currentActivityThread",
                "()Landroid/app/ActivityThread;",
                &[],
            )?
            .l()?;
        let context = env
            .call_method(
                &thread,
                "getSystemContext",
                "()Landroid/app/ContextImpl;",
                &[],
            )?
            .l()?;
        let manager = env
            .call_method(
                &context,
                "getPackageManager",
                "()Landroid/content/pm/PackageManager;",
                &[],
            )?
            .l()?;
        let package = env.new_string(DISCORD_PACKAGE)?;
        let info = env
            .call_method(
                &manager,
                "getPackageInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
                &[(&package).into(), jni::objects::JValue::Int(0)],
            )?
            .l()?;
        let name = string_field(env, &info, "versionName")?;
        let code = env
            .call_method(&info, "getLongVersionCode", "()J", &[])?
            .j()?;
        Ok(format!("{name} · {code}"))
    })
    .unwrap_or_default()
}

fn attach_bridge(env: &JNIEnv) {
    let Ok(vm) = env.get_java_vm() else { return };
    let bridge = Arc::new(JniBridge::new(vm));
    let _ = HOST_BRIDGE.set(Arc::clone(&bridge));
    astral_core::wire::host_send::astral_host_calls_set_invoker(Some(invoke_host));
    app::set_bridge(bridge);
}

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

fn property_names(env: &mut JNIEnv, application: &Application) -> Vec<String> {
    match property_table::names(
        env,
        &application.data_directory,
        &application.source_directory,
    ) {
        Ok(Some(names)) => names,
        Ok(None) => {
            bridge::log(
                "Phoenix's property table was not found; astral uses its built-in property ids",
            );
            Vec::new()
        }
        Err(error) => {
            let described = java::describe_failure(env, &error);
            bridge::log(&format!(
                "Failed to read Phoenix's property table: {described}"
            ));
            Vec::new()
        }
    }
}

fn initialize(
    env: &mut JNIEnv,
    application: &Application,
    names: &[String],
    resources: String,
) -> usize {
    let launch = Launch {
        platform: Platform::Android,
        version: env!("ASTRAL_VERSION").to_owned(),
        commit: env!("ASTRAL_COMMIT").to_owned(),
        property_names: names.to_vec(),
        state_directory: format!("{}/files/astral", application.data_directory),
        discord_directory: format!("{}/files", application.data_directory),
        resource_directory: resources,
        languages: languages(env),
        discord_version: discord_version(env),
        environment: environment(env),
    };
    app::initialize_in_background(launch)
}

fn install_startup_hooks(env: &mut JNIEnv, data_directory: &str, names: &[String]) {
    let crashes = startup::record_java_crashes(env, data_directory);
    java::log_failure(env, "record Java crashes", crashes);
    guest_host::set_capturing(startup::configure_capture(data_directory, names));
    let guest = startup::watch_guest_source(env);
    java::log_failure(env, "watch where Phoenix loads its app code", guest);
    let safe_start = startup::watch_safe_start(env);
    java::log_failure(env, "watch for safe start", safe_start);
    let links = startup::route_incoming_links(env);
    java::log_failure(env, "route incoming astral links", links);
    let followed = activities::install(env);
    java::log_failure(env, "follow Discord's activities", followed);
    let back = navigation_back::install(env);
    java::log_failure(env, "route system back", back);
    let pip = picture_in_picture::install(env);
    java::log_failure(env, "install picture in picture", pip);
    let touches = tooltips::watch_touches(env);
    java::log_failure(env, "watch touches for tooltips", touches);
    let fonts = font_packs::install(env);
    java::log_failure(env, "install font packs", fonts);
    let web = web_scripts::install(env);
    java::log_failure(env, "install web scripts", web);
}

fn install_guest_host(env: &mut JNIEnv) {
    let host = guest_host::install(env);
    java::log_failure(env, "hook Phoenix's GuestHost", host);
    let documents = documents::install(env);
    java::log_failure(env, "hook Phoenix's document results", documents);
    let sign_in = web_auth::install(env);
    java::log_failure(env, "follow destroyed sign-in activities", sign_in);
    let composer = composer::install(env);
    java::log_failure(env, "hook Phoenix's message composer", composer);
}

fn install_network(env: &mut JNIEnv, application: &Application) {
    let resolved = classes::resolve(
        env,
        &application.source_directory,
        &application.data_directory,
    );
    java::log_failure(env, "find Phoenix's OkHttp classes", resolved);
    let cronet = cronet_hooks::install(env);
    java::log_failure(env, "hook Cronet for telemetry", cronet);
    let okhttp = okhttp::install(env);
    java::log_failure(env, "hook Phoenix's OkHttp client", okhttp);
    let sockets = gateway_session::install(env);
    java::log_failure(env, "hook Phoenix's WebSockets", sockets);
}

fn resolve_host_names(env: &JNIEnv, application: &Application) {
    let Ok(vm) = env.get_java_vm() else { return };
    host_names::resolve_in_background(
        vm,
        application.data_directory.clone(),
        application.source_directory.clone(),
    );
}

fn read_param<'local>(
    env: &mut JNIEnv<'local>,
    module: &JObject,
    param: &JObject,
) -> Result<(Application, String, JObject<'local>)> {
    let info = env
        .call_method(param, "getApplicationInfo", APPLICATION_INFO, &[])?
        .l()?;
    let module_info = env
        .call_method(module, "getModuleApplicationInfo", APPLICATION_INFO, &[])?
        .l()?;
    let loader = env
        .call_method(param, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    Ok((
        Application::read(env, &info)?,
        string_field(env, &module_info, "sourceDir")?,
        loader,
    ))
}

pub fn start(
    env: &mut JNIEnv,
    module: &JObject,
    param: &JObject,
    handler: &JClass,
) -> std::result::Result<(), String> {
    let (application, module_apk, loader) =
        read_param(env, module, param).map_err(|error| java::describe_failure(env, &error))?;
    java::prepare(env, module, &loader, handler)
        .map_err(|error| java::describe_failure(env, &error))?;
    if let Err(error) = startup::keep_phoenix(&application.data_directory) {
        bridge::log(&format!(
            "Failed to keep Phoenix as Discord's client: {error}"
        ));
    }
    if let Err(error) =
        startup::open_phoenix_access(env, &application.native_directory, &application.apks())
    {
        bridge::log(&format!("Failed to prepare Phoenix access: {error}"));
    }
    let names = property_names(env, &application);
    let resources = startup::extract_resources(&module_apk, &application.data_directory)
        .map_err(|error| format!("Failed to extract astral's resources: {error}"))?;
    cutout_overlay::set_logo(&resources);
    attach_bridge(env);
    initialize(env, &application, &names, resources);
    let images = resource_images::install(
        env,
        &application.source_directory,
        &application.package_name,
    );
    java::log_failure(env, "install astral's images", images);
    install_startup_hooks(env, &application.data_directory, &names);
    install_guest_host(env);
    resolve_host_names(env, &application);
    install_network(env, &application);
    Ok(())
}
