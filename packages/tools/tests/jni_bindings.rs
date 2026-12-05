use astral_tools::jni_bindings::{camel_case, exports, render};

const SOURCE: &str = r#"
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_initialize<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    property_names: JObjectArray<'local>,
    data_directory: JString<'local>,
    retries: jni::sys::jint,
) -> jint {
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_attachBridge<'local>(_: JNIEnv<'local>, _: JClass<'local>, bridge: JClass<'local>) {}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_astral_android_Native_networkBegin<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    body: JByteArray<'local>,
) -> jobject {
    core::ptr::null_mut()
}
"#;

#[test]
fn reads_exports_with_kotlin_types() {
    let found = exports(SOURCE).unwrap();
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].name, "initialize");
    assert_eq!(
        found[0].parameters,
        vec![
            ("propertyNames".to_owned(), "Array<String>?".to_owned()),
            ("dataDirectory".to_owned(), "String?".to_owned()),
            ("retries".to_owned(), "Int".to_owned()),
        ]
    );
    assert_eq!(found[0].returns.as_deref(), Some("Int"));
    assert_eq!(
        found[1].parameters,
        vec![("bridge".to_owned(), "Class<*>?".to_owned())]
    );
    assert!(found[1].returns.is_none());
    assert_eq!(
        found[2].returns.as_deref(),
        Some("NetworkExchange.Decision?")
    );
}

#[test]
fn renders_a_kotlin_object() {
    let rendered = render(&exports(SOURCE).unwrap());
    assert!(rendered.starts_with("package app.astral.android\n\nobject Native {\n"));
    assert!(rendered.contains(
        "    @JvmStatic external fun initialize(propertyNames: Array<String>?, dataDirectory: String?, retries: Int): Int\n"
    ));
    assert!(rendered.contains("    @JvmStatic external fun attachBridge(bridge: Class<*>?)\n"));
}

#[test]
fn rejects_unknown_types_and_converts_names() {
    let unknown = SOURCE.replace("JByteArray<'local>", "JIntArray<'local>");
    assert!(exports(&unknown).unwrap_err().contains("JIntArray"));
    let keyword = SOURCE.replace("bridge: JClass", "class: JClass");
    assert!(exports(&keyword).unwrap_err().contains("Kotlin keyword"));
    assert_eq!(camel_case("library_directory"), "libraryDirectory");
    assert_eq!(camel_case("_unused"), "unused");
}
