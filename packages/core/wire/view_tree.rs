use serde_json::{Map, Value, json};

use super::children::{NodeRecord, discord_children, discord_parent, node_record, topmost_known};

pub const MAX_DUMP_NODES: usize = 6000;
pub const MAX_DUMP_DEPTH: usize = 64;

fn put_text(fields: &mut Map<String, Value>, key: &str, value: &str) {
    if !value.is_empty() {
        fields.insert(key.to_owned(), json!(value));
    }
}

fn described(id: i32, record: &NodeRecord) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("id".to_owned(), json!(id));
    put_text(&mut fields, "type", &record.kind);
    put_text(&mut fields, "identifier", &record.identifier);
    put_text(&mut fields, "label", &record.label);
    put_text(&mut fields, "text", &record.text);
    fields
}

pub fn node(id: i32) -> Option<Value> {
    let record = node_record(id)?;
    let mut fields = described(id, &record);
    if let Some(parent) = discord_parent(id) {
        fields.insert("parent".to_owned(), json!(parent));
    }
    fields.insert("children".to_owned(), json!(discord_children(id)));
    Some(Value::Object(fields))
}

fn dump_into(id: i32, depth: usize, budget: &mut usize) -> Value {
    *budget = budget.saturating_sub(1);
    let record = node_record(id).unwrap_or_default();
    let mut fields = described(id, &record);
    let children = discord_children(id);
    if depth < MAX_DUMP_DEPTH && !children.is_empty() {
        let mut listed = Vec::with_capacity(children.len());
        for child in children {
            if *budget == 0 {
                fields.insert("truncated".to_owned(), json!(true));
                break;
            }
            listed.push(dump_into(child, depth + 1, budget));
        }
        fields.insert("children".to_owned(), Value::Array(listed));
    }
    Value::Object(fields)
}

pub fn dump(root: Option<i32>) -> Option<Value> {
    let root = root.or_else(topmost_known)?;
    let mut budget = MAX_DUMP_NODES;
    Some(dump_into(root, 0, &mut budget))
}
