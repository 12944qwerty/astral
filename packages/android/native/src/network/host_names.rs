use std::collections::BTreeMap;
use std::path::Path;

use jni::JNIEnv;
use jni::JavaVM;
use jni::errors::Result;

use crate::runtime::bridge::log;
use crate::{phoenix::dex_classes, runtime::java};

const CACHE: &str = "files/astral/host-name-tables";
const MINIMUM_SIZE: usize = 8;
const KINDS: [&[&str]; 4] = [
    &["Networking.request", "Linking.openURL"],
    &["Networking", "Linking"],
    &["@http", "@timer"],
    &["url", "headers", "status"],
];

type Table = (String, Vec<String>);

fn read(env: &mut JNIEnv, location: &str) -> Result<Option<Vec<String>>> {
    let Some((class_name, field_name)) = location.split_once('#') else {
        return Ok(None);
    };
    env.with_local_frame(16, |env| {
        let Some(class) = java::discord_class(env, class_name, true)? else {
            return Ok(None);
        };
        let fields = java::static_fields(env, &class)?;
        let Some(field) = fields.iter().find(|field| field.name == field_name) else {
            return Ok(None);
        };
        let texts = java::static_texts(env, &field.field)?;
        Ok(texts.filter(|texts| texts.len() >= MINIMUM_SIZE))
    })
}

fn candidates(env: &mut JNIEnv, name: &str) -> Result<Vec<Table>> {
    let locations = env.with_local_frame(32, |env| -> Result<Vec<String>> {
        let Some(class) = java::discord_class(env, name, false)? else {
            return Ok(Vec::new());
        };
        let strings = java::framework_class(env, "[Ljava/lang/String;")?;
        let mut locations = Vec::new();
        for field in java::static_fields(env, &class)? {
            if env.is_same_object(&field.kind, &strings)? {
                locations.push(format!("{name}#{}", field.name));
            }
        }
        Ok(locations)
    })?;
    let mut found = Vec::new();
    for location in locations {
        if let Some(table) = read(env, &location)? {
            found.push((location, table));
        }
    }
    Ok(found)
}

fn kind_of(table: &[String]) -> Option<usize> {
    KINDS.iter().position(|anchors| {
        anchors
            .iter()
            .all(|anchor| table.iter().any(|name| name == anchor))
    })
}

fn search(env: &mut JNIEnv, apk: &Path) -> Result<Vec<Table>> {
    let classes = dex_classes::obfuscated_classes(apk).unwrap_or_else(|error| {
        log(&format!(
            "Failed to read Discord's classes from {}: {error}",
            apk.display()
        ));
        Vec::new()
    });
    let mut found: BTreeMap<usize, Table> = BTreeMap::new();
    for name in classes {
        for (location, table) in candidates(env, &name)? {
            if let Some(kind) = kind_of(&table) {
                found.entry(kind).or_insert((location, table));
            }
        }
        if found.len() == KINDS.len() {
            break;
        }
    }
    Ok(found.into_values().collect())
}

fn cached(env: &mut JNIEnv, cache: &Path, key: &str) -> Result<Option<Vec<Vec<String>>>> {
    let Ok(text) = std::fs::read_to_string(cache) else {
        return Ok(None);
    };
    let mut parts = text.split(' ');
    if parts.next() != Some(key) {
        return Ok(None);
    }
    let locations: Vec<&str> = parts.collect();
    if locations.is_empty() {
        return Ok(None);
    }
    let mut tables = Vec::new();
    for location in locations {
        let Some(table) = read(env, location)? else {
            return Ok(None);
        };
        tables.push(table);
    }
    Ok(Some(tables))
}

fn tables(
    env: &mut JNIEnv,
    data_directory: &str,
    source_directory: &str,
) -> Result<Vec<Vec<String>>> {
    let cache = Path::new(data_directory).join(CACHE);
    let apk = Path::new(source_directory);
    let key = dex_classes::apk_key(apk);
    if let Some(tables) = cached(env, &cache, &key)? {
        return Ok(tables);
    }
    let found = search(env, apk)?;
    let line: Vec<&str> = std::iter::once(key.as_str())
        .chain(found.iter().map(|(location, _)| location.as_str()))
        .collect();
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cache, line.join(" "));
    Ok(found.into_iter().map(|(_, table)| table).collect())
}

fn install(env: &mut JNIEnv, data_directory: &str, source_directory: &str) -> Result<()> {
    let tables = tables(env, data_directory, source_directory)?;
    if tables.is_empty() {
        log("Phoenix's host name tables were not found; astral cannot send host calls");
        return Ok(());
    }
    let entries: Vec<(String, u16)> = tables
        .iter()
        .flat_map(|table| table.iter().cloned().zip(0..=u16::MAX))
        .collect();
    let count = astral_core::wire::host_names::install(entries);
    log(&format!(
        "Resolved {count} Phoenix host names from {} table(s)",
        tables.len()
    ));
    Ok(())
}

pub fn resolve_in_background(vm: JavaVM, data_directory: String, source_directory: String) {
    let spawned = std::thread::Builder::new()
        .name("astral-host-names".to_owned())
        .spawn(move || {
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let installed = install(&mut env, &data_directory, &source_directory);
            java::log_failure(&mut env, "read Phoenix's host names", installed);
        });
    if let Err(error) = spawned {
        log(&format!(
            "Failed to start reading Phoenix's host names: {error}"
        ));
    }
}
