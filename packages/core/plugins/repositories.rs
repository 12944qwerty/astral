use serde_json::{Value, json};

use crate::support::crypto::{hex, sha256};

pub const STORE: &str = "astral";
pub const SETTING: &str = "repositories";
const MAX_REPOSITORIES: usize = 16;
const MAX_URL: usize = 1024;
const MAX_NAME: usize = 64;
const FINGERPRINT_LENGTH: usize = 16;
const KEY_BYTES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub url: String,
    pub key: String,
    pub name: String,
}

pub fn valid_url(url: &str) -> bool {
    url.len() <= MAX_URL
        && (url.starts_with("https://") || url.starts_with("file://"))
        && !url.contains(['\\', '\0', ' ', '@'])
        && url.ends_with(".toml")
}

pub fn valid_key(key: &str) -> bool {
    super::signatures::decode_key(key.as_bytes()).is_some_and(|bytes| bytes.len() == KEY_BYTES)
}

pub fn fingerprint(key: &str) -> String {
    let digest = hex(&sha256(key.trim().as_bytes()));
    digest.chars().take(FINGERPRINT_LENGTH).collect()
}

fn clean_name(name: &str, url: &str) -> String {
    let trimmed: String = name.trim().chars().take(MAX_NAME).collect();
    if !trimmed.is_empty() {
        return trimmed;
    }
    url.split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or(url)
        .chars()
        .take(MAX_NAME)
        .collect()
}

pub fn parse(value: Option<&Value>) -> Vec<Repository> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let url = entry.get("url").and_then(Value::as_str)?;
            let key = entry.get("key").and_then(Value::as_str)?;
            (valid_url(url) && valid_key(key)).then(|| Repository {
                url: url.to_owned(),
                key: key.trim().to_owned(),
                name: clean_name(entry.get("name").and_then(Value::as_str).unwrap_or_default(), url),
            })
        })
        .take(MAX_REPOSITORIES)
        .collect()
}

pub fn encode(repositories: &[Repository]) -> Value {
    Value::Array(
        repositories
            .iter()
            .map(|repository| json!({"url": repository.url, "key": repository.key, "name": repository.name}))
            .collect(),
    )
}

pub fn added(mut repositories: Vec<Repository>, url: &str, key: &str, name: &str) -> Option<Vec<Repository>> {
    if !valid_url(url) || !valid_key(key) {
        return None;
    }
    repositories.retain(|repository| repository.url != url);
    if repositories.len() >= MAX_REPOSITORIES {
        return None;
    }
    repositories.push(Repository {
        url: url.to_owned(),
        key: key.trim().to_owned(),
        name: clean_name(name, url),
    });
    Some(repositories)
}

pub fn removed(mut repositories: Vec<Repository>, url: &str) -> Vec<Repository> {
    repositories.retain(|repository| repository.url != url);
    repositories
}

pub fn trusted() -> Vec<Repository> {
    crate::settings::pages::stored_value(SETTING).map_or_else(Vec::new, |value| parse(Some(&value)))
}

pub fn trusted_keys() -> Vec<String> {
    trusted().into_iter().map(|repository| repository.key).collect()
}
