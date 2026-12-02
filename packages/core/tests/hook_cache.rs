use astral_core::app::hook_cache::{flag, hook_points, remember_hook_points, set_flag};

#[test]
fn hook_points_and_flags_round_trip_per_build() {
    let directory = std::env::temp_dir().join(format!("astral-hook-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("hooks.toml");
    assert_eq!(hook_points(&path, "build-a"), None);
    assert!(remember_hook_points(&path, "build-a", 0x1234, 0x5678));
    assert!(remember_hook_points(&path, "build-b", 0x9, 0));
    assert_eq!(hook_points(&path, "build-a"), Some((0x1234, 0x5678)));
    assert_eq!(hook_points(&path, "build-b"), None);
    assert!(!flag(&path, "rewriteDisabled.build-a.abc"));
    assert!(set_flag(&path, "rewriteDisabled.build-a.abc"));
    assert!(flag(&path, "rewriteDisabled.build-a.abc"));
    assert_eq!(hook_points(&path, "build-a"), Some((0x1234, 0x5678)));
    std::fs::write(&path, "not toml {").unwrap();
    assert_eq!(hook_points(&path, "build-a"), None);
    std::fs::remove_dir_all(directory).unwrap();
}
