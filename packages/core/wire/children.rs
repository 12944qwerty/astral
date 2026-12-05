use super::fast_map::HashMap;
use super::tag::Op;
use std::sync::Mutex;

use super::cursor::Cursor;
use super::format::{Span, child, property_cursor, wire_scan};
use super::out::Out;
use super::properties;
use super::tag::Tag;

const MAX_LIST_CHILDREN: usize = 1 << 16;
const EMPTY: i32 = 0;
const MAX_REMOVED: usize = 1 << 16;
const MAX_RECORDS: usize = 1 << 16;
const MAX_RECORD_TEXT: usize = 160;
const KIND_OFFSET: usize = 5;
const MAX_KIND: usize = 16;

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct NodeRecord {
    pub kind: String,
    pub identifier: String,
    pub label: String,
    pub text: String,
}

fn clipped(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    match text.char_indices().nth(MAX_RECORD_TEXT) {
        Some((cut, _)) => text[..cut].to_owned(),
        None => text.into_owned(),
    }
}

fn created_kind(bytes: &[u8], span: &Span) -> String {
    let mut cursor = Cursor::new(bytes, span.start + KIND_OFFSET);
    let length = cursor.read16() as usize;
    if length >= MAX_KIND {
        return String::new();
    }
    cursor.take(length).map(clipped).unwrap_or_default()
}

fn note_strings(record: &mut NodeRecord, bytes: &[u8], span: &Span) {
    let wanted = properties::current();
    let (mut cursor, count) = property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if tag != Tag::String as u8 {
            cursor.skip_value(tag, 0);
            continue;
        }
        let length = cursor.read32() as usize;
        let Some(value) = cursor.take(length) else { break };
        let field = match property {
            id if id == wanted.accessibility_id => &mut record.identifier,
            id if id == wanted.accessibility_label => &mut record.label,
            id if id == wanted.text => &mut record.text,
            _ => continue,
        };
        *field = clipped(value);
    }
}

#[derive(Default)]
struct Lists {
    children: HashMap<i32, Vec<i32>>,
    parents: HashMap<i32, i32>,
    records: HashMap<i32, NodeRecord>,
}

impl Lists {
    fn get(&self, parent: &i32) -> Option<&Vec<i32>> {
        self.children.get(parent)
    }

    fn insert(&mut self, parent: i32, children: Vec<i32>) {
        self.remove(&parent);
        for child in &children {
            self.parents.insert(*child, parent);
        }
        self.children.insert(parent, children);
    }

    fn remove(&mut self, parent: &i32) {
        let Some(children) = self.children.remove(parent) else { return };
        for child in children {
            if self.parents.get(&child) == Some(parent) {
                self.parents.remove(&child);
            }
        }
    }

    fn remove_subtree(&mut self, root: i32, removed: &mut Vec<i32>) {
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            if removed.len() >= MAX_REMOVED {
                return;
            }
            self.records.remove(&node);
            let Some(children) = self.children.remove(&node) else { continue };
            for child in children {
                if self.parents.get(&child) == Some(&node) {
                    self.parents.remove(&child);
                    removed.push(child);
                    pending.push(child);
                }
            }
        }
    }

    fn clear(&mut self) {
        self.children.clear();
        self.parents.clear();
        self.records.clear();
    }

    fn record(&mut self, bytes: &[u8], span: &Span, created: bool) {
        if created {
            if self.records.len() >= MAX_RECORDS {
                return;
            }
            let mut record = NodeRecord {
                kind: created_kind(bytes, span),
                ..NodeRecord::default()
            };
            note_strings(&mut record, bytes, span);
            self.records.insert(span.id, record);
        } else if let Some(record) = self.records.get_mut(&span.id) {
            note_strings(record, bytes, span);
        }
    }
}

static REMOVED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

pub fn removed_descendants() -> Vec<i32> {
    REMOVED.lock().map(|removed| removed.clone()).unwrap_or_default()
}

static LISTS: Mutex<Option<Lists>> = Mutex::new(None);

fn with_lists<T>(work: impl FnOnce(&mut Lists) -> T) -> Option<T> {
    let mut lists = LISTS.lock().ok()?;
    Some(work(lists.get_or_insert_with(Lists::default)))
}

fn children_at(bytes: &[u8], span: &Span) -> Vec<i32> {
    (0..span.child_count).map(|position| child(bytes, span, position)).collect()
}

pub fn apply_edits(bytes: &[u8], span: &Span, previous: &[i32]) -> Option<Vec<i32>> {
    let mut cursor = Cursor::new(bytes, span.start + 5);
    let edits = cursor.read32();
    let mut children = Vec::with_capacity(previous.len() + 16);
    let mut position = 0usize;
    for _ in 0..edits {
        if cursor.failed() {
            return None;
        }
        let keep = cursor.read32() as usize;
        let drop = cursor.read32() as usize;
        let added = cursor.read32() as usize;
        let remaining = previous.len() - position;
        if keep > remaining || drop > remaining - keep || added > MAX_LIST_CHILDREN {
            return None;
        }
        let inserted = cursor.take(added * 4)?;
        children.extend_from_slice(&previous[position..position + keep]);
        position += keep + drop;
        children.extend(inserted.as_chunks::<4>().0.iter().map(|id| i32::from_le_bytes(*id)));
    }
    if cursor.failed() || children.len() + (previous.len() - position) > MAX_LIST_CHILDREN {
        return None;
    }
    children.extend_from_slice(&previous[position..]);
    Some(children)
}

