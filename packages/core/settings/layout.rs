use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::support::translations::tr;

const SOURCE: &str = include_str!("pages.toml");
const TRANSLATED_PREFIX: &str = "ASTRAL_";
const PROVIDED_PREFIX: char = '@';
const ICON_PREFIX: &str = "ic_";

#[derive(Deserialize)]
pub struct Page {
    pub title: String,
    #[serde(default)]
    pub sections: Vec<Section>,
}

#[derive(Deserialize)]
pub struct Section {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub insert: String,
    #[serde(default)]
    pub rows: Vec<Row>,
}

#[derive(Deserialize)]
pub struct Row {
    #[serde(default)]
    pub insert: String,
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub on: String,
}

pub trait Source {
    fn value(&self, name: &str) -> Value;
    fn rows(&self, name: &str) -> Vec<Value>;
    fn section(&self, name: &str) -> Option<Value>;
    fn setting(&self, key: &str) -> bool;
}

pub fn pages() -> &'static HashMap<String, Page> {
    static PAGES: OnceLock<HashMap<String, Page>> = OnceLock::new();
    PAGES.get_or_init(|| toml::from_str(SOURCE).unwrap_or_else(|error| panic!("settings/pages.toml: {error}")))
}

pub fn kind_number(kind: &str) -> Option<i64> {
    match kind {
        "link" => Some(0),
        "switch" => Some(1),
        "info" => Some(2),
        "selected" => Some(4),
        "choice" => Some(5),
        "number" => Some(6),
        "action" => Some(7),
        _ => None,
    }
}

fn text(source: &dyn Source, raw: &'static str) -> Value {
    if let Some(name) = raw.strip_prefix(PROVIDED_PREFIX) {
        return source.value(name);
    }
    if raw.starts_with(TRANSLATED_PREFIX) {
        return json!(tr(raw));
    }
    json!(raw)
}

fn icon(raw: &str) -> String {
    if raw.starts_with(ICON_PREFIX) {
        format!("res://{raw}")
    } else {
        raw.to_owned()
    }
}

fn declared_row(source: &dyn Source, row: &'static Row) -> Value {
    let kind = kind_number(&row.kind).unwrap_or(0);
    let mut built = json!({"key": row.key, "title": text(source, &row.title), "icon": icon(&row.icon), "kind": kind});
    if !row.subtitle.is_empty() {
        built["subtitle"] = text(source, &row.subtitle);
    }
    if !row.detail.is_empty() {
        built["detail"] = text(source, &row.detail);
    }
    if row.kind == "switch" {
        built["on"] = if row.on.is_empty() {
            json!(source.setting(&row.key))
        } else {
            text(source, &row.on)
        };
    }
    built
}

fn rows(source: &dyn Source, declared: &'static [Row]) -> Vec<Value> {
    declared
        .iter()
        .filter(|row| row.when.is_empty() || source.setting(&row.when))
        .flat_map(|row| {
            if row.insert.is_empty() {
                vec![declared_row(source, row)]
            } else {
                source.rows(&row.insert)
            }
        })
        .filter(Value::is_object)
        .collect()
}

pub fn render(route: &str, source: &dyn Source) -> Option<Value> {
    let page = pages().get(route)?;
    let sections: Vec<Value> = page
        .sections
        .iter()
        .filter_map(|section| {
            if !section.insert.is_empty() {
                return source.section(&section.insert);
            }
            let built = rows(source, &section.rows);
            (!built.is_empty()).then(|| json!({"title": text(source, &section.title), "rows": built}))
        })
        .filter(|section| section["rows"].as_array().is_some_and(|rows| !rows.is_empty()))
        .collect();
    Some(json!({"title": text(source, &page.title), "sections": sections}))
}
