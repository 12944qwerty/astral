use astral_tools::changes::{affected_packages, touches_manifests};

fn files(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn manifests_trigger_hakari() {
    assert!(touches_manifests(&files(&["packages/core/Cargo.toml"])));
    assert!(touches_manifests(&files(&["Cargo.lock"])));
    assert!(touches_manifests(&files(&[".config/hakari.toml"])));
    assert!(!touches_manifests(&files(&[
        "packages/core/lua/enums.rs",
        "docs/plugins.md"
    ])));
}

#[test]
fn core_change_reaches_its_dependents() {
    let packages = affected_packages(&files(&["packages/core/lua/enums.rs"]))
        .expect("metadata")
        .expect("scoped");
    for name in [
        "astral-core",
        "astral-tools",
        "astral-ios",
        "astral-android",
    ] {
        assert!(
            packages.iter().any(|package| package == name),
            "{name} missing"
        );
    }
}

#[test]
fn leaf_change_stays_local() {
    let packages = affected_packages(&files(&["packages/tools/cli/lint.rs"]))
        .expect("metadata")
        .expect("scoped");
    assert_eq!(packages, ["astral-tools"]);
}

#[test]
fn docs_change_skips_clippy() {
    let packages = affected_packages(&files(&["docs/plugins.md"]))
        .expect("metadata")
        .expect("scoped");
    assert!(packages.is_empty());
}

#[test]
fn workspace_files_widen_to_everything() {
    assert!(
        affected_packages(&files(&["Cargo.lock"]))
            .expect("metadata")
            .is_none()
    );
    assert!(
        affected_packages(&files(&["packages/workspace-hack/src/lib.rs"]))
            .expect("metadata")
            .is_none()
    );
}
