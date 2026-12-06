use astral_tools::pluto::is_release;

#[test]
fn release_tags_are_plain_versions() {
    assert!(is_release("0.13.3"));
    assert!(is_release("v0.12.2"));
    assert!(!is_release("0.13.0-rc1"));
    assert!(!is_release("nightly"));
    assert!(!is_release("0.13"));
}
