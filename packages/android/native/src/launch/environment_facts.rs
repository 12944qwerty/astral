use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use serde_json::{Value, json};

use crate::runtime::java;

const CHROME_OS_FEATURE: &str = "org.chromium.arc";
const PLAY_GAMES_PC_FEATURE: &str = "com.google.android.play.feature.HPE_EXPERIENCE";
const HINGE_FEATURE: &str = "android.hardware.sensor.hinge_angle";
const UNFOLDED_WIDTH_DP: i32 = 600;
const FONT_WEIGHT_ADJUSTMENT: &str = "font_weight_adjustment";
const HARMONY_BUILD_CLASS: &str = "com.huawei.system.BuildEx";
const HARMONY_BRAND: &str = "harmony";
const UI_MODE_TYPE_TELEVISION: i32 = 4;
const UI_MODE_TYPE_CAR: i32 = 3;
const UI_MODE_TYPE_WATCH: i32 = 6;
const LAYOUT_DIRECTION_RTL: i32 = 1;
const STANDARD_DATA_PREFIXES: [&str; 4] = [
    "/data/user/",
    "/data/data/",
    "/data/user_de/",
    "/mnt/expand/",
];

fn application<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>> {
    env.call_static_method(
        "android/app/ActivityThread",
        "currentApplication",
        "()Landroid/app/Application;",
        &[],
    )?
    .l()
}

fn service<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    class: &'static str,
) -> Result<JObject<'local>> {
    let class = java::framework_class(env, class)?;
    env.call_method(
        context,
        "getSystemService",
        "(Ljava/lang/Class;)Ljava/lang/Object;",
        &[JValue::Object(&class)],
    )?
    .l()
}

fn string_field(env: &mut JNIEnv, object: &JObject, name: &str) -> Result<String> {
    let value = env.get_field(object, name, "Ljava/lang/String;")?.l()?;
    java::text(env, &value)
}

fn package_manager<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<JObject<'local>> {
    env.call_method(
        context,
        "getPackageManager",
        "()Landroid/content/pm/PackageManager;",
        &[],
    )?
    .l()
}

fn has_feature(env: &mut JNIEnv, packages: &JObject, feature: &str) -> Result<bool> {
    let feature = env.new_string(feature)?;
    env.call_method(
        packages,
        "hasSystemFeature",
        "(Ljava/lang/String;)Z",
        &[JValue::Object(&feature)],
    )?
    .z()
}

fn application_info<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>> {
    env.call_method(
        context,
        "getApplicationInfo",
        "()Landroid/content/pm/ApplicationInfo;",
        &[],
    )?
    .l()
}

fn package_name(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let name = env
        .call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()?;
    java::text(env, &name)
}

fn split_names(env: &mut JNIEnv, info: &JObject) -> Result<Vec<String>> {
    let names = env
        .get_field(info, "splitNames", "[Ljava/lang/String;")?
        .l()?;
    if names.is_null() {
        return Ok(Vec::new());
    }
    let names = jni::objects::JObjectArray::from(names);
    let mut texts = Vec::new();
    for index in 0..env.get_array_length(&names)? {
        let name = env.get_object_array_element(&names, index)?;
        texts.push(java::text(env, &name)?);
    }
    Ok(texts)
}

fn configuration<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<JObject<'local>> {
    let resources = env
        .call_method(
            context,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    env.call_method(
        &resources,
        "getConfiguration",
        "()Landroid/content/res/Configuration;",
        &[],
    )?
    .l()
}

fn fold_state(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let packages = package_manager(env, context)?;
    if !has_feature(env, &packages, HINGE_FEATURE)? {
        return Ok(String::new());
    }
    let configuration = configuration(env, context)?;
    let width = env
        .get_field(&configuration, "smallestScreenWidthDp", "I")?
        .i()?;
    Ok(if width >= UNFOLDED_WIDTH_DP {
        "foldable, unfolded"
    } else {
        "foldable, folded"
    }
    .to_owned())
}

