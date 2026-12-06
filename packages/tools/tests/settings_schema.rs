use std::collections::BTreeSet;

use astral_tools::settings_schema::{lua_types, parse, problems};

const SCHEMA: &str = r#"
[[setting]]
key = "replace"
type = "switch"
title = "REPLACE"
subtitle = "REPLACE_SUBTITLE"
default = true

[[setting]]
key = "style"
type = "choice"
title = "STYLE"
default = "f"
choices = [{ value = "f", title = "STYLE_F" }, { value = "R", title = "STYLE_R" }]

[[setting]]
key = "seconds"
type = "number"
title = "SECONDS"
default = 5
min = 1
max = 30
"#;

fn strings(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

#[test]
fn a_valid_schema_has_no_problems() {
    let entries = parse(SCHEMA).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1].choices, ["f", "R"]);
    let defined = strings(&[
        "REPLACE",
        "REPLACE_SUBTITLE",
        "STYLE",
        "STYLE_F",
        "STYLE_R",
        "SECONDS",
    ]);
    assert!(problems(&entries, &defined).is_empty());
}

#[test]
fn problems_name_the_setting() {
    let text = r#"
[[setting]]
key = "a"
type = "switch"
title = "A"
default = "yes"

[[setting]]
key = "a"
type = "slider"
title = "MISSING"

[[setting]]
key = "c"
type = "choice"
title = "A"
"#;
    let found = problems(&parse(text).unwrap(), &strings(&["A"])).join("\n");
    assert!(
        found.contains("setting 'a' has a default that does not fit a switch"),
        "{found}"
    );
    assert!(found.contains("setting 'a' is declared twice"), "{found}");
    assert!(found.contains("setting 'a' has type 'slider'"), "{found}");
    assert!(found.contains("setting 'a' uses MISSING"), "{found}");
    assert!(
        found.contains("choice setting 'c' has no choices"),
        "{found}"
    );
}

#[test]
fn types_give_each_key_its_type() {
    let types = lua_types("astral.sample", &parse(SCHEMA).unwrap());
    assert!(types.starts_with("---@meta\n"));
    assert!(
        types
            .contains("---@param key \"replace\"\n---@param fallback? boolean\n---@return boolean")
    );
    assert!(types.contains("---@return \"f\"|\"R\""));
    assert!(types.contains("---@param key \"seconds\"\n---@param fallback? number"));
}
