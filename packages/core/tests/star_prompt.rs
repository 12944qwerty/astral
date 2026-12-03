use astral_core::app::star_prompt::{github_login, starred_in};
use serde_json::json;

#[test]
fn reads_the_github_login_from_connected_accounts() {
    let accounts = [
        json!({ "type": "steam", "name": "someone" }),
        json!({ "type": "github", "name": "octo-cat" }),
    ];
    assert_eq!(github_login(&accounts).as_deref(), Some("octo-cat"));
    assert_eq!(github_login(&[json!({ "type": "steam", "name": "someone" })]), None);
}

#[test]
fn rejects_logins_that_could_escape_the_api_path() {
    for name in ["../repos", "a/b", "-dash", "", "name?page=2"] {
        assert_eq!(github_login(&[json!({ "type": "github", "name": name })]), None, "{name}");
    }
}

#[test]
fn finds_astral_in_a_starred_page_case_insensitively() {
    assert!(starred_in(&[
        json!({ "full_name": "other/repo" }),
        json!({ "full_name": "Astral-App/Astral" })
    ]));
    assert!(!starred_in(&[json!({ "full_name": "other/repo" })]));
}

#[test]
fn core_sheet_ids_survive_the_android_bridge() {
    use astral_core::app::{changelog, star_prompt};
    for sheet in [changelog::SHEET, star_prompt::SHEET] {
        assert!(i64::try_from(sheet).is_ok(), "{sheet} does not fit a jlong");
    }
    assert_ne!(changelog::SHEET, star_prompt::SHEET);
}