fn form_factor(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let modes = service(env, context, "android/app/UiModeManager")?;
    let kind = if modes.is_null() {
        0
    } else {
        env.call_method(&modes, "getCurrentModeType", "()I", &[])?
            .i()?
    };
    Ok(match kind {
        UI_MODE_TYPE_TELEVISION => "Android TV".to_owned(),
        UI_MODE_TYPE_WATCH => "Wear OS".to_owned(),
        UI_MODE_TYPE_CAR => "Android Automotive".to_owned(),
        _ => fold_state(env, context)?,
    })
}

fn is_harmony(env: &mut JNIEnv) -> Result<bool> {
    let class = env.find_class(HARMONY_BUILD_CLASS)?;
    let brand = env
        .call_static_method(&class, "getOsBrand", "()Ljava/lang/String;", &[])?
        .l()?;
    Ok(java::text(env, &brand)? == HARMONY_BRAND)
}

fn refresh_rate(env: &mut JNIEnv, context: &JObject) -> Result<i32> {
    let windows = service(env, context, "android/view/WindowManager")?;
    let display = env
        .call_method(
            &windows,
            "getDefaultDisplay",
            "()Landroid/view/Display;",
            &[],
        )?
        .l()?;
    Ok(env
        .call_method(&display, "getRefreshRate", "()F", &[])?
        .f()? as i32)
}

fn content_resolver<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>> {
    env.call_method(
        context,
        "getContentResolver",
        "()Landroid/content/ContentResolver;",
        &[],
    )?
    .l()
}

fn is_bold_text(env: &mut JNIEnv, context: &JObject) -> Result<bool> {
    if java::sdk_level(env)? < 31 {
        return Ok(false);
    }
    let resolver = content_resolver(env, context)?;
    let key = env.new_string(FONT_WEIGHT_ADJUSTMENT)?;
    let adjustment = env
        .call_static_method(
            "android/provider/Settings$Secure",
            "getInt",
            "(Landroid/content/ContentResolver;Ljava/lang/String;I)I",
            &[
                JValue::Object(&resolver),
                JValue::Object(&key),
                JValue::Int(0),
            ],
        )?
        .i()?;
    Ok(adjustment > 0)
}

fn locale_facts(env: &mut JNIEnv) -> Result<Value> {
    let locale = env
        .call_static_method(
            "java/util/Locale",
            "getDefault",
            "()Ljava/util/Locale;",
            &[],
        )?
        .l()?;
    let calendar = env
        .call_static_method(
            "android/icu/util/Calendar",
            "getInstance",
            "(Ljava/util/Locale;)Landroid/icu/util/Calendar;",
            &[JValue::Object(&locale)],
        )?
        .l()?;
    let calendar_type = env
        .call_method(&calendar, "getType", "()Ljava/lang/String;", &[])?
        .l()?;
    let symbols = env
        .call_static_method(
            "java/text/DecimalFormatSymbols",
            "getInstance",
            "(Ljava/util/Locale;)Ljava/text/DecimalFormatSymbols;",
            &[JValue::Object(&locale)],
        )?
        .l()?;
    let zero = env.call_method(&symbols, "getZeroDigit", "()C", &[])?.c()?;
    let direction = env
        .call_static_method(
            "android/text/TextUtils",
            "getLayoutDirectionFromLocale",
            "(Ljava/util/Locale;)I",
            &[JValue::Object(&locale)],
        )?
        .i()?;
    Ok(json!({
        "calendar": java::text(env, &calendar_type)?,
        "nonLatinDigits": zero != u16::from(b'0'),
        "rtl": direction == LAYOUT_DIRECTION_RTL,
    }))
}

fn host_feature(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let packages = package_manager(env, context)?;
    Ok(if has_feature(env, &packages, PLAY_GAMES_PC_FEATURE)? {
        "Play Games PC".to_owned()
    } else if has_feature(env, &packages, CHROME_OS_FEATURE)? {
        "ChromeOS".to_owned()
    } else {
        String::new()
    })
}

