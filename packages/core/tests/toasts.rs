use astral_core::app::toasts::{PREFIX, press, show};
use serde_json::json;

#[test]
fn ignores_presses_that_are_not_toast_buttons() {
    assert!(!press("astral.tap.1:open:2"));
    assert!(!press(&format!("{PREFIX}nothing")));
    assert!(!press(&format!("{PREFIX}12.x")));
    assert!(press(&format!("{PREFIX}12.2")));
}

#[test]
fn waits_for_a_phoenix_tree_before_showing() {
    assert!(!show(7, &json!({ "title": "No tree yet" })));
}
