use astral_tools::docs_site;

#[test]
fn writes_a_page_per_namespace_with_plugin_examples() {
    let output = std::env::temp_dir().join(format!("astral-docs-site-{}", std::process::id()));
    let count = docs_site::build(&output).expect("docs site");
    assert!(count > 100);
    let index = std::fs::read_to_string(output.join("index.html")).expect("index");
    assert!(index.contains("astral-ui.html"));
    let ui = std::fs::read_to_string(output.join("astral-ui.html")).expect("ui page");
    assert!(ui.contains("id=\"astral.ui.patch\""));
    assert!(ui.contains("From "));
    let types = std::fs::read_to_string(output.join("types.html")).expect("types");
    assert!(types.contains("id=\"astral.Message\""));
    let _ = std::fs::remove_dir_all(&output);
}