fn label_of(env: &mut JNIEnv, packages: &JObject, name: &str) -> String {
    java::attempt(env, |env| {
        let package = env.new_string(name)?;
        let info = env
            .call_method(
                packages,
                "getApplicationInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;",
                &[JValue::Object(&package), JValue::Int(0)],
            )?
            .l()?;
        let label = env
            .call_method(
                packages,
                "getApplicationLabel",
                "(Landroid/content/pm/ApplicationInfo;)Ljava/lang/CharSequence;",
                &[JValue::Object(&info)],
            )?
            .l()?;
        let label = env
            .call_method(&label, "toString", "()Ljava/lang/String;", &[])?
            .l()?;
        java::text(env, &label)
    })
    .filter(|label| !label.trim().is_empty())
    .unwrap_or_else(|| name.to_owned())
}

fn virtual_host(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let packages = package_manager(env, context)?;
    let uid = env
        .call_static_method("android/os/Process", "myUid", "()I", &[])?
        .i()?;
    let owner = env
        .call_method(
            &packages,
            "getNameForUid",
            "(I)Ljava/lang/String;",
            &[JValue::Int(uid)],
        )?
        .l()?;
    let owner = java::text(env, &owner)?;
    let owner = owner.split(':').next().unwrap_or_default().to_owned();
    let package = package_name(env, context)?;
    let info = application_info(env, context)?;
    let data_directory = string_field(env, &info, "dataDir")?;
    Ok(if !owner.is_empty() && owner != package {
        format!("inside {}", label_of(env, &packages, &owner))
    } else if !data_directory.is_empty()
        && !STANDARD_DATA_PREFIXES
            .iter()
            .any(|prefix| data_directory.starts_with(prefix))
    {
        "virtual storage".to_owned()
    } else {
        String::new()
    })
}

fn background(env: &mut JNIEnv, context: &JObject) -> Result<Value> {
    let package = package_name(env, context)?;
    let package = env.new_string(package)?;
    let power = service(env, context, "android/os/PowerManager")?;
    let optimized = !power.is_null()
        && !env
            .call_method(
                &power,
                "isIgnoringBatteryOptimizations",
                "(Ljava/lang/String;)Z",
                &[JValue::Object(&package)],
            )?
            .z()?;
    let modern = java::sdk_level(env)? >= 28;
    let manager = service(env, context, "android/app/ActivityManager")?;
    let restricted = modern
        && !manager.is_null()
        && env
            .call_method(&manager, "isBackgroundRestricted", "()Z", &[])?
            .z()?;
    let usage = service(env, context, "android/app/usage/UsageStatsManager")?;
    let bucket = if modern && !usage.is_null() {
        env.call_method(&usage, "getAppStandbyBucket", "()I", &[])?
            .i()?
    } else {
        0
    };
    Ok(json!({ "optimized": optimized, "restricted": restricted, "bucket": bucket }))
}

fn profile(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let users = service(env, context, "android/os/UserManager")?;
    if users.is_null() {
        return Ok(String::new());
    }
    let private = java::attempt(env, |env| {
        env.call_method(&users, "isPrivateProfile", "()Z", &[])?.z()
    })
    .unwrap_or(false);
    if private {
        return Ok("Private Space".to_owned());
    }
    let managed = java::sdk_level(env)? >= 30
        && java::attempt(env, |env| {
            env.call_method(&users, "isManagedProfile", "()Z", &[])?.z()
        })
        .unwrap_or(false);
    Ok(if managed {
        "work profile".to_owned()
    } else {
        String::new()
    })
}

fn selinux_enforced(env: &mut JNIEnv) -> Result<bool> {
    let class = env.find_class("android/os/SELinux")?;
    env.call_static_method(&class, "isSELinuxEnforced", "()Z", &[])?
        .z()
}

