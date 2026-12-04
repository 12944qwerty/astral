use std::path::{Path, PathBuf};

use astral_core::plugins::rollback::{forget, previous_path, replace_keeping_previous, roll_back, settle};

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("astral-rollback-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn stage(root: &Path, identifier: &str, version: &str) -> PathBuf {
    let staging = root.join(format!(".{identifier}.installing"));
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join("version"), version).unwrap();
    staging
}

fn version(root: &Path, identifier: &str) -> String {
    std::fs::read_to_string(root.join(identifier).join("version")).unwrap()
}

#[test]
fn rolling_back_restores_the_version_from_before_the_last_healthy_launch() {
    let root = scratch("restore");
    replace_keeping_previous(&root, "app.example", &stage(&root, "app.example", "1")).unwrap();
    settle(&root);
    replace_keeping_previous(&root, "app.example", &stage(&root, "app.example", "2")).unwrap();
    replace_keeping_previous(&root, "app.example", &stage(&root, "app.example", "3")).unwrap();
    assert_eq!(version(&root, "app.example"), "3");
    assert_eq!(roll_back(&root), vec!["app.example".to_owned()]);
    assert_eq!(version(&root, "app.example"), "1");
    assert!(!previous_path(&root, "app.example").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_healthy_launch_drops_the_kept_versions() {
    let root = scratch("settle");
    replace_keeping_previous(&root, "app.example", &stage(&root, "app.example", "1")).unwrap();
    replace_keeping_previous(&root, "app.example", &stage(&root, "app.example", "2")).unwrap();
    settle(&root);
    assert!(roll_back(&root).is_empty());
    assert_eq!(version(&root, "app.example"), "2");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn fresh_installs_and_uninstalled_plugins_are_not_resurrected() {
    let root = scratch("forget");
    replace_keeping_previous(&root, "app.fresh", &stage(&root, "app.fresh", "1")).unwrap();
    replace_keeping_previous(&root, "app.gone", &stage(&root, "app.gone", "1")).unwrap();
    settle(&root);
    replace_keeping_previous(&root, "app.gone", &stage(&root, "app.gone", "2")).unwrap();
    std::fs::remove_dir_all(root.join("app.gone")).unwrap();
    forget(&root, "app.gone");
    assert!(roll_back(&root).is_empty());
    assert_eq!(version(&root, "app.fresh"), "1");
    assert!(!root.join("app.gone").exists());
    std::fs::remove_dir_all(&root).unwrap();
}
