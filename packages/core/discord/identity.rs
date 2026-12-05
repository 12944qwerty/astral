use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value};

const PROFILE_FIELDS: [&str; 8] = [
    "username",
    "primary_guild",
    "clan",
    "avatar",
    "avatar_decoration_data",
    "collectibles",
    "display_name_styles",
    "global_name",
];
const MAX_DEPTH: usize = 8;
const STORE_FILE: &str = "identity.json";

struct Identity {
    id: String,
    tags: Map<String, Value>,
}

static CURRENT: Mutex<Option<Identity>> = Mutex::new(None);
static STORE: OnceLock<PathBuf> = OnceLock::new();

fn current() -> std::sync::MutexGuard<'static, Option<Identity>> {
    CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn tags_of(user: &Map<String, Value>) -> Map<String, Value> {
    PROFILE_FIELDS
        .iter()
        .filter_map(|field| Some(((*field).to_owned(), user.get(*field)?.clone())))
        .collect()
}

fn identity_of(user: &Value) -> Option<Identity> {
    let user = user.as_object()?;
    let id = user.get("id").and_then(Value::as_str)?;
    Some(Identity {
        id: id.to_owned(),
        tags: tags_of(user),
    })
}

fn persist(identity: &Identity) {
    let Some(path) = STORE.get() else { return };
    let mut user = identity.tags.clone();
    user.insert("id".to_owned(), Value::from(identity.id.clone()));
    let staged = path.with_extension("json.tmp");
    let written = std::fs::write(&staged, Value::Object(user).to_string()).and_then(|()| std::fs::rename(&staged, path));
    if let Err(error) = written {
        crate::app::host::log(&format!("Failed to store the current user identity {}: {error}", identity.id));
    }
}

pub fn configure(state_directory: &Path) {
    let path = state_directory.join(STORE_FILE);
    let stored = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|user| identity_of(&user));
    let _ = STORE.set(path);
    let mut guard = current();
    if guard.is_none() {
        *guard = stored;
    }
}

pub fn remember_current_user(user: &Value) {
    let Some(identity) = identity_of(user) else { return };
    persist(&identity);
    *current() = Some(identity);
}

pub fn update_current_user(user: &Value) {
    let Some(user) = user.as_object() else { return };
    let mut guard = current();
    let Some(identity) = guard.as_mut() else { return };
    if user.get("id").and_then(Value::as_str) != Some(identity.id.as_str()) {
        return;
    }
    let mut changed = false;
    for field in PROFILE_FIELDS {
        if let Some(value) = user.get(field)
            && identity.tags.get(field) != Some(value)
        {
            identity.tags.insert(field.to_owned(), value.clone());
            changed = true;
        }
    }
    if changed {
        persist(identity);
    }
}

fn refresh_author(author: &mut Map<String, Value>, identity: &Identity) -> bool {
    if author.get("id").and_then(Value::as_str) != Some(identity.id.as_str()) {
        return false;
    }
    let mut changed = false;
    for (field, value) in &identity.tags {
        if author.get(field).is_some_and(|stale| stale != value) {
            author.insert(field.clone(), value.clone());
            changed = true;
        }
    }
    changed
}

fn refresh_value(value: &mut Value, identity: &Identity, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match value {
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= refresh_value(item, identity, depth + 1);
            }
            changed
        }
        Value::Object(object) => {
            let mut changed = object
                .get_mut("author")
                .and_then(Value::as_object_mut)
                .is_some_and(|author| refresh_author(author, identity));
            for (key, child) in object.iter_mut() {
                if key != "author" && (child.is_array() || child.is_object()) {
                    changed |= refresh_value(child, identity, depth + 1);
                }
            }
            changed
        }
        _ => false,
    }
}

pub fn refresh_own_snapshots(data: &mut Value) -> bool {
    let guard = current();
    let Some(identity) = guard.as_ref() else { return false };
    refresh_value(data, identity, 0)
}

pub fn known() -> bool {
    current().is_some()
}
