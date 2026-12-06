use astral_tools::api_diff::{api_version, changes, surface, verdict};

const LIBRARY: &str = "---@enum astral.Shape
local Shape = {
\tCircle = \"circle\",
\tSquare = \"square\",
}

function astral.log(...) end
function Node:message() end
";

const PERMISSIONS: &str = "[permissions]\n\"astral.audio.play\" = \"audio\"\n";

#[test]
fn reads_functions_enum_members_and_permissions() {
    let found: Vec<String> = surface(LIBRARY, PERMISSIONS).into_iter().collect();
    assert_eq!(
        found,
        [
            "enum astral.Shape.Circle",
            "enum astral.Shape.Square",
            "function Node:message",
            "function astral.log",
            "permission astral.audio.play = \"audio\"",
        ]
    );
}

#[test]
fn reads_the_api_version() {
    let source =
        "pub const API_VERSION: ApiVersion = crate::plugins::package::ApiVersion::new(0, 1, 45);";
    assert_eq!(api_version(source).as_deref(), Some("0.1.45"));
}

#[test]
fn fails_a_removal_without_a_bump() {
    let base = surface(LIBRARY, PERMISSIONS);
    let head = surface(
        &LIBRARY.replace("\tSquare = \"square\",\n", ""),
        PERMISSIONS,
    );
    let found = changes(&base, &head);
    assert_eq!(found.removed, ["enum astral.Shape.Square"]);
    let error = verdict(&found, "0.1.45", "0.1.45").unwrap_err();
    assert!(error.contains("- enum astral.Shape.Square"));
    assert!(verdict(&found, "0.1.45", "0.1.46").is_ok());
}

#[test]
fn passes_an_unchanged_surface() {
    let base = surface(LIBRARY, PERMISSIONS);
    assert!(verdict(&changes(&base, &base), "0.1.45", "0.1.45").is_ok());
}
