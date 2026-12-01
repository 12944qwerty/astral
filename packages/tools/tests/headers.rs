use astral_tools::headers::{kinds_header, request_kinds};

#[test]
fn request_kinds_become_an_x_macro() {
    let bridge = "pub enum Other { A }\npub enum AstralRequestKind {\n    Toast,\n    Haptic,\n}\n";
    let kinds = request_kinds(bridge).expect("kinds");
    assert_eq!(kinds, ["Toast", "Haptic"]);
    let header = kinds_header(&kinds);
    assert!(
        header.contains("#define ASTRAL_REQUEST_KINDS(X) \\\n    X(Toast) \\\n    X(Haptic)\n")
    );
    assert!(request_kinds("pub enum Other {}").is_err());
}
