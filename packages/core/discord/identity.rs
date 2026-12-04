use std::sync::Mutex;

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

struct Identity {
    id: String,
    tags: Map<String, Value>,
}

static CURRENT: Mutex<Option<Identity>> = Mutex::new(None);

fn current() -> std::sync::MutexGuard<'static, Option<Identity>> {
    CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn tags_of(user: &Map<String, Value>) -> Map<String, Value> {
    PROFILE_FIELDS
        .iter()
        .filter_map(|field| Some(((*field).to_owned(), user.get(*field)?.clone())))
        .collect()
}

pub fn remember_current_user(user: &Value) {
    let Some(user) = user.as_object() else { return };
    let Some(id) = user.get("id").and_then(Value::as_str) else { return };
    *current() = Some(Identity {
        id: id.to_owned(),
        tags: tags_of(user),
    });
}

pub fn update_current_user(user: &Value) {
    let Some(user) = user.as_object() else { return };
    let mut guard = current();
    let Some(identity) = guard.as_mut() else { return };
    if user.get("id").and_then(Value::as_str) != Some(identity.id.as_str()) {
        return;
    }
    for field in PROFILE_FIELDS {
        if let Some(value) = user.get(field) {
            identity.tags.insert(field.to_owned(), value.clone());
        }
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
