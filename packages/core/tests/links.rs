use astral_core::app::links::{install_target, settings_routes};

#[test]
fn reads_install_links() {
    let target = |kind: &str, identifier: &str| Some((kind.to_owned(), identifier.to_owned()));
    assert_eq!(
        install_target("astral://install/plugin/astral.reviewdb"),
        target("plugin", "astral.reviewdb")
    );
    assert_eq!(
        install_target("astral://install/theme/midnight/?ref=x"),
        target("theme", "midnight")
    );
    assert_eq!(install_target("discord://app/astral/install/plugin/astral.translate"), None);
    assert_eq!(install_target("astral://install/font/x"), None);
    assert_eq!(install_target("astral://install/plugin/../etc"), None);
    assert_eq!(install_target("astral://-/channels/@me"), None);
    assert_eq!(install_target("https://astral/install/plugin/x"), None);
}

#[test]
fn reads_settings_links() {
    let routes = |list: &[&str]| Some(list.iter().map(|route| (*route).to_owned()).collect::<Vec<_>>());
    assert_eq!(settings_routes("astral://settings"), routes(&[""]));
    assert_eq!(settings_routes("astral://settings/plugins/"), routes(&["plugins"]));
    assert_eq!(
        settings_routes("astral://settings/plugins/plugin:astral.support-gate?from=cli"),
        routes(&["plugins", "plugin:astral.support-gate"])
    );
    assert_eq!(settings_routes("astral://install/plugin/astral.reviewdb"), None);
    assert_eq!(settings_routes("discord://-/settings"), None);
}

#[test]
fn reads_percent_encoded_link_queries() {
    let url = "astral://repo/add?url=https%3A%2F%2Fexample.com%2Findex.toml&key=ab%2Bc%3D&name=My+Repo";
    assert_eq!(
        astral_core::app::links::query(url, "url").as_deref(),
        Some("https://example.com/index.toml")
    );
    assert_eq!(astral_core::app::links::query(url, "key").as_deref(), Some("ab+c="));
    assert_eq!(astral_core::app::links::query(url, "name").as_deref(), Some("My Repo"));
    assert_eq!(astral_core::app::links::query(url, "missing"), None);
}
