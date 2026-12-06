use astral_tools::mcp::respond;
use serde_json::{Value, json};

fn call(name: &str, arguments: &Value) -> Value {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    respond(&request).expect("reply")["result"].clone()
}

#[test]
fn lists_the_headless_tools() {
    let reply =
        respond(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).expect("reply");
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for name in ["test_plugin", "render", "stand_in"] {
        assert!(names.contains(&name), "{name}");
    }
}

#[test]
fn runs_a_plugins_tests_headless() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../addons/plugins/declutter");
    let result = call("test_plugin", &json!({"folder": folder}));
    assert_eq!(result.get("isError"), None, "{result}");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("test files passed")
    );
}

#[test]
fn renders_a_sheet_to_png() {
    let spec =
        json!({"title": "Hello", "items": [{"type": "text", "text": "From the MCP server"}]});
    let result = call("render", &json!({"kind": "sheet", "spec": spec}));
    assert_eq!(result["content"][0]["mimeType"], "image/png", "{result}");
    assert!(
        result["content"][0]["data"]
            .as_str()
            .expect("data")
            .starts_with("iVBOR")
    );
}