fn web_view(env: &mut JNIEnv) -> Result<String> {
    let package = env
        .call_static_method(
            "android/webkit/WebView",
            "getCurrentWebViewPackage",
            "()Landroid/content/pm/PackageInfo;",
            &[],
        )?
        .l()?;
    if package.is_null() {
        return Ok(String::new());
    }
    let name = string_field(env, &package, "packageName")?;
    let version = string_field(env, &package, "versionName")?;
    let major = version.split('.').next().unwrap_or_default();
    Ok([name.as_str(), major]
        .iter()
        .filter(|part| !part.trim().is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" "))
}

fn low_ram(env: &mut JNIEnv, context: &JObject) -> Result<bool> {
    let manager = service(env, context, "android/app/ActivityManager")?;
    Ok(!manager.is_null()
        && env
            .call_method(&manager, "isLowRamDevice", "()Z", &[])?
            .z()?)
}

fn framework(env: &mut JNIEnv) -> Result<String> {
    let module = java::module(env)?;
    let class = env
        .call_method(&module, "getClass", "()Ljava/lang/Class;", &[])?
        .l()?;
    let mut parts = Vec::new();
    for name in ["getFrameworkName", "getFrameworkVersion"] {
        let method = java::public_method(env, &class, name)?;
        let arguments = env.new_object_array(0, "java/lang/Object", JObject::null())?;
        let value = env
            .call_method(
                &method,
                "invoke",
                "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;",
                &[JValue::Object(&module), JValue::Object(&arguments)],
            )?
            .l()?;
        parts.push(java::text(env, &value)?);
    }
    Ok(parts.join(" ").trim().to_owned())
}

fn build_text(env: &mut JNIEnv, name: &str) -> Result<String> {
    let value = env
        .get_static_field("android/os/Build", name, "Ljava/lang/String;")?
        .l()?;
    java::text(env, &value)
}

fn device(env: &mut JNIEnv, context: &JObject) -> Value {
    json!({
        "selinuxFallback": java::attempt(env, selinux_enforced).map_or(Value::Null, Value::Bool),
        "webView": java::attempt(env, web_view).unwrap_or_default(),
        "hostFeature": java::attempt(env, |env| host_feature(env, context)).unwrap_or_default(),
        "virtualHost": java::attempt(env, |env| virtual_host(env, context)).unwrap_or_default(),
        "background": java::attempt(env, |env| background(env, context)).unwrap_or_else(|| json!({})),
        "lowRam": java::attempt(env, |env| low_ram(env, context)).unwrap_or(false),
        "harmony": java::attempt(env, is_harmony).unwrap_or(false),
        "refreshRate": java::attempt(env, |env| refresh_rate(env, context)).unwrap_or(0),
        "boldText": java::attempt(env, |env| is_bold_text(env, context)).unwrap_or(false),
        "formFactor": java::attempt(env, |env| form_factor(env, context)).unwrap_or_default(),
        "duplicateCopy": "",
        "locale": java::attempt(env, locale_facts).unwrap_or_else(|| json!({})),
    })
}

fn install(env: &mut JNIEnv, context: &JObject) -> Result<Value> {
    let info = application_info(env, context)?;
    Ok(json!({
        "splitNames": split_names(env, &info)?,
        "sourceDir": string_field(env, &info, "sourceDir")?,
        "profile": java::attempt(env, |env| profile(env, context)).unwrap_or_default(),
    }))
}

fn collect_from(env: &mut JNIEnv) -> Result<String> {
    let context = application(env)?;
    if context.is_null() {
        return Ok("{}".to_owned());
    }
    let manufacturer = build_text(env, "MANUFACTURER")?;
    let model = build_text(env, "MODEL")?;
    let facts = json!({
        "install": install(env, &context)?,
        "device": device(env, &context),
        "framework": java::attempt(env, framework).unwrap_or_default(),
        "device_name": format!("{manufacturer} {model}").trim(),
    });
    Ok(facts.to_string())
}

pub fn collect(env: &mut JNIEnv) -> String {
    match collect_from(env) {
        Ok(facts) => facts,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            crate::runtime::bridge::log(&format!(
                "Failed to read the environment facts: {described}"
            ));
            "{}".to_owned()
        }
    }
}
