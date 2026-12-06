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
pub extern "system" fn Java_app_astral_android_Native_invokeNamed<'local>(
    mut env: JNIEnv<'local>,
    _: JClass<'local>,
    body: JByteArray<'local>,
) -> jobject {
    core::ptr::null_mut()
}
"#;

#[test]
fn reads_exports_with_java_types() {
    let found = exports(SOURCE).unwrap();
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].name, "initialize");
    assert_eq!(
        found[0].parameters,
        vec![
            ("propertyNames".to_owned(), "String[]".to_owned()),
            ("dataDirectory".to_owned(), "String".to_owned()),
            ("retries".to_owned(), "int".to_owned()),
        ]
    );
    assert_eq!(found[0].returns.as_deref(), Some("int"));
    assert_eq!(
        found[1].parameters,
        vec![("bridge".to_owned(), "Class<?>".to_owned())]
    );
    assert!(found[1].returns.is_none());
    assert_eq!(found[2].returns.as_deref(), Some("Object"));
}

#[test]
fn renders_a_java_class() {
    let rendered = render(&exports(SOURCE).unwrap());
    assert!(rendered.starts_with(
        "package app.astral.android;\n\nfinal class Native {\n    private Native() {}\n\n"
    ));
    assert!(rendered.contains(
        "    static native int initialize(String[] propertyNames, String dataDirectory, int retries);\n"
    ));
    assert!(rendered.contains("    static native void attachBridge(Class<?> bridge);\n"));
}

#[test]
fn rejects_unknown_types_and_converts_names() {
    let unknown = SOURCE.replace("JByteArray<'local>", "JIntArray<'local>");
    assert!(exports(&unknown).unwrap_err().contains("JIntArray"));
    let keyword = SOURCE.replace("bridge: JClass", "class: JClass");
    assert!(exports(&keyword).unwrap_err().contains("Java keyword"));
    assert_eq!(camel_case("library_directory"), "libraryDirectory");
    assert_eq!(camel_case("_unused"), "unused");
}
