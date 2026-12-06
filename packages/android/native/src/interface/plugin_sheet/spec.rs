use serde_json::{Map, Value};

pub type Item = Map<String, Value>;

pub fn items(value: Option<&Value>) -> impl Iterator<Item = &Item> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

pub fn text(item: &Item, key: &str) -> String {
    match item.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn number(item: &Item, key: &str) -> Option<f64> {
    match item.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub fn int(item: &Item, key: &str, default: i32) -> i32 {
    number(item, key).map_or(default, |value| value as i32)
}

pub fn float(item: &Item, key: &str, default: f32) -> f32 {
    number(item, key).map_or(default, |value| value as f32)
}

pub fn flag(item: &Item, key: &str, default: bool) -> bool {
    match item.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) if text.eq_ignore_ascii_case("true") => true,
        Some(Value::String(text)) if text.eq_ignore_ascii_case("false") => false,
        _ => default,
    }
}

pub fn kind(item: &Item) -> String {
    text(item, "type")
}

fn is_label(kind: &str) -> bool {
    kind == "text" || kind == "heading"
}

fn shape_of(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Array(array)) => array.iter().map(|value| shape_of(Some(value))).collect(),
        Some(Value::Object(object)) => {
            let kind = kind(object);
            let label = is_label(&kind);
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            let mut shape = Map::new();
            for key in keys {
                let skipped = (label && (key == "text" || key == "color"))
                    || (kind == "input" && key == "value");
                if !skipped {
                    shape.insert(key.clone(), shape_of(object.get(key)));
                }
            }
            Value::Object(shape)
        }
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

pub fn shape(spec: &Item) -> String {
    Value::Array(vec![
        shape_of(spec.get("header")),
        shape_of(spec.get("items")),
        shape_of(spec.get("footer")),
    ])
    .to_string()
}

/// The header's spec as text, to tell whether an update changed it. A keyed
/// input keeps what was typed in it, so its `value` doesn't count.
pub fn header(spec: &Item) -> String {
    fn without_kept_values(value: &mut Value) {
        match value {
            Value::Array(entries) => entries.iter_mut().for_each(without_kept_values),
            Value::Object(item) => {
                if kind(item) == "input" && !text(item, "key").is_empty() {
                    item.remove("value");
                }
                item.values_mut().for_each(without_kept_values);
            }
            _ => {}
        }
    }
    let mut header = spec.get("header").cloned().unwrap_or(Value::Null);
    without_kept_values(&mut header);
    header.to_string()
}

fn collect_labels<'a>(value: Option<&'a Value>, into: &mut Vec<&'a Item>) {
    for item in items(value) {
        if is_label(&kind(item)) {
            into.push(item);
        }
        collect_labels(item.get("items"), into);
    }
}

pub fn labels(spec: &Item) -> Vec<&Item> {
    let mut labels = Vec::new();
    collect_labels(spec.get("header"), &mut labels);
    collect_labels(spec.get("items"), &mut labels);
    collect_labels(spec.get("footer"), &mut labels);
    labels
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Item, header, labels, shape};

    fn spec(value: &serde_json::Value) -> Item {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn shape_ignores_label_text_and_input_values() {
        let first = spec(&json!({
            "items": [
                { "type": "text", "text": "one", "color": "muted" },
                { "type": "input", "value": "a", "key": "k" },
            ]
        }));
        let second = spec(&json!({
            "items": [
                { "color": 1, "type": "text", "text": "two" },
                { "key": "k", "type": "input", "value": "b" },
            ]
        }));
        assert_eq!(shape(&first), shape(&second));
    }

    #[test]
    fn labels_walk_nested_groups_in_order() {
        let value = spec(&json!({
            "header": [{ "type": "heading", "text": "h" }],
            "items": [{ "type": "row", "items": [{ "type": "text", "text": "t" }] }],
        }));
        let found: Vec<String> = labels(&value)
            .iter()
            .map(|item| super::text(item, "text"))
            .collect();
        assert_eq!(found, ["h", "t"]);
    }

    #[test]
    fn header_ignores_what_was_typed_into_keyed_inputs() {
        let typed = |text: &str| {
            spec(&json!({
                "header": [{ "type": "input", "key": "query", "value": text, "placeholder": "Search" }],
                "items": [{ "type": "text", "text": text }],
            }))
        };
        assert_eq!(header(&typed("a")), header(&typed("ab")));
        let unkeyed = spec(&json!({ "header": [{ "type": "input", "value": "a" }] }));
        let changed = spec(&json!({ "header": [{ "type": "input", "value": "b" }] }));
        assert_ne!(header(&unkeyed), header(&changed));
        let placeholder = spec(&json!({
            "header": [{ "type": "input", "key": "query", "value": "a", "placeholder": "Other" }],
        }));
        assert_ne!(header(&typed("a")), header(&placeholder));
    }
}
