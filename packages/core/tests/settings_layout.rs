use std::cell::RefCell;
use std::collections::BTreeSet;

use astral_core::settings::layout::{Source, kind_number, pages, render};
use astral_core::settings::pages::{LAYOUT_ROWS, LAYOUT_SECTIONS, LAYOUT_VALUES};
use serde_json::{Value, json};

#[derive(Default)]
struct Recording {
    values: RefCell<BTreeSet<String>>,
    rows: RefCell<BTreeSet<String>>,
    sections: RefCell<BTreeSet<String>>,
    developer: bool,
}

impl Source for Recording {
    fn value(&self, name: &str) -> Value {
        self.values.borrow_mut().insert(name.to_owned());
        json!(format!("<{name}>"))
    }

    fn rows(&self, name: &str) -> Vec<Value> {
        self.rows.borrow_mut().insert(name.to_owned());
        vec![json!({"key": name})]
    }

    fn section(&self, name: &str) -> Option<Value> {
        self.sections.borrow_mut().insert(name.to_owned());
        Some(json!({"title": name, "rows": [{"key": name}]}))
    }

    fn setting(&self, key: &str) -> bool {
        key == "developer-mode" && self.developer
    }
}

#[test]
fn every_declared_page_uses_only_names_pages_rs_provides() {
    let source = Recording {
        developer: true,
        ..Recording::default()
    };
    for route in pages().keys() {
        render(route, &source).expect(route);
    }
    let known = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<BTreeSet<_>>();
    assert_eq!(*source.values.borrow(), known(&LAYOUT_VALUES));
    assert_eq!(*source.rows.borrow(), known(&LAYOUT_ROWS));
    assert_eq!(*source.sections.borrow(), known(&LAYOUT_SECTIONS));
    for page in pages().values() {
        for row in page.sections.iter().flat_map(|section| &section.rows) {
            assert!(
                !row.insert.is_empty() || kind_number(&row.kind).is_some(),
                "{}: unknown kind {}",
                row.key,
                row.kind
            );
        }
    }
}

#[test]
fn general_page_keeps_its_order_switch_state_and_diagnostics_rows() {
    let page = render("general", &Recording::default()).expect("general page");
    let titles: Vec<&str> = page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| section["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 5);
    assert_eq!(titles[0], "astral");
    assert_eq!(titles[3], "reports");
    let preferences = &page["sections"][1]["rows"];
    assert_eq!(preferences[0]["key"], "safe-mode");
    assert_eq!(preferences[0]["kind"], 1);
    assert_eq!(preferences[0]["on"], false);
    assert_eq!(preferences[1]["subtitle"], "<developer-subtitle>");
    assert_eq!(page["sections"][0]["rows"][0]["icon"], "res://ic_mana_circle_information");
    let diagnostics = |developer| {
        let page = render(
            "general",
            &Recording {
                developer,
                ..Recording::default()
            },
        )
        .unwrap();
        page["sections"][4]["rows"].as_array().unwrap().len()
    };
    assert_eq!(diagnostics(false), 2);
    assert_eq!(diagnostics(true), 2);
}