fn note(lists: &mut Lists, bytes: &[u8], span: &Span) -> Option<Vec<i32>> {
    match Op::parse(span.op) {
        Some(Op::Create) => {
            lists.remove(&span.id);
            lists.record(bytes, span, true);
        }
        Some(Op::Update) => {
            lists.record(bytes, span, false);
        }
        Some(Op::SetChildren) if span.id != EMPTY => {
            lists.insert(span.id, children_at(bytes, span));
        }
        Some(Op::Remove) => {
            let mut descendants = Vec::new();
            for removed in children_at(bytes, span) {
                lists.remove_subtree(removed, &mut descendants);
                lists.parents.remove(&removed);
                lists.records.remove(&removed);
            }
            if let Ok(mut batch) = REMOVED.lock() {
                batch.extend(descendants);
            }
        }
        Some(Op::EditChildren) => {
            let previous = lists.get(&span.id).map(Vec::as_slice).unwrap_or(&[]);
            match apply_edits(bytes, span, previous) {
                Some(children) => {
                    if span.id != EMPTY {
                        lists.insert(span.id, children.clone());
                    }
                    return Some(children);
                }
                None => {
                    lists.remove(&span.id);
                }
            }
        }
        _ => {}
    }
    None
}

fn put_children(out: &mut Out, parent: i32, children: &[i32]) {
    out.put_children(parent, children);
}

#[unsafe(export_name = "wireExpandChildEdits")]
pub unsafe extern "C" fn wire_expand_child_edits(
    bytes: *const u8,
    length: usize,
    spans: *mut Span,
    count: *mut usize,
    new_length: *mut usize,
) -> *mut u8 {
    if bytes.is_null() || spans.is_null() || count.is_null() || new_length.is_null() {
        return core::ptr::null_mut();
    }
    let data = unsafe { core::slice::from_raw_parts(bytes, length) };
    let scanned = unsafe { core::slice::from_raw_parts(spans, *count) };
    let mut out = Out::default();
    let mut copied = 0;
    let mut expanded = false;
    if let Ok(mut batch) = REMOVED.lock() {
        batch.clear();
    }
    with_lists(|lists| {
        for span in scanned {
            let Some(children) = note(lists, &data[..span.end], span) else {
                continue;
            };
            out.put(&data[copied..span.start]);
            put_children(&mut out, span.id, &children);
            copied = span.end;
            expanded = true;
        }
    });
    if !expanded {
        out.discard();
        return core::ptr::null_mut();
    }
    out.put(&data[copied..]);
    if out.failed != 0 || unsafe { wire_scan(out.bytes, out.length, spans, count) } != 0 {
        out.discard();
        unsafe { wire_scan(bytes, length, spans, count) };
        return core::ptr::null_mut();
    }
    unsafe { *new_length = out.length };
    out.bytes
}

fn descendant_count(lists: &Lists, top: i32) -> usize {
    let mut count = 0;
    let mut pending = vec![top];
    while let Some(node) = pending.pop() {
        if let Some(children) = lists.children.get(&node) {
            count += children.len();
            pending.extend(children.iter().copied());
        }
    }
    count
}

pub fn topmost_known() -> Option<i32> {
    with_lists(|lists| {
        let mut tops = super::fast_map::HashSet::default();
        for parent in lists.children.keys() {
            let mut node = *parent;
            let mut steps = 0;
            while let Some(above) = lists.parents.get(&node).copied() {
                node = above;
                steps += 1;
                if steps > MAX_LIST_CHILDREN {
                    break;
                }
            }
            tops.insert(node);
        }
        tops.into_iter().max_by_key(|top| descendant_count(lists, *top))
    })
    .flatten()
}

pub fn node_record(id: i32) -> Option<NodeRecord> {
    with_lists(|lists| lists.records.get(&id).cloned()).flatten()
}

pub fn discord_parent(id: i32) -> Option<i32> {
    with_lists(|lists| lists.parents.get(&id).copied()).flatten()
}

pub fn discord_children(parent: i32) -> Vec<i32> {
    with_lists(|lists| lists.get(&parent).cloned()).flatten().unwrap_or_default()
}

#[unsafe(export_name = "wireDiscordChildren")]
pub unsafe extern "C" fn wire_discord_children(parent: i32, children: *mut *const i32) -> u32 {
    with_lists(|lists| match lists.get(&parent) {
        Some(list) if !children.is_null() => {
            unsafe { *children = list.as_ptr() };
            list.len() as u32
        }
        _ => 0,
    })
    .unwrap_or(0)
}

#[unsafe(export_name = "wireDiscordParent")]
pub extern "C" fn wire_discord_parent(id: i32) -> i32 {
    with_lists(|lists| lists.parents.get(&id).copied().unwrap_or(0)).unwrap_or(0)
}

#[unsafe(export_name = "wireResetChildLists")]
pub extern "C" fn wire_reset_child_lists() {
    with_lists(Lists::clear);
}
