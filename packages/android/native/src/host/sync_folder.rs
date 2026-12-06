use astral_core::app;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use crate::host::content::{self, Query};
use crate::runtime::bridge::log;
use crate::runtime::java;

const PREFERENCES: &str = "astral.sync";
const TREE: &str = "tree";
const FILE_NAME: &str = "astral-sync.toml";
const MIME: &str = "application/toml";
const READ_WRITE_GRANT: i32 = 1 | 2;
const DOCUMENTS: &str = "android/provider/DocumentsContract";

fn tree<'local>(env: &mut JNIEnv<'local>, context: &JObject) -> Result<Option<JObject<'local>>> {
    let preferences = content::preferences(env, context, PREFERENCES)?;
    match content::preference(env, &preferences, TREE)? {
        Some(tree) => content::parse_uri(env, &tree).map(Some),
        None => Ok(None),
    }
}

fn tree_document_id<'local>(env: &mut JNIEnv<'local>, tree: &JObject) -> Result<JObject<'local>> {
    env.call_static_method(
        DOCUMENTS,
        "getTreeDocumentId",
        "(Landroid/net/Uri;)Ljava/lang/String;",
        &[JValue::Object(tree)],
    )?
    .l()
}

fn document<'local>(
    env: &mut JNIEnv<'local>,
    tree: &JObject,
    id: &JObject,
) -> Result<JObject<'local>> {
    env.call_static_method(
        DOCUMENTS,
        "buildDocumentUriUsingTree",
        "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
        &[JValue::Object(tree), JValue::Object(id)],
    )?
    .l()
}

fn root_document<'local>(env: &mut JNIEnv<'local>, tree: &JObject) -> Result<JObject<'local>> {
    let id = tree_document_id(env, tree)?;
    document(env, tree, &id)
}

fn grant(env: &mut JNIEnv, context: &JObject, tree: &JObject, method: &str) -> Result<()> {
    let resolver = content::resolver(env, context)?;
    env.call_method(
        &resolver,
        method,
        "(Landroid/net/Uri;I)V",
        &[JValue::Object(tree), JValue::Int(READ_WRITE_GRANT)],
    )?;
    Ok(())
}

pub fn chosen(env: &mut JNIEnv, context: &JObject, tree: &JObject) -> Result<()> {
    grant(env, context, tree, "takePersistableUriPermission")?;
    let text = env
        .call_method(tree, "toString", "()Ljava/lang/String;", &[])?
        .l()?;
    let text = java::text(env, &text)?;
    let preferences = content::preferences(env, context, PREFERENCES)?;
    content::edit_preference(env, &preferences, TREE, Some(&text))?;
    app::sync::chosen();
    Ok(())
}

fn display_name(env: &mut JNIEnv, context: &JObject, tree: &JObject) -> Result<Option<String>> {
    let document = root_document(env, tree)?;
    let resolver = content::resolver(env, context)?;
    let cursor = content::query(
        env,
        &resolver,
        &document,
        &Query {
            columns: &["_display_name"],
            selection: None,
            arguments: &[],
            order: None,
        },
    )?;
    if cursor.is_null() {
        return Ok(None);
    }
    let name = if env.call_method(&cursor, "moveToFirst", "()Z", &[])?.z()? {
        Some(content::cursor_text(env, &cursor, 0)?)
    } else {
        None
    };
    content::close(env, &cursor);
    Ok(name)
}

pub fn name(env: &mut JNIEnv) -> Option<String> {
    java::attempt(env, |env| {
        let context = content::application(env)?;
        let Some(tree) = tree(env, &context)? else {
            return Ok(None);
        };
        if let Some(name) = java::attempt(env, |env| display_name(env, &context, &tree)).flatten() {
            return Ok(Some(name));
        }
        let segment = env
            .call_method(&tree, "getLastPathSegment", "()Ljava/lang/String;", &[])?
            .l()?;
        java::text(env, &segment).map(Some)
    })
    .flatten()
}

