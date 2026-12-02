use astral_core::plugins::marketplace::merge_repository;
use astral_core::plugins::repositories::{Repository, added, encode, fingerprint, parse, removed, valid_key, valid_url};
use serde_json::json;

const KEY: &str = include_str!("../../../keys/plugin-signing.pub");
const URL: &str = "https://example.com/addons/index.toml";

fn key() -> String {
    KEY.lines().next().unwrap_or_default().trim().to_owned()
}

#[test]
fn validates_repository_urls_and_keys() {
    assert!(valid_url(URL));
    assert!(valid_url("file:///tmp/index.toml"));
    assert!(!valid_url("http://example.com/index.toml"));
    assert!(!valid_url("https://user@example.com/index.toml"));
    assert!(!valid_url("https://example.com/index.json"));
    assert!(valid_key(&key()));
    assert!(!valid_key("AAAA"));
    assert_eq!(fingerprint(&key()).len(), 16);
}

#[test]
fn adds_replaces_and_removes_repositories() {
    let list = added(Vec::new(), URL, &key(), "").expect("added");
    assert_eq!(list[0].name, "example.com");
    let renamed = added(list, URL, &key(), "Friends").expect("replaced");
    assert_eq!(renamed.len(), 1);
    assert_eq!(renamed[0].name, "Friends");
    assert!(added(renamed.clone(), URL, "bad", "x").is_none());
    let round_trip = parse(Some(&encode(&renamed)));
    assert_eq!(round_trip, renamed);
    assert!(removed(round_trip, URL).is_empty());
    assert!(parse(Some(&json!([{"url": "http://x/index.toml", "key": key()}]))).is_empty());
}

#[test]
fn merges_repository_entries_with_absolute_bases() {
    let repository = Repository {
        url: URL.to_owned(),
        key: key(),
        name: "Friends".to_owned(),
    };
    let mut official = json!({"plugins": [{"id": "astral.a", "name": "A", "base": "plugins/a/"}], "themes": []});
    let extra = json!({"plugins": [
        {"id": "astral.a", "name": "Shadow", "base": "plugins/a/"},
        {"id": "friend.b", "name": "B", "base": "plugins/b/"},
        {"id": "friend.c", "name": "C", "base": "../escape/"}
    ]});
    merge_repository(&mut official, &extra, &repository);
    let plugins = official["plugins"].as_array().expect("plugins");
    assert_eq!(plugins.len(), 2);
    assert_eq!(plugins[0]["name"], "A");
    assert_eq!(plugins[1]["base"], "https://example.com/addons/plugins/b/");
    assert_eq!(plugins[1]["repository"], URL);
    assert_eq!(plugins[1]["repository_name"], "Friends");
}
