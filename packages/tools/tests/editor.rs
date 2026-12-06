use astral_tools::editor::{
    error_locations, language_server_settings, plugin_folder, pushes_on_save,
};
use std::path::Path;

fn repository() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn finds_the_plugin_folder_above_a_module() {
    let plugin = repository().join("packages/addons/plugins/declutter");
    assert_eq!(
        plugin_folder(&plugin.join("lib/preferences.lua")),
        Some(plugin)
    );
    assert_eq!(plugin_folder(&repository().join("README.md")), None);
}

#[test]
fn pushes_plugin_files_but_not_tests() {
    assert!(pushes_on_save(Path::new("/p/main.lua")));
    assert!(pushes_on_save(Path::new("/p/i18n/en-US.toml")));
    assert!(!pushes_on_save(Path::new("/p/tests/main-test.lua")));
    assert!(!pushes_on_save(Path::new("/p/notes.md")));
}

#[test]
fn points_luals_at_the_sdk() {
    let settings = language_server_settings(Path::new("/sdk"));
    assert_eq!(settings["runtime.plugin"], "/sdk/pluto.lua");
    assert_eq!(settings["workspace.library"][0], "/sdk/library");
    assert_eq!(settings["diagnostics.globals"][0], "astral");
}

#[test]
fn maps_device_errors_to_plugin_files() {
    let plugin = repository().join("packages/addons/plugins/declutter");
    let error = "start: astral.declutter:12: attempt to index a nil value\nstack traceback:\n\t[C]: in ?\n\tastral.declutter/missing.lua:3: in function";
    let found = error_locations(error, &plugin, "astral.declutter", "main.lua");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["line"], 12);
    assert_eq!(found[0]["message"], "attempt to index a nil value");
    assert!(
        found[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("declutter/main.lua")
    );
}
