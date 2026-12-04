use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

const RELOAD_INTERVAL: Duration = Duration::from_secs(1);
const FAMILY_PREFIX: &str = "ggsans-";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Face {
    pub name: String,
    pub file: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Replacement {
    pub face: Face,
    pub weight: u16,
    pub italic: bool,
}

struct Loaded {
    checked: Option<Instant>,
    ready: bool,
    pack: String,
    faces: BTreeMap<String, Face>,
}

static LOADED: Mutex<Loaded> = Mutex::new(Loaded {
    checked: None,
    ready: false,
    pack: String::new(),
    faces: BTreeMap::new(),
});

pub fn weight_of(style: &str) -> (&'static str, u16) {
    match style.trim_end_matches("Italic") {
        "ExtraBold" => ("extrabold", 800),
        "Bold" => ("bold", 700),
        "Semibold" => ("semibold", 600),
        "Medium" => ("medium", 500),
        _ => ("normal", 400),
    }
}

pub fn requested_style(requested: &str) -> Option<&str> {
    let name = requested.rsplit('/').next().unwrap_or(requested);
    let name = name.split_once('.').map_or(name, |(stem, _)| stem);
    name.strip_prefix(FAMILY_PREFIX)
}

#[cfg(feature = "graphics")]
fn postscript_name(file: &str) -> Option<String> {
    let data = std::fs::read(file).ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    face.names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .find_map(|name| name.to_string())
}

#[cfg(not(feature = "graphics"))]
fn postscript_name(_: &str) -> Option<String> {
    None
}

pub fn faces_of(spec: &Value) -> BTreeMap<String, Face> {
    let Some(listed) = spec.get("faces").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    listed
        .iter()
        .filter_map(|(weight, face)| {
            let file = face.get("file").and_then(Value::as_str).unwrap_or_default().to_owned();
            let name = if file.is_empty() {
                face.get("name").and_then(Value::as_str).unwrap_or_default().to_owned()
            } else {
                postscript_name(&file).unwrap_or_default()
            };
            (!name.is_empty() || !file.is_empty()).then(|| (weight.clone(), Face { name, file }))
        })
        .collect()
}

fn current_faces(spec: impl FnOnce() -> String) -> BTreeMap<String, Face> {
    let mut loaded = LOADED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let fresh = loaded.ready && loaded.checked.is_some_and(|checked| checked.elapsed() < RELOAD_INTERVAL);
    if fresh {
        return loaded.faces.clone();
    }
    loaded.checked = Some(Instant::now());
    let spec: Value = serde_json::from_str(&spec()).unwrap_or(Value::Null);
    loaded.ready = spec.get("ready").and_then(Value::as_bool).unwrap_or(false);
    let pack = spec.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    if pack != loaded.pack {
        loaded.faces = faces_of(&spec);
        loaded.pack = pack;
    }
    loaded.faces.clone()
}

pub fn pick(faces: &BTreeMap<String, Face>, requested: &str) -> Option<Replacement> {
    let style = requested_style(requested)?;
    let (weight, value) = weight_of(style);
    let face = faces.get(weight).or_else(|| faces.get("normal"))?.clone();
    Some(Replacement {
        face,
        weight: value,
        italic: style.ends_with("Italic"),
    })
}

pub fn replacement(requested: &str) -> Option<Replacement> {
    requested_style(requested)?;
    pick(&current_faces(super::font_faces), requested)
}

pub fn replacement_line(requested: &str) -> String {
    replacement(requested).map_or_else(String::new, |found| {
        format!(
            "{}\t{}\t{}\t{}",
            found.face.name,
            found.face.file,
            found.weight,
            u8::from(found.italic)
        )
    })
}
