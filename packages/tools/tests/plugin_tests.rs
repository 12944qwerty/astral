use std::path::Path;

use astral_tools::plugin_tests::{format_utc, run_folder};

#[test]
fn formats_utc_dates_like_os_date() {
    assert_eq!(
        format_utc("!%Y-%m-%dT%H:%M:%S", 1_700_000_000).as_deref(),
        Ok("2023-11-14T22:13:20")
    );
    assert_eq!(
        format_utc("%d.%m.%Y %%", 951_782_400).as_deref(),
        Ok("29.02.2000 %")
    );
    assert!(format_utc("%A", 0).is_err());
}

#[test]
fn runs_a_plugin_with_modules_and_i18n_without_the_pluto_binary() {
    for plugin in [
        "irc-colors",
        "declutter",
        "more-user-tags",
        "new-member-sprout",
        "text-replace",
    ] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../addons/plugins")
            .join(plugin);
        assert!(run_folder(&folder).expect(plugin) > 0, "{plugin} has tests");
    }
}
