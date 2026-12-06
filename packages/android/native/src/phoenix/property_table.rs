use std::path::Path;

use jni::JNIEnv;
use jni::errors::Result;

use crate::runtime::bridge::log;
use crate::{phoenix::dex_classes, runtime::java};

const CACHE: &str = "files/astral/property-table";
const ANCHOR: &str = "accessibilityActions";
const MINIMUM_NAMES: usize = 100;

fn table(env: &mut JNIEnv, name: &str) -> Result<Option<Vec<String>>> {
    env.with_local_frame(32, |env| {
        let Some(class) = java::discord_class(env, name, false)? else {
            return Ok(None);
        };
        if !java::is_abstract(env, &class)? {
            return Ok(None);
        }
        let fields = java::static_fields(env, &class)?;
        if fields.len() != 2 {
            return Ok(None);
        }
        let hash_map = java::framework_class(env, "java/util/HashMap")?;
        let strings = java::framework_class(env, "[Ljava/lang/String;")?;
        let mut has_map = false;
        let mut names = None;
        for field in &fields {
            if env.is_same_object(&field.kind, &hash_map)? {
                has_map = true;
            } else if env.is_same_object(&field.kind, &strings)? {
                names = Some(env.new_local_ref(&field.field)?);
            }
        }
        let (true, Some(names)) = (has_map, names) else {
            return Ok(None);
        };
        let texts = java::static_texts(env, &names)?;
        Ok(texts.filter(|texts| {
            texts.len() > MINIMUM_NAMES && texts.get(1).is_some_and(|name| name == ANCHOR)
        }))
    })
}

fn search(env: &mut JNIEnv, apk: &Path) -> Result<Option<(String, Vec<String>)>> {
    let classes = dex_classes::obfuscated_classes(apk).unwrap_or_else(|error| {
        log(&format!(
            "Failed to read Discord's classes from {}: {error}",
            apk.display()
        ));
        Vec::new()
    });
    for name in classes {
        if let Some(names) = table(env, &name)? {
            return Ok(Some((name, names)));
        }
    }
    Ok(None)
}

pub fn names(
    env: &mut JNIEnv,
    data_directory: &str,
    source_directory: &str,
) -> Result<Option<Vec<String>>> {
    let cache = Path::new(data_directory).join(CACHE);
    let apk = Path::new(source_directory);
    let key = dex_classes::apk_key(apk);
    if let Some(cached) = std::fs::read_to_string(&cache).ok().and_then(|text| {
        let (cached_key, name) = text.split_once(' ')?;
        (cached_key == key).then(|| name.trim().to_owned())
    }) && let Some(names) = table(env, &cached)?
    {
        return Ok(Some(names));
    }
    let Some((name, names)) = search(env, apk)? else {
        return Ok(None);
    };
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cache, format!("{key} {name}"));
    Ok(Some(names))
}
