use astral_core::diagnostics::privacy::sanitize;
use astral_core::support::secret_mask::{forget, mask, remember};

#[test]
fn masks_remembered_values_everywhere() {
    remember("sk-live-abcdef");
    remember("abc");
    assert_eq!(
        mask("key sk-live-abcdef used twice: sk-live-abcdef"),
        "key [secret] used twice: [secret]"
    );
    assert_eq!(
        mask("abc stays because short values are never masked"),
        "abc stays because short values are never masked"
    );
    assert!(sanitize(b"plugin said sk-live-abcdef").contains("[secret]"));
    forget("sk-live-abcdef");
    assert_eq!(mask("sk-live-abcdef"), "sk-live-abcdef");
}

#[test]
fn masks_the_longest_secret_first() {
    remember("hunter22");
    remember("hunter22-extended");
    assert_eq!(mask("hunter22-extended and hunter22"), "[secret] and [secret]");
    forget("hunter22");
    forget("hunter22-extended");
}