pub fn forget(env: &mut JNIEnv) {
    let forgotten = (|| -> Result<()> {
        let context = content::application(env)?;
        let Some(tree) = tree(env, &context)? else {
            return Ok(());
        };
        let _ = java::attempt(env, |env| {
            grant(env, &context, &tree, "releasePersistableUriPermission")
        });
        let preferences = content::preferences(env, &context, PREFERENCES)?;
        content::edit_preference(env, &preferences, TREE, None)?;
        Ok(())
    })();
    java::log_failure(env, "forget the sync folder", forgotten);
}

fn file<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    tree: &JObject,
) -> Result<Option<JObject<'local>>> {
    let id = tree_document_id(env, tree)?;
    let children = env
        .call_static_method(
            DOCUMENTS,
            "buildChildDocumentsUriUsingTree",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(tree), JValue::Object(&id)],
        )?
        .l()?;
    let resolver = content::resolver(env, context)?;
    let cursor = content::query(
        env,
        &resolver,
        &children,
        &Query {
            columns: &["document_id", "_display_name"],
            selection: None,
            arguments: &[],
            order: None,
        },
    )?;
    if cursor.is_null() {
        return Ok(None);
    }
    let mut found = None;
    while env.call_method(&cursor, "moveToNext", "()Z", &[])?.z()? {
        if content::cursor_text(env, &cursor, 1)? == FILE_NAME {
            let child = env
                .call_method(
                    &cursor,
                    "getString",
                    "(I)Ljava/lang/String;",
                    &[JValue::Int(0)],
                )?
                .l()?;
            found = Some(document(env, tree, &child)?);
            break;
        }
    }
    content::close(env, &cursor);
    Ok(found)
}

fn read_from(env: &mut JNIEnv) -> Result<Option<String>> {
    let context = content::application(env)?;
    let Some(tree) = tree(env, &context)? else {
        return Ok(None);
    };
    let Some(uri) = file(env, &context, &tree)? else {
        return Ok(None);
    };
    let resolver = content::resolver(env, &context)?;
    let stream = env
        .call_method(
            &resolver,
            "openInputStream",
            "(Landroid/net/Uri;)Ljava/io/InputStream;",
            &[JValue::Object(&uri)],
        )?
        .l()?;
    if stream.is_null() {
        return Ok(None);
    }
    let bytes = content::read_stream(env, &stream);
    content::close(env, &stream);
    Ok(Some(String::from_utf8_lossy(&bytes?).into_owned()))
}

pub fn read(env: &mut JNIEnv) -> Option<String> {
    match read_from(env) {
        Ok(text) => text,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to read the sync file: {described}"));
            None
        }
    }
}

fn write_to(env: &mut JNIEnv, contents: &str) -> Result<bool> {
    let context = content::application(env)?;
    let Some(tree) = tree(env, &context)? else {
        return Ok(false);
    };
    let resolver = content::resolver(env, &context)?;
    let uri = match file(env, &context, &tree)? {
        Some(uri) => uri,
        None => {
            let parent = root_document(env, &tree)?;
            let mime = env.new_string(MIME)?;
            let name = env.new_string(FILE_NAME)?;
            env.call_static_method(
                DOCUMENTS,
                "createDocument",
                "(Landroid/content/ContentResolver;Landroid/net/Uri;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;",
                &[JValue::Object(&resolver), JValue::Object(&parent), JValue::Object(&mime), JValue::Object(&name)],
            )?
            .l()?
        }
    };
    if uri.is_null() {
        return Ok(false);
    }
    let mode = env.new_string("wt")?;
    let stream = env
        .call_method(
            &resolver,
            "openOutputStream",
            "(Landroid/net/Uri;Ljava/lang/String;)Ljava/io/OutputStream;",
            &[JValue::Object(&uri), JValue::Object(&mode)],
        )?
        .l()?;
    if stream.is_null() {
        return Ok(false);
    }
    let written = content::write_stream(env, &stream, contents.as_bytes());
    content::close(env, &stream);
    written.map(|()| true)
}

pub fn write(env: &mut JNIEnv, contents: &str) -> bool {
    match write_to(env, contents) {
        Ok(written) => written,
        Err(error) => {
            let described = java::describe_failure(env, &error);
            log(&format!("Failed to write the sync file: {described}"));
            false
        }
    }
}
