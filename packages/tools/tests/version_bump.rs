use astral_tools::release::level_for;
use astral_tools::version_bump::{Level, first_value, next, replace_first_value};

#[test]
fn bumps_stay_on_zero_minor_patch() {
    assert_eq!(next("0.0.1", Level::Minor).unwrap(), "0.1.0");
    assert_eq!(next("0.1.0", Level::Patch).unwrap(), "0.1.1");
    assert_eq!(next("0.9.4", Level::Minor).unwrap(), "0.10.0");
    assert!(next("1.0.0", Level::Patch).is_err());
    assert!(next("0.1", Level::Patch).is_err());
}

#[test]
fn features_and_breaking_changes_bump_the_minor() {
    let fixes = vec!["fix(core): a".to_owned(), "chore: b".to_owned()];
    assert_eq!(level_for(&fixes), Level::Patch);
    let feature = vec!["fix(core): a".to_owned(), "feat(sdk): b".to_owned()];
    assert_eq!(level_for(&feature), Level::Minor);
    let breaking = vec!["refactor(core)!: c".to_owned()];
    assert_eq!(level_for(&breaking), Level::Minor);
}

#[test]
fn replaces_only_the_value_after_the_anchor() {
    let text = "\n[astral]\nversion = \"0.0.1\"\n\n[[plugins]]\nid = \"a\"\nversion = \"0.0.3\"\n";
    let entry = text.find("\nid = \"a\"").unwrap();
    let updated = replace_first_value(text, entry + 1, "version", "0.0.4").unwrap();
    assert_eq!(first_value(&updated, 0, "version"), Some("0.0.1"));
    assert_eq!(first_value(&updated, entry + 1, "version"), Some("0.0.4"));
}
