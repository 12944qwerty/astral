use astral_core::discord::identity;
use serde_json::json;

const ME: &str = "200000000000000001";
const OTHER: &str = "200000000000000002";

fn tag(name: &str) -> serde_json::Value {
    json!({"identity_guild_id": "300000000000000001", "identity_enabled": true, "tag": name, "badge": "b"})
}

#[test]
fn own_author_snapshots_take_the_current_tag() {
    let mut stale = json!({"messages": [
        {"id": "1", "author": {"id": ME, "primary_guild": tag("APPL"), "clan": tag("APPL"), "avatar_decoration_data": {"asset": "old"}}},
        {"id": "2", "author": {"id": OTHER, "primary_guild": tag("APPL")}},
    ]});
    identity::remember_current_user(
        &json!({"id": ME, "primary_guild": tag("KR"), "clan": tag("KR"), "avatar_decoration_data": {"asset": "new"}}),
    );
    assert!(identity::refresh_own_snapshots(&mut stale));
    assert_eq!(stale["messages"][0]["author"]["primary_guild"]["tag"], "KR");
    assert_eq!(stale["messages"][0]["author"]["clan"]["tag"], "KR");
    assert_eq!(stale["messages"][0]["author"]["avatar_decoration_data"]["asset"], "new");
    assert_eq!(stale["messages"][1]["author"]["primary_guild"]["tag"], "APPL");
    assert!(!identity::refresh_own_snapshots(&mut stale));

    identity::update_current_user(&json!({"id": ME, "primary_guild": null, "clan": null}));
    assert!(identity::refresh_own_snapshots(&mut stale));
    assert!(stale["messages"][0]["author"]["primary_guild"].is_null());
    identity::update_current_user(&json!({"id": OTHER, "primary_guild": tag("X")}));
    assert!(!identity::refresh_own_snapshots(&mut stale));

    let mut history = json!([{"id": "3", "author": {"id": ME, "username": "old", "primary_guild": tag("OLD")}}]);
    identity::update_current_user(&json!({"id": ME, "username": "new", "primary_guild": tag("NEW")}));
    assert!(identity::refresh_own_snapshots(&mut history));
    assert_eq!(history[0]["author"]["username"], "new");
    assert_eq!(history[0]["author"]["primary_guild"]["tag"], "NEW");

    let directory = std::env::temp_dir().join(format!("astral-identity-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("state directory");
    identity::configure(&directory);
    identity::update_current_user(&json!({"id": ME, "primary_guild": tag("KR"), "flags": 1}));
    let store = directory.join("identity.json");
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).expect("store")).expect("json");
    assert_eq!(stored["id"], ME);
    assert_eq!(stored["primary_guild"]["tag"], "KR");
    assert!(stored.get("flags").is_none());
    let _ = std::fs::remove_dir_all(&directory);
}
