use astral_core::settings::pages::version_is_newer;

#[test]
fn releases_follow_semantic_version_precedence() {
    assert!(version_is_newer("0.2.0", "0.1.9"));
    assert!(version_is_newer("0.1.10", "0.1.9"));
    assert!(!version_is_newer("0.1.9", "0.1.10"));
    assert!(!version_is_newer("0.1.0", "0.1.0"));
}

#[test]
fn a_release_outranks_its_own_prereleases() {
    assert!(version_is_newer("0.1.0", "0.1.0-beta.3"));
    assert!(!version_is_newer("0.1.0-beta.3", "0.1.0"));
    assert!(version_is_newer("0.1.0-beta.10", "0.1.0-beta.9"));
    assert!(version_is_newer("0.1.0-beta.1", "0.1.0-alpha.20"));
}

#[test]
fn build_metadata_never_counts_as_newer() {
    assert!(!version_is_newer("0.1.0+g1234abc", "0.1.0+g9999fff"));
}

#[test]
fn unparsable_versions_fall_back_to_natural_order() {
    assert!(version_is_newer("2024.10", "2024.9"));
    assert!(version_is_newer("1", ""));
    assert!(!version_is_newer("", "1"));
}
