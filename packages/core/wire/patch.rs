use super::fast_map::HashMap;
use super::tag::{Op, Tag};
use core::ffi::{c_char, c_int};
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::abi::{
    AstralNodePatch, AstralPatchTarget, Callback, PATCH_BACKGROUND, PATCH_BORDER, PATCH_GRADIENT, PATCH_HIDDEN, PATCH_LABEL_COLOR,
    PATCH_LABEL_TEXT, PATCH_LABEL_TINT, PATCH_MARGIN, PATCH_OPACITY, PATCH_PADDING, PATCH_RADIUS, PATCH_REVERSE, PATCH_SEE_THROUGH,
    PATCH_SELECTABLE, PATCH_SIZE_SCALE, PATCH_TEXT_COLOR, PATCH_TEXT_SCALE, current_channel, wire_message_author, wire_row_message,
};
use super::cursor::Cursor;
use super::format::{Span, batch_of, child, spans_of, type_is, wire_child_list, wire_creation};
use super::ids::parse_id;
use super::out::{AstralWireBuffer, Out};
use super::properties::{self, AstralWireProperties};

pub type NodePatcher = unsafe extern "C" fn(*const AstralPatchTarget, *mut AstralNodePatch) -> c_int;

const MAX_PREFIXES: usize = 128;
const MAX_PREFIX_LENGTH: usize = 96;
const PATCHED_CAPACITY: usize = 4096;
const ORDER_SLACK: usize = 4;
const SEEN_CAPACITY: usize = 4096;
const RAW_CAPACITY: usize = 40;
const PATCH_PROPS: usize = Slot::ALL.len();
const VOICE_MESSAGE: &[u8] = b"Record Voice Message";
const COMPOSER_SEND: &[u8] = b"send";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Background,
    Radius,
    Opacity,
    Padding,
    Margin,
    BorderColor,
    BorderWidth,
    TextColor,
    Width,
    Height,
    Clip,
    Gradient,
    Flex,
    MinWidth,
    Hidden,
}

impl Slot {
    const ALL: [Slot; 15] = [
        Slot::Background,
        Slot::Radius,
        Slot::Opacity,
        Slot::Padding,
        Slot::Margin,
        Slot::BorderColor,
        Slot::BorderWidth,
        Slot::TextColor,
        Slot::Width,
        Slot::Height,
        Slot::Clip,
        Slot::Gradient,
        Slot::Flex,
        Slot::MinWidth,
        Slot::Hidden,
    ];

    const fn index(self) -> usize {
        self as usize
    }

    const fn bit(self) -> u32 {
        1 << self as u32
    }

    const fn property(self, properties: &AstralWireProperties) -> u16 {
        match self {
            Slot::Background => properties.background,
            Slot::Radius => properties.radius,
            Slot::Opacity => properties.opacity,
            Slot::Padding => properties.padding,
            Slot::Margin => properties.margin,
            Slot::BorderColor => properties.border_color,
            Slot::BorderWidth => properties.border_width,
            Slot::TextColor => properties.color,
            Slot::Width => properties.width,
            Slot::Height => properties.height,
            Slot::Clip => properties.clip,
            Slot::Flex => properties.flex,
            Slot::MinWidth => properties.min_width,
            Slot::Hidden => properties.hidden,
            Slot::Gradient => properties.background_gradient,
        }
    }
}
const SCALED_CAPACITY: usize = 2048;
const LABEL_DEPTH: u32 = 3;
const LABEL_NODES: usize = 32;
const LABELED_CAPACITY: usize = 1024;
const LABEL_FIELDS: u32 = PATCH_LABEL_TEXT | PATCH_LABEL_COLOR | PATCH_LABEL_TINT;
const SCALE_DEPTH: u32 = 8;
const SCALE_NODES: usize = 256;
const OWNER_DEPTH: usize = 32;
const WRAPPER_DEPTH: usize = 4;
pub const IDENTIFIER_LENGTH: usize = 128;
pub const TYPE_LENGTH: usize = 16;

#[derive(Clone, Default)]
struct RawProp {
    tag: u8,
    value: Vec<u8>,
}

#[derive(Clone, Default)]
struct Patched {
    checked: Option<bool>,
    identifier: Vec<u8>,
    kind: Vec<u8>,
    applied: u32,
    originals: [Option<RawProp>; PATCH_PROPS],
    see_through: Vec<i32>,
    background: u32,
    cleared: bool,
    written: Option<AstralNodePatch>,
}

struct ScaledText {
    owner: i32,
    base: Option<f64>,
    scaled: bool,
    scale: f64,
    selectable: bool,
}

#[derive(Default)]
struct Labeled {
    owner: i32,
    image: bool,
    text: Option<RawProp>,
    color: Option<RawProp>,
    applied: bool,
}

#[derive(Default)]
struct State {
    prefixes: Vec<Vec<u8>>,
    patched: HashMap<i32, Patched>,
    seen: HashMap<i32, Patched>,
    scaled: HashMap<i32, ScaledText>,
    labeled: HashMap<i32, Labeled>,
    wrappers: HashMap<i32, Vec<(i32, Patched)>>,
    orphaned: HashMap<i32, Patched>,
    known_wrappers: HashMap<i32, Patched>,
    busy_nodes: Vec<i32>,
    refresh_all: bool,
    anchors: HashMap<i32, Vec<u8>>,
    order: std::collections::VecDeque<i32>,
}

fn make_room(state: &mut State, keep: i32) {
    if state.patched.contains_key(&keep) {
        return;
    }
    while state.patched.len() >= PATCHED_CAPACITY {
        let Some(oldest) = state.order.pop_front() else { break };
        if oldest != keep {
            state.patched.remove(&oldest);
        }
    }
}

fn insert_patched(state: &mut State, id: i32, patched: Patched) {
    make_room(state, id);
    if !state.patched.contains_key(&id) {
        state.order.push_back(id);
        if state.order.len() > PATCHED_CAPACITY * ORDER_SLACK {
            let live: super::fast_map::HashSet<i32> = state.patched.keys().copied().collect();
            state.order.retain(|node| live.contains(node));
        }
    }
    state.patched.insert(id, patched);
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn forget_nodes(state: &mut State, gone: &super::fast_map::HashSet<i32>) {
    if gone.is_empty() {
        return;
    }
    for removed in gone {
        orphan_wrappers(state, *removed);
    }
    state.patched.retain(|id, _| !gone.contains(id));
    state.seen.retain(|id, _| !gone.contains(id));
    state.scaled.retain(|id, text| !gone.contains(id) && !gone.contains(&text.owner));
    state.anchors.retain(|id, _| !gone.contains(id));
    state.labeled.retain(|id, _| !gone.contains(id));
    state.known_wrappers.retain(|id, _| !gone.contains(id));
}

fn removed_in(bytes: *const u8, spans: &[Span]) -> super::fast_map::HashSet<i32> {
    let mut gone: super::fast_map::HashSet<i32> = super::children::removed_descendants().into_iter().collect();
    for span in spans.iter().filter(|span| span.op == Op::Remove) {
        let data = batch_of(bytes, span);
        gone.extend((0..span.child_count).map(|position| child(data, span, position)));
    }
    gone
}
static PATCHER: Callback = Callback::new();
static REFRESH_BUSY: AtomicBool = AtomicBool::new(false);

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> Option<T> {
    let mut state = STATE.lock().ok()?;
    Some(work(state.get_or_insert_with(State::default)))
}

#[unsafe(export_name = "wireMarkRefreshBusy")]
pub extern "C" fn wire_mark_refresh_busy() {
    REFRESH_BUSY.store(true, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_take_refresh_busy() -> c_int {
    c_int::from(REFRESH_BUSY.swap(false, Ordering::Relaxed))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_set_node_patcher(patcher: Option<NodePatcher>) {
    PATCHER.set(patcher);
}

pub unsafe fn c_strings(list: *const *const c_char, count: usize, limit: usize, max_length: usize) -> Vec<Vec<u8>> {
    if list.is_null() {
        return Vec::new();
    }
    unsafe { core::slice::from_raw_parts(list, count) }
        .iter()
        .filter(|text| !text.is_null())
        .map(|text| unsafe { core::ffi::CStr::from_ptr(*text) }.to_bytes().to_vec())
        .filter(|text| !text.is_empty() && text.len() < max_length)
        .take(limit)
        .collect()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_set_patch_prefixes(prefixes: *const *const c_char, count: usize) {
    let prefixes = unsafe { c_strings(prefixes, count, MAX_PREFIXES, MAX_PREFIX_LENGTH) };
    TEXT_SUFFIXES.store(
        prefixes.iter().any(|prefix| within_inner(prefix).starts_with(TEXT_SUFFIX_PREFIX)),
        core::sync::atomic::Ordering::Relaxed,
    );
    SOURCES.store(
        prefixes.iter().any(|prefix| within_inner(prefix).starts_with(SOURCE_PREFIX)),
        core::sync::atomic::Ordering::Relaxed,
    );
    let promoted = with_state(|state| {
        state.prefixes = prefixes;
        promote_seen(state)
    })
    .unwrap_or(false);
    if promoted {
        with_state(|state| state.refresh_all = true);
        wire_mark_refresh_busy();
    }
}

fn retry_later(state: &mut State, id: i32) {
    if !state.busy_nodes.contains(&id) {
        state.busy_nodes.push(id);
    }
    wire_mark_refresh_busy();
}

fn note_known_anchors(state: &mut State) {
    let known: Vec<(i32, Vec<u8>)> = state
        .seen
        .iter()
        .map(|(id, seen)| (*id, seen.identifier.clone()))
        .chain(state.patched.iter().map(|(id, patched)| (*id, patched.identifier.clone())))
        .collect();
    for (id, identifier) in known {
        note_anchor(state, id, &identifier);
    }
}

fn promote_seen(state: &mut State) -> bool {
    note_known_anchors(state);
    let matching: Vec<(i32, Option<Vec<u8>>)> = state
        .seen
        .iter()
        .filter_map(|(id, seen)| {
            if key_offset(&state.prefixes, &seen.identifier).is_some() {
                return Some((*id, None));
            }
            within_identifier(state, core::ptr::null(), &[], *id, &seen.identifier).map(|scoped| (*id, Some(scoped)))
        })
        .collect();
    let mut promoted = false;
    for (id, scoped) in matching {
        if let Some(mut seen) = state.seen.remove(&id) {
            if let Some(scoped) = scoped {
                seen.identifier = scoped;
            }
            insert_patched(state, id, seen);
            promoted = true;
        }
    }
    promoted
}

#[unsafe(export_name = "wirePatchingActive")]
pub extern "C" fn wire_patching_active() -> c_int {
    let prefixes = with_state(|state| !state.prefixes.is_empty()).unwrap_or(false);
    c_int::from(PATCHER.get::<NodePatcher>().is_some() && prefixes)
}

pub fn message_of_identifier(identifier: &[u8]) -> u64 {
    if !identifier.starts_with(b"message.") {
        return 0;
    }
    identifier
        .iter()
        .position(|byte| *byte == b':')
        .map_or(0, |colon| parse_id(&identifier[colon + 1..]))
}

#[unsafe(export_name = "wireMessageOfIdentifier")]
pub unsafe extern "C" fn wire_message_of_identifier(identifier: *const c_char) -> u64 {
    if identifier.is_null() {
        return 0;
    }
    message_of_identifier(unsafe { core::ffi::CStr::from_ptr(identifier) }.to_bytes())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_message_of(identifier: *const c_char) -> u64 {
    unsafe { wire_message_of_identifier(identifier) }
}

pub fn read_identifier<'a>(bytes: &'a [u8], span: &Span) -> Option<(&'a [u8], &'a [u8])> {
    let accessibility = properties::current().accessibility_id;
    let mut cursor = Cursor::new(bytes, span.start + 5);
    let type_length = cursor.read16() as usize;
    if type_length >= TYPE_LENGTH {
        return None;
    }
    let kind = cursor.take(type_length)?;
    let count = cursor.read16();
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == accessibility && tag == Tag::String {
            let length = cursor.read32() as usize;
            if length >= IDENTIFIER_LENGTH {
                return None;
            }
            return Some((cursor.take(length)?, kind));
        }
        cursor.skip_value(tag, 0);
    }
    None
}

pub const LABEL_PREFIX: &[u8] = b"label:";
pub const TEXT_SUFFIX_PREFIX: &[u8] = b"text<:";
pub const SOURCE_PREFIX: &[u8] = b"source:";
pub const WITHIN_PREFIX: &[u8] = b"within:";
const WITHIN_SEPARATOR: u8 = 0x1d;
const WITHIN_DEPTH: usize = 8;
const MAX_ANCHORS: usize = 64;

static TEXT_SUFFIXES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static SOURCES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn within_inner(prefix: &[u8]) -> &[u8] {
    within_parts(prefix).map_or(prefix, |(_, inner)| inner)
}

fn within_parts(prefix: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = prefix.strip_prefix(WITHIN_PREFIX)?;
    let split = rest.iter().position(|byte| *byte == WITHIN_SEPARATOR)?;
    Some((&rest[..split], &rest[split + 1..]))
}

fn within_anchors(prefixes: &[Vec<u8>]) -> Vec<&[u8]> {
    prefixes
        .iter()
        .filter_map(|prefix| within_parts(prefix))
        .map(|(anchor, _)| anchor)
        .collect()
}

fn note_anchor(state: &mut State, node: i32, identifier: &[u8]) {
    if within_anchors(&state.prefixes).contains(&identifier) {
        if state.anchors.len() >= MAX_ANCHORS {
            state.anchors.clear();
        }
        state.anchors.insert(node, identifier.to_vec());
    }
}

fn within_parent(bytes: *const u8, spans: &[Span], node: i32) -> i32 {
    let parent = unsafe { super::format::wire_parent_of(bytes, spans.as_ptr(), spans.len(), node) };
    if parent > 0 {
        return parent;
    }
    let edited = super::format::edited_parent_of(bytes, spans.as_ptr(), spans.len(), node);
    if edited > 0 {
        return edited;
    }
    super::children::wire_discord_parent(node)
}

fn within_identifier(state: &State, bytes: *const u8, spans: &[Span], node: i32, identifier: &[u8]) -> Option<Vec<u8>> {
    if state.anchors.is_empty() {
        return None;
    }
    let mut current = node;
    for _ in 0..WITHIN_DEPTH {
        current = within_parent(bytes, spans, current);
        if current <= 0 {
            return None;
        }
        if let Some(anchor) = state.anchors.get(&current) {
            let scoped = [WITHIN_PREFIX, anchor, &[WITHIN_SEPARATOR], identifier].concat();
            return key_offset(&state.prefixes, &scoped).is_some().then_some(scoped);
        }
    }
    None
}

fn source_identifier(source: &[u8]) -> Vec<u8> {
    let room = IDENTIFIER_LENGTH - SOURCE_PREFIX.len() - 1;
    [SOURCE_PREFIX, &source[..source.len().min(room)]].concat()
}

fn reversed_text_identifier(text: &[u8]) -> Option<Vec<u8>> {
    (text.len() + TEXT_SUFFIX_PREFIX.len() < IDENTIFIER_LENGTH)
        .then(|| TEXT_SUFFIX_PREFIX.iter().copied().chain(text.iter().rev().copied()).collect())
}
pub const LABEL_END: u8 = 0x1f;

fn patch_identifier<'a>(bytes: &'a [u8], span: &Span) -> Option<(Vec<u8>, &'a [u8])> {
    let properties = properties::current();
    let mut cursor = Cursor::new(bytes, span.start + 5);
    let type_length = cursor.read16() as usize;
    if type_length >= TYPE_LENGTH {
        return None;
    }
    let kind = cursor.take(type_length)?;
    let count = cursor.read16();
    let mut label = None;
    let mut text = None;
    let mut source = None;
    let wants_text = kind == b"text" && TEXT_SUFFIXES.load(core::sync::atomic::Ordering::Relaxed);
    let source_property = match kind {
        b"image" | b"player" if SOURCES.load(core::sync::atomic::Ordering::Relaxed) => Some(properties.uri),
        b"lottie" if SOURCES.load(core::sync::atomic::Ordering::Relaxed) => Some(properties.src),
        _ => None,
    };
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if wants_text && tag == Tag::String && property == properties.text {
            let length = cursor.read32() as usize;
            text = Some(cursor.take(length)?);
            continue;
        }
        if tag == Tag::String && Some(property) == source_property {
            let length = cursor.read32() as usize;
            source = Some(cursor.take(length)?);
            continue;
        }
        if tag == Tag::String && (property == properties.accessibility_id || property == properties.accessibility_label) {
            let length = cursor.read32() as usize;
            let text = cursor.take(length)?;
            if property == properties.accessibility_id {
                return (length < IDENTIFIER_LENGTH).then(|| (text.to_vec(), kind));
            }
            label = Some(text);
            continue;
        }
        cursor.skip_value(tag, 0);
    }
    if let Some(label) = label.filter(|label| label.len() + LABEL_PREFIX.len() + 1 < IDENTIFIER_LENGTH) {
        return Some(([LABEL_PREFIX, label, &[LABEL_END]].concat(), kind));
    }
    if let Some(source) = source {
        return Some((source_identifier(source), kind));
    }
    reversed_text_identifier(text?).map(|identifier| (identifier, kind))
}

fn copy_c(text: &[u8], out: *mut c_char, capacity: usize) {
    let length = text.len().min(capacity - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), out.cast::<u8>(), length);
        *out.add(length) = 0;
    }
}

#[unsafe(export_name = "wireReadIdentifier")]
pub unsafe extern "C" fn wire_read_identifier(bytes: *const u8, span: *const Span, identifier: *mut c_char, kind: *mut c_char) -> c_int {
    let Some(span) = (unsafe { span.as_ref() }) else { return 0 };
    if identifier.is_null() || kind.is_null() {
        return 0;
    }
    let Some((text, name)) = read_identifier(batch_of(bytes, span), span) else {
        return 0;
    };
    copy_c(text, identifier, IDENTIFIER_LENGTH);
    copy_c(name, kind, TYPE_LENGTH);
    1
}

const PATH_SEPARATOR: u8 = 0x1e;
const MAX_PATH_STEPS: usize = 8;

fn key_offset(prefixes: &[Vec<u8>], identifier: &[u8]) -> Option<usize> {
    prefixes
        .iter()
        .filter(|prefix| !prefix.contains(&PATH_SEPARATOR))
        .find(|prefix| identifier.starts_with(prefix))
        .map(Vec::len)
}

fn path_matches(prefixes: &[Vec<u8>], identifier: &[u8]) -> Vec<(usize, Vec<u8>)> {
    prefixes
        .iter()
        .filter_map(|prefix| {
            let split = prefix.iter().position(|byte| *byte == PATH_SEPARATOR)?;
            let (base, path) = (&prefix[..split], &prefix[split + 1..]);
            let valid = !path.is_empty() && path.len() <= MAX_PATH_STEPS && path.iter().all(|step| *step == b'^');
            (valid && identifier.starts_with(base)).then(|| (base.len(), path.to_vec()))
        })
        .collect()
}

fn ancestor(bytes: *const u8, spans: &[Span], id: i32, steps: usize) -> i32 {
    let mut current = id;
    for _ in 0..steps {
        current = unsafe { super::format::wire_parent_of(bytes, spans.as_ptr(), spans.len(), current) };
        if current <= 0 {
            return 0;
        }
    }
    current
}

#[allow(clippy::too_many_arguments)]
fn patch_ancestors(
    state: &mut State,
    bytes: *const u8,
    spans: &[Span],
    span: &Span,
    identifier: &[u8],
    out: &mut Out,
    changed: &mut c_int,
    length: usize,
) {
    let properties = properties::current();
    for (prefix, path) in path_matches(&state.prefixes, identifier) {
        let target = ancestor(bytes, spans, span.id, path.len());
        let Some(creation) = (unsafe { wire_creation(spans.as_ptr(), spans.len(), target).as_ref() }) else {
            continue;
        };
        let mut patched = Patched {
            identifier: identifier.to_vec(),
            kind: path,
            ..Patched::default()
        };
        capture_originals(batch_of(bytes, creation), creation, &mut patched, &properties);
        let mut patch = AstralNodePatch::default();
        let result = call_patcher(prefix, target, &patched, &mut patch);
        if result < 0 {
            retry_later(state, target);
        }
        if result > 0 {
            if *changed == 0 {
                out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
            }
            *changed = 1;
            write_patch(out, target, &mut patched, &patch);
        }
        state.seen.remove(&target);
        insert_patched(state, target, patched);
    }
}

pub fn patch_target(prefix_length: usize, identifier: &CString, kind: &CString, node: i32) -> AstralPatchTarget {
    checked_patch_target(prefix_length, identifier, kind, node, None)
}

fn checked_patch_target(prefix_length: usize, identifier: &CString, kind: &CString, node: i32, checked: Option<bool>) -> AstralPatchTarget {
    let mut message = message_of_identifier(identifier.as_bytes());
    if message == 0 && identifier.as_bytes() == b"message-row" {
        message = wire_row_message(node);
    }
    AstralPatchTarget {
        identifier: identifier.as_ptr(),
        kind: kind.as_ptr(),
        key: prefix_length,
        message_id: message,
        author_id: if message != 0 { wire_message_author(message) } else { 0 },
        channel_id: current_channel(),
        parent: core::ptr::null(),
        node,
        checked: checked.map_or(-1, c_int::from),
        label: core::ptr::null(),
    }
}

fn call_patcher(prefix_length: usize, node: i32, patched: &Patched, patch: &mut AstralNodePatch) -> c_int {
    let Some(patcher) = PATCHER.get::<NodePatcher>() else { return 0 };
    let (Ok(identifier), Ok(kind)) = (CString::new(patched.identifier.as_slice()), CString::new(patched.kind.as_slice())) else {
        return 0;
    };
    let target = checked_patch_target(prefix_length, &identifier, &kind, node, patched.checked);
    unsafe { patcher(&target, patch) }
}

fn checked_in(bytes: &[u8], span: &Span) -> Option<bool> {
    let wanted = properties::current().accessibility_checked;
    let (mut cursor, count) = super::format::property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted && (tag == Tag::True || tag == Tag::False) {
            return Some(tag == Tag::True);
        }
        cursor.skip_value(tag, 0);
    }
    None
}

fn raw_props(bytes: &[u8], span: &Span, wanted: &[u16]) -> Vec<(u16, RawProp)> {
    let (mut cursor, count) = super::format::property_cursor(bytes, span);
    let mut found = Vec::new();
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        let start = cursor.offset();
        cursor.skip_value(tag, 0);
        if wanted.contains(&property)
            && let Some(value) = bytes.get(start..cursor.offset()).filter(|value| value.len() <= 512)
        {
            found.push((
                property,
                RawProp {
                    tag,
                    value: value.to_vec(),
                },
            ));
        }
    }
    found
}

fn note_label_originals(labeled: &mut Labeled, bytes: &[u8], span: &Span) {
    let properties = properties::current();
    let (text, color) = if labeled.image {
        (0, properties.tint)
    } else {
        (properties.text, properties.color)
    };
    for (property, raw) in raw_props(bytes, span, &[text, color]) {
        if property == text && text != 0 {
            labeled.text = Some(raw);
        } else if property == color {
            labeled.color = Some(raw);
        }
    }
}

fn collect_labels(labeled: &mut HashMap<i32, Labeled>, bytes: *const u8, spans: &[Span], owner: i32) {
    let mut queue = vec![(owner, 0u32)];
    let mut cursor = 0;
    while cursor < queue.len() {
        let (node, depth) = queue[cursor];
        cursor += 1;
        if let Some(created) = unsafe { wire_creation(spans.as_ptr(), spans.len(), node).as_ref() } {
            let data = batch_of(bytes, created);
            let image = type_is(data, created, b"image");
            if node != owner && (image || type_is(data, created, b"text")) && labeled.len() < LABELED_CAPACITY {
                let mut entry = Labeled {
                    owner,
                    image,
                    ..Labeled::default()
                };
                note_label_originals(&mut entry, data, created);
                labeled.insert(node, entry);
            }
        }
        if depth >= LABEL_DEPTH {
            continue;
        }
        let Some(list) = (unsafe { wire_child_list(bytes, spans.as_ptr(), spans.len(), node).as_ref() }) else {
            continue;
        };
        let data = batch_of(bytes, list);
        for position in 0..list.child_count {
            if queue.len() >= LABEL_NODES {
                break;
            }
            queue.push((child(data, list, position), depth + 1));
        }
    }
}

fn put_raw(out: &mut Out, property: u16, raw: Option<&RawProp>) {
    out.put16(property);
    match raw {
        Some(raw) => {
            out.put8(raw.tag);
            out.put(&raw.value);
        }
        None => out.put_tag(Tag::Null),
    }
}

fn label_text(patch: &AstralNodePatch) -> &[u8] {
    let length = patch
        .label_text
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(patch.label_text.len());
    unsafe { core::slice::from_raw_parts(patch.label_text.as_ptr().cast::<u8>(), length) }
}

fn write_labels(out: &mut Out, labeled: &mut HashMap<i32, Labeled>, owner: i32, patch: &AstralNodePatch, force: bool) -> bool {
    let properties = properties::current();
    let wanted = patch.fields & LABEL_FIELDS;
    let mut wrote = false;
    for (id, entry) in labeled.iter_mut().filter(|(_, entry)| entry.owner == owner) {
        if wanted == 0 && !entry.applied {
            continue;
        }
        if wanted != 0 && entry.applied && !force {
            continue;
        }
        if entry.image {
            out.update(*id, 1);
            if patch.fields & PATCH_LABEL_TINT != 0 {
                put_long(out, properties.tint, patch.label_tint);
            } else {
                put_raw(out, properties.tint, entry.color.as_ref());
            }
        } else {
            out.update(*id, 2);
            if patch.fields & PATCH_LABEL_TEXT != 0 {
                out.prop_string(properties.text, label_text(patch));
            } else {
                put_raw(out, properties.text, entry.text.as_ref());
            }
            if patch.fields & PATCH_LABEL_COLOR != 0 {
                put_long(out, properties.color, patch.label_color);
            } else {
                put_raw(out, properties.color, entry.color.as_ref());
            }
        }
        entry.applied = wanted != 0;
        wrote = true;
    }
    wrote
}

fn attached_children(span: &Span, data: &[u8]) -> Vec<i32> {
    if span.op == Op::EditChildren {
        return super::format::edited_children(data, span);
    }
    (0..span.child_count).map(|position| child(data, span, position)).collect()
}

fn promote_attached(state: &mut State, bytes: *const u8, spans: &[Span], span: &Span, data: &[u8]) {
    if state.anchors.is_empty() {
        return;
    }
    let mut promoted = false;
    for node in attached_children(span, data) {
        let Some(identifier) = state.seen.get(&node).map(|seen| seen.identifier.clone()) else {
            continue;
        };
        let Some(scoped) = within_identifier(state, bytes, spans, node, &identifier) else {
            continue;
        };
        let Some(mut seen) = state.seen.remove(&node) else { continue };
        seen.identifier = scoped;
        insert_patched(state, node, seen);
        if !state.busy_nodes.contains(&node) {
            state.busy_nodes.push(node);
        }
        promoted = true;
    }
    if promoted {
        wire_mark_refresh_busy();
    }
}

fn remember_seen(state: &mut State, seen_in: (*const u8, &[Span]), span: &Span, identifier: &[u8], kind: &[u8]) {
    if state.seen.len() >= SEEN_CAPACITY && !state.seen.contains_key(&span.id) {
        return;
    }
    let (bytes, spans) = seen_in;
    let data = batch_of(bytes, span);
    let mut seen = Patched {
        identifier: identifier.to_vec(),
        kind: kind.to_vec(),
        checked: checked_in(data, span),
        ..Patched::default()
    };
    capture_originals(data, span, &mut seen, &properties::current());
    if seen.checked.is_some() {
        collect_labels(&mut state.labeled, bytes, spans, span.id);
    }
    state.seen.insert(span.id, seen);
}

fn capture_originals(bytes: &[u8], span: &Span, patched: &mut Patched, properties: &AstralWireProperties) {
    let (mut cursor, count) = super::format::property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        let start = cursor.offset();
        cursor.skip_value(tag, 0);
        let Some(value) = bytes.get(start..cursor.offset()) else { break };
        for slot in Slot::ALL {
            if slot.property(properties) == property && value.len() <= RAW_CAPACITY {
                patched.originals[slot.index()] = Some(RawProp {
                    tag,
                    value: value.to_vec(),
                });
            }
        }
    }
}

fn patch_fields(patch: &AstralNodePatch) -> u32 {
    if patch.fields & PATCH_HIDDEN != 0 {
        patch.fields | PATCH_OPACITY | PATCH_PADDING | PATCH_MARGIN
    } else {
        patch.fields
    }
}

fn slot_mask(fields: u32) -> u32 {
    [
        (PATCH_BACKGROUND, Slot::Background.bit()),
        (PATCH_RADIUS, Slot::Radius.bit()),
        (PATCH_OPACITY, Slot::Opacity.bit()),
        (PATCH_PADDING, Slot::Padding.bit()),
        (PATCH_MARGIN, Slot::Margin.bit()),
        (PATCH_BORDER, Slot::BorderColor.bit() | Slot::BorderWidth.bit()),
        (PATCH_TEXT_COLOR, Slot::TextColor.bit()),
        (
            PATCH_HIDDEN,
            Slot::Width.bit() | Slot::Height.bit() | Slot::Clip.bit() | Slot::Flex.bit() | Slot::MinWidth.bit() | Slot::Hidden.bit(),
        ),
        (PATCH_GRADIENT, Slot::Gradient.bit()),
        (PATCH_SIZE_SCALE, Slot::Width.bit() | Slot::Height.bit()),
    ]
    .iter()
    .filter(|(field, _)| fields & field != 0)
    .fold(0, |mask, (_, bits)| mask | bits)
}

fn put_long(out: &mut Out, property: u16, value: u32) {
    out.put16(property);
    out.put_tag(Tag::Long);
    out.put(&i64::from(value).to_le_bytes());
}

fn original_number(raw: Option<&RawProp>) -> Option<f64> {
    let raw = raw?;
    match Tag::parse(raw.tag)? {
        Tag::Double => Some(f64::from_le_bytes(raw.value.get(..8)?.try_into().ok()?)),
        Tag::Int => Some(f64::from(i32::from_le_bytes(raw.value.get(..4)?.try_into().ok()?))),
        _ => None,
    }
}

fn put_scaled_size(out: &mut Out, slot: Slot, raw: Option<&RawProp>, scale: f64, properties: &AstralWireProperties) {
    match original_number(raw) {
        Some(size) => out.prop_number(slot.property(properties), size * scale),
        None => put_original(out, slot, raw, properties),
    }
}

fn put_patched(out: &mut Out, slot: Slot, patch: &AstralNodePatch, original: Option<&RawProp>, properties: &AstralWireProperties) {
    let hidden = patch.fields & PATCH_HIDDEN != 0;
    let property = slot.property(properties);
    match slot {
        Slot::Background => put_long(out, property, patch.background),
        Slot::Radius => out.prop_number(property, patch.radius),
        Slot::Opacity => out.prop_number(property, if hidden { 0.0 } else { patch.opacity }),
        Slot::Padding => out.prop_quad(property, if hidden { [0.0; 4] } else { patch.padding }),
        Slot::Margin => out.prop_quad(property, if hidden { [0.0; 4] } else { patch.margin }),
        Slot::BorderColor => put_long(out, property, patch.border_color),
        Slot::BorderWidth => out.prop_number(property, patch.border_width),
        Slot::TextColor => put_long(out, property, patch.text_color),
        Slot::Width | Slot::Height if !hidden => put_scaled_size(out, slot, original, patch.size_scale, properties),
        Slot::Width | Slot::Height | Slot::Flex | Slot::MinWidth => out.prop_number(property, 0.0),
        Slot::Clip | Slot::Hidden => {
            out.put16(property);
            out.put_tag(Tag::True);
        }
        Slot::Gradient => unsafe {
            super::out::wire_prop_gradient(
                out,
                property,
                patch.gradient_angle,
                patch.gradient_stops.as_ptr(),
                patch.gradient_count.min(patch.gradient_stops.len() as u32),
            )
        },
    }
}

fn put_original(out: &mut Out, slot: Slot, raw: Option<&RawProp>, properties: &AstralWireProperties) {
    if raw.is_none() && slot == Slot::Opacity {
        out.prop_number(slot.property(properties), 1.0);
        return;
    }
    out.put16(slot.property(properties));
    match (raw, slot) {
        (Some(raw), _) => {
            out.put8(raw.tag);
            out.put(&raw.value);
        }
        (None, Slot::Hidden | Slot::Clip) => out.put_tag(Tag::False),
        (None, _) => out.put_tag(Tag::Null),
    }
}

fn reverses(patch: Option<&AstralNodePatch>) -> bool {
    patch.is_some_and(|patch| patch.fields & PATCH_REVERSE != 0)
}

fn put_child_order(out: &mut Out, id: i32, reversed: bool) {
    let mut children = super::children::discord_children(id);
    if reversed {
        children.reverse();
    }
    out.put_children(id, &children);
}

fn write_patch(out: &mut Out, id: i32, patched: &mut Patched, patch: &AstralNodePatch) -> bool {
    if patched.written.as_ref() == Some(patch) {
        return false;
    }
    let reordered = reverses(patched.written.as_ref()) != reverses(Some(patch));
    patched.written = Some(*patch);
    if reordered {
        put_child_order(out, id, reverses(Some(patch)));
    }
    let properties = properties::current();
    let wanted = slot_mask(patch_fields(patch));
    let touched = wanted | patched.applied;
    if touched == 0 {
        return reordered;
    }
    out.update(id, touched.count_ones() as u16);
    for slot in Slot::ALL.into_iter().filter(|slot| touched & slot.bit() != 0) {
        if wanted & slot.bit() != 0 {
            put_patched(out, slot, patch, patched.originals[slot.index()].as_ref(), &properties);
        } else {
            put_original(out, slot, patched.originals[slot.index()].as_ref(), &properties);
        }
    }
    patched.applied = wanted;
    write_see_through(out, patched, patch.fields & PATCH_SEE_THROUGH != 0);
    true
}

fn write_see_through(out: &mut Out, patched: &mut Patched, wanted: bool) {
    if wanted == patched.cleared || patched.see_through.is_empty() {
        return;
    }
    let background = properties::current().background;
    let color = if wanted { 0 } else { patched.background };
    for id in &patched.see_through {
        out.update(*id, 1);
        put_long(out, background, color);
    }
    patched.cleared = wanted;
}

const SEE_THROUGH_DEPTH: u32 = 4;
const SEE_THROUGH_NODES: usize = 64;

fn collect_see_through(bytes: *const u8, spans: &[Span], id: i32, background: u32, depth: u32, found: &mut Vec<i32>) {
    if depth > SEE_THROUGH_DEPTH || found.len() >= SEE_THROUGH_NODES {
        return;
    }
    let Some(list) = (unsafe { wire_child_list(bytes, spans.as_ptr(), spans.len(), id).as_ref() }) else {
        return;
    };
    let background_property = properties::current().background;
    let data = batch_of(bytes, list);
    for position in 0..list.child_count {
        if found.len() >= SEE_THROUGH_NODES {
            break;
        }
        let child_id = child(data, list, position);
        let creation = unsafe { wire_creation(spans.as_ptr(), spans.len(), child_id) };
        let mut color = 0;
        if !creation.is_null()
            && unsafe { super::format::wire_color_property(bytes, creation, background_property, &mut color) } != 0
            && color == background
        {
            found.push(child_id);
        }
        collect_see_through(bytes, spans, child_id, background, depth + 1, found);
    }
}

fn write_scaled(out: &mut Out, scaled: &mut HashMap<i32, ScaledText>, owner: i32, patch: &AstralNodePatch) -> bool {
    let properties = properties::current();
    let scale = if patch.fields & PATCH_TEXT_SCALE != 0 {
        patch.text_scale
    } else {
        1.0
    };
    let selectable = patch.fields & PATCH_SELECTABLE != 0;
    let mut wrote = false;
    for (id, text) in scaled.iter_mut().filter(|(_, text)| text.owner == owner) {
        let rescale = text.base.is_some() && !((scale == 1.0 && !text.scaled) || (text.scaled && text.scale == scale));
        let reselect = text.selectable != selectable;
        if !rescale && !reselect {
            continue;
        }
        out.update(*id, u16::from(rescale) + u16::from(reselect));
        if rescale {
            out.prop_number(properties.font_size, text.base.unwrap_or_default() * scale);
            text.scaled = scale != 1.0;
            text.scale = scale;
        }
        if reselect {
            out.prop_bool(properties.selectable, selectable);
            text.selectable = selectable;
        }
        wrote = true;
    }
    wrote
}

fn font_size(bytes: &[u8], span: &Span) -> Option<f64> {
    let wanted = properties::current().font_size;
    let mut cursor = Cursor::new(bytes, span.start + 5);
    let type_length = cursor.read16() as usize;
    cursor.skip(type_length);
    let count = cursor.read16();
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted && tag == Tag::Double {
            return Some(f64::from_le_bytes(cursor.take(8)?.try_into().ok()?));
        }
        cursor.skip_value(tag, 0);
    }
    None
}

fn remember_text(scaled: &mut HashMap<i32, ScaledText>, node: i32, owner: i32, base: Option<f64>) {
    if scaled.len() >= SCALED_CAPACITY && !scaled.contains_key(&node) {
        return;
    }
    scaled.insert(
        node,
        ScaledText {
            owner,
            base,
            scaled: false,
            scale: 1.0,
            selectable: false,
        },
    );
}

fn styles_texts(patched: &Patched) -> bool {
    patched
        .written
        .as_ref()
        .is_some_and(|patch| patch.fields & (PATCH_SELECTABLE | PATCH_TEXT_SCALE) != 0)
}

fn text_owner(state: &State, bytes: *const u8, spans: &[Span], node: i32) -> Option<i32> {
    let mut current = node;
    for _ in 0..OWNER_DEPTH {
        let parent = unsafe { super::format::wire_parent_of(bytes, spans.as_ptr(), spans.len(), current) };
        current = if parent > 0 {
            parent
        } else {
            super::children::wire_discord_parent(current)
        };
        if current <= 0 {
            return None;
        }
        if state.patched.get(&current).is_some_and(styles_texts) {
            return Some(current);
        }
    }
    None
}

fn adopt_late_texts(state: &mut State, bytes: *const u8, spans: &[Span], out: &mut Out, changed: &mut c_int, length: usize) {
    if !state.patched.values().any(styles_texts) {
        return;
    }
    let mut owners = Vec::new();
    for span in spans.iter().filter(|span| span.op == Op::Create) {
        let data = batch_of(bytes, span);
        if state.scaled.contains_key(&span.id) || !type_is(data, span, b"text") {
            continue;
        }
        let Some(owner) = text_owner(state, bytes, spans, span.id) else {
            continue;
        };
        remember_text(&mut state.scaled, span.id, owner, font_size(data, span));
        if !owners.contains(&owner) {
            owners.push(owner);
        }
    }
    for owner in owners {
        let Some(patch) = state.patched.get(&owner).and_then(|patched| patched.written) else {
            continue;
        };
        let mut staged = Out::default();
        if write_scaled(&mut staged, &mut state.scaled, owner, &patch) {
            if *changed == 0 {
                out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
            }
            *changed = 1;
            out.put(unsafe { core::slice::from_raw_parts(staged.bytes, staged.length) });
        }
        staged.discard();
    }
}

const REPLY_SEARCH_DEPTH: usize = 5;
const MESSAGE_CONTENT: &[u8] = b"message.content:";
const MESSAGE_ROW: &[u8] = b"message-row";

fn reply_preview_of(bytes: *const u8, spans: &[Span], content: i32) -> i32 {
    let properties = properties::current();
    let mut current = content;
    for _ in 0..REPLY_SEARCH_DEPTH {
        let parent = unsafe { super::format::wire_parent_of(bytes, spans.as_ptr(), spans.len(), current) };
        if parent <= 0 {
            return 0;
        }
        let Some(list) = (unsafe { wire_child_list(bytes, spans.as_ptr(), spans.len(), parent).as_ref() }) else {
            return 0;
        };
        let data = batch_of(bytes, list);
        for position in 0..list.child_count {
            let sibling = child(data, list, position);
            if sibling == current {
                break;
            }
            let Some(created) = (unsafe { wire_creation(spans.as_ptr(), spans.len(), sibling).as_ref() }) else {
                continue;
            };
            let sibling_data = batch_of(bytes, created);
            let pressable = super::format::find_string(sibling_data, created, properties.role) == Some(b"button".as_slice());
            let identified = super::format::find_string(sibling_data, created, properties.accessibility_id).is_some();
            if pressable && !identified {
                return sibling;
            }
        }
        let row = unsafe { wire_creation(spans.as_ptr(), spans.len(), parent).as_ref() }.is_some_and(|created| {
            super::format::find_string(batch_of(bytes, created), created, properties.accessibility_id) == Some(MESSAGE_ROW)
        });
        if row {
            return 0;
        }
        current = parent;
    }
    0
}

fn collect_owned_texts(scaled: &mut HashMap<i32, ScaledText>, bytes: *const u8, spans: &[Span], owner: i32, identifier: &[u8]) {
    collect_texts_under(scaled, bytes, spans, owner, owner);
    if identifier.starts_with(MESSAGE_CONTENT) {
        let preview = reply_preview_of(bytes, spans, owner);
        if preview > 0 {
            collect_texts_under(scaled, bytes, spans, preview, owner);
        }
    }
}

fn collect_texts_under(scaled: &mut HashMap<i32, ScaledText>, bytes: *const u8, spans: &[Span], root: i32, owner: i32) {
    let mut queue = vec![(root, 0u32)];
    let mut cursor = 0;
    while cursor < queue.len() {
        let (node, depth) = queue[cursor];
        cursor += 1;
        if let Some(created) = unsafe { wire_creation(spans.as_ptr(), spans.len(), node).as_ref() } {
            let data = batch_of(bytes, created);
            if type_is(data, created, b"text") {
                remember_text(scaled, node, owner, font_size(data, created));
            }
        }
        if depth >= SCALE_DEPTH {
            continue;
        }
        let Some(list) = (unsafe { wire_child_list(bytes, spans.as_ptr(), spans.len(), node).as_ref() }) else {
            continue;
        };
        let data = batch_of(bytes, list);
        for position in 0..list.child_count {
            if queue.len() >= SCALE_NODES {
                break;
            }
            queue.push((child(data, list, position), depth + 1));
        }
    }
}

fn label_differs(first: &AstralNodePatch, second: &AstralNodePatch) -> bool {
    (first.fields & LABEL_FIELDS) != (second.fields & LABEL_FIELDS)
        || first.label_text != second.label_text
        || first.label_color != second.label_color
        || first.label_tint != second.label_tint
}

fn only_child_count(spans: &[Span], parent: i32) -> Option<u32> {
    spans
        .iter()
        .rev()
        .find(|span| span.op == Op::SetChildren && span.id == parent)
        .map(|span| span.child_count)
}

fn collect_wrappers(
    known: &mut HashMap<i32, Patched>,
    bytes: *const u8,
    spans: &[Span],
    id: i32,
    properties: &AstralWireProperties,
) -> Vec<(i32, Patched)> {
    let mut wrappers = Vec::new();
    let mut current = id;
    while wrappers.len() < WRAPPER_DEPTH {
        let parent = unsafe { super::format::wire_parent_of(bytes, spans.as_ptr(), spans.len(), current) };
        if parent <= 0 || only_child_count(spans, parent) != Some(1) {
            break;
        }
        let Some(patched) = wrapper_originals(known, bytes, spans, parent, properties) else {
            break;
        };
        wrappers.push((parent, patched));
        current = parent;
    }
    wrappers
}

fn wrapper_originals(
    known: &mut HashMap<i32, Patched>,
    bytes: *const u8,
    spans: &[Span],
    id: i32,
    properties: &AstralWireProperties,
) -> Option<Patched> {
    let creation = unsafe { super::format::wire_creation(spans.as_ptr(), spans.len(), id).as_ref() };
    let Some(creation) = creation else {
        return known.get(&id).map(|remembered| Patched {
            originals: remembered.originals.clone(),
            ..Patched::default()
        });
    };
    let mut patched = Patched::default();
    capture_originals(batch_of(bytes, creation), creation, &mut patched, properties);
    if known.len() >= MAX_KNOWN_WRAPPERS {
        known.clear();
    }
    known.insert(id, patched.clone());
    Some(patched)
}

fn write_wrappers(out: &mut Out, wrappers: Option<&mut Vec<(i32, Patched)>>, patch: &AstralNodePatch) -> bool {
    let outer = AstralNodePatch {
        fields: patch.fields & (PATCH_HIDDEN | PATCH_SIZE_SCALE),
        size_scale: patch.size_scale,
        ..AstralNodePatch::default()
    };
    let mut wrote = false;
    for (id, patched) in wrappers.into_iter().flatten() {
        wrote |= write_patch(out, *id, patched, &outer);
    }
    wrote
}

const MAX_ORPHANED: usize = 64;
const MAX_KNOWN_WRAPPERS: usize = 64;

fn orphan_wrappers(state: &mut State, removed: i32) {
    let Some(wrappers) = state.wrappers.remove(&removed) else { return };
    if state.orphaned.len() >= MAX_ORPHANED {
        state.orphaned.clear();
    }
    for (id, patched) in wrappers.into_iter().filter(|(_, patched)| patched.applied != 0) {
        state.orphaned.insert(id, patched);
    }
}

fn take_hidden_wrapper(state: &mut State, id: i32) -> Option<Patched> {
    if let Some(orphan) = state.orphaned.remove(&id) {
        return Some(orphan);
    }
    for wrappers in state.wrappers.values_mut() {
        if let Some(position) = wrappers
            .iter()
            .position(|(wrapper, patched)| *wrapper == id && patched.applied != 0)
        {
            return Some(wrappers.remove(position).1);
        }
    }
    None
}

fn release_reparented_wrapper(
    state: &mut State,
    wrapper: i32,
    children: &[i32],
    out: &mut Out,
    changed: &mut c_int,
    bytes: *const u8,
    length: usize,
) {
    if children.is_empty() {
        return;
    }
    if let Some(mut hidden) = state.orphaned.remove(&wrapper) {
        begin_output(out, changed, bytes, length);
        write_patch(out, wrapper, &mut hidden, &AstralNodePatch::default());
        return;
    }
    let Some((owner, position)) = state.wrappers.iter().find_map(|(owner, wrappers)| {
        wrappers
            .iter()
            .position(|(id, patched)| *id == wrapper && patched.applied != 0)
            .map(|position| (*owner, position))
    }) else {
        return;
    };
    let Some(wrappers) = state.wrappers.get_mut(&owner) else { return };
    let still_wraps = children
        .iter()
        .any(|child| *child == owner || wrappers.iter().any(|(id, _)| id == child));
    if still_wraps {
        return;
    }
    let (_, mut hidden) = wrappers.remove(position);
    begin_output(out, changed, bytes, length);
    write_patch(out, wrapper, &mut hidden, &AstralNodePatch::default());
}

fn restore_orphans(state: &mut State, wrappers: &[(i32, Patched)], out: &mut Out, changed: &mut c_int, bytes: *const u8, length: usize) {
    for (id, _) in wrappers {
        let Some(mut hidden) = take_hidden_wrapper(state, *id) else {
            continue;
        };
        begin_output(out, changed, bytes, length);
        write_patch(out, *id, &mut hidden, &AstralNodePatch::default());
    }
}

fn begin_output(out: &mut Out, changed: &mut c_int, bytes: *const u8, length: usize) {
    if *changed == 0 {
        out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
    }
    *changed = 1;
}

fn repatch_checked(state: &mut State, id: i32, checked: bool, bytes: *const u8, length: usize, out: &mut Out, changed: &mut c_int) {
    let prefixes = state.prefixes.clone();
    let Some(patched) = state.patched.get_mut(&id) else { return };
    patched.checked = Some(checked);
    let prefix = key_offset(&prefixes, &patched.identifier).unwrap_or(0);
    let mut patch = AstralNodePatch::default();
    if call_patcher(prefix, id, patched, &mut patch) < 0 {
        retry_later(state, id);
        return;
    }
    begin_output(out, changed, bytes, length);
    patched.written = None;
    write_patch(out, id, patched, &patch);
    write_wrappers(out, state.wrappers.get_mut(&id), &patch);
    write_scaled(out, &mut state.scaled, id, &patch);
    write_labels(out, &mut state.labeled, id, &patch, true);
}

fn relabel_after_child_update(
    state: &mut State,
    span: &Span,
    data: &[u8],
    bytes: *const u8,
    length: usize,
    out: &mut Out,
    changed: &mut c_int,
) {
    let Some(entry) = state.labeled.get_mut(&span.id) else { return };
    note_label_originals(entry, data, span);
    let owner = entry.owner;
    let applied = entry.applied;
    let Some(patch) = state.patched.get(&owner).and_then(|patched| patched.written) else {
        return;
    };
    if !applied || patch.fields & LABEL_FIELDS == 0 {
        return;
    }
    begin_output(out, changed, bytes, length);
    write_labels(out, &mut state.labeled, owner, &patch, true);
}

fn text_matched(identifier: &[u8]) -> bool {
    within_inner(identifier).starts_with(TEXT_SUFFIX_PREFIX)
}

fn updated_identifier(state: &State, span: &Span, data: &[u8]) -> Option<Vec<u8>> {
    let properties = properties::current();
    let known = state.patched.get(&span.id).or_else(|| state.seen.get(&span.id))?;
    if matches!(known.identifier.as_slice(), VOICE_MESSAGE | COMPOSER_SEND) {
        return None;
    }
    if text_matched(&known.identifier) {
        return reversed_text_identifier(super::format::find_string(data, span, properties.text)?);
    }
    let identifier = super::format::find_string(data, span, properties.accessibility_id)?;
    (identifier.len() < IDENTIFIER_LENGTH && !identifier.is_empty()).then(|| identifier.to_vec())
}

fn retarget(state: &mut State, bytes: *const u8, spans: &[Span], span: &Span, data: &[u8]) {
    let Some(plain) = updated_identifier(state, span, data) else {
        return;
    };
    let identifier = within_identifier(state, bytes, spans, span.id, &plain).unwrap_or(plain);
    if !state.patched.contains_key(&span.id) {
        if key_offset(&state.prefixes, &identifier).is_none() {
            if let Some(known) = state.seen.get_mut(&span.id) {
                known.identifier = identifier;
            }
            return;
        }
        let Some(known) = state.seen.remove(&span.id) else { return };
        insert_patched(state, span.id, known);
    }
    let Some(known) = state.patched.get_mut(&span.id) else { return };
    if known.identifier == identifier {
        return;
    }
    known.identifier = identifier;
    known.written = None;
    state.scaled.retain(|_, text| text.owner != span.id);
    let identifier = known.identifier.clone();
    collect_owned_texts(&mut state.scaled, bytes, spans, span.id, &identifier);
    retry_later(state, span.id);
}

fn retarget_composer_control(state: &mut State, span: &Span, data: &[u8], out: &mut Out) -> bool {
    let properties = properties::current();
    let Some(identifier) = super::format::find_string(data, span, properties.accessibility_id) else {
        return false;
    };
    let Some(patched) = state.patched.get_mut(&span.id) else {
        return false;
    };
    if !matches!(patched.identifier.as_slice(), VOICE_MESSAGE | COMPOSER_SEND) || identifier == patched.identifier {
        return false;
    }
    patched.identifier = identifier.to_vec();
    capture_originals(data, span, patched, &properties);
    let mut patch = AstralNodePatch::default();
    if let Some(prefix) = key_offset(&state.prefixes, identifier)
        && call_patcher(prefix, span.id, patched, &mut patch) < 0
        && !state.busy_nodes.contains(&span.id)
    {
        state.busy_nodes.push(span.id);
        wire_mark_refresh_busy();
    }
    let wrote = write_patch(out, span.id, patched, &patch);
    write_wrappers(out, state.wrappers.get_mut(&span.id), &patch) || wrote
}

fn reapply_after_update(state: &mut State, id: i32, bytes: *const u8, length: usize, out: &mut Out, changed: &mut c_int) {
    let Some(patched) = state.patched.get_mut(&id) else { return };
    let Some(patch) = patched.written.take() else { return };
    if patched.applied == 0 {
        patched.written = Some(patch);
        return;
    }
    begin_output(out, changed, bytes, length);
    write_patch(out, id, patched, &patch);
}

#[unsafe(export_name = "wirePatchNodes")]
pub unsafe extern "C" fn wire_patch_nodes(
    bytes: *const u8,
    pointer: *const Span,
    count: usize,
    out: *mut Out,
    changed: *mut c_int,
    length: usize,
) {
    if PATCHER.get::<NodePatcher>().is_none() {
        return;
    }
    let (Some(out), Some(changed)) = (unsafe { out.as_mut() }, unsafe { changed.as_mut() }) else {
        return;
    };
    let spans = spans_of(pointer, count);
    let properties = properties::current();
    with_state(|state| {
        let gone = removed_in(bytes, spans);
        forget_nodes(state, &gone);
        for span in spans {
            let data = batch_of(bytes, span);
            if span.op == Op::Remove {
                continue;
            }
            if span.op == Op::Update {
                if let Some(known) = state.seen.get_mut(&span.id) {
                    capture_originals(data, span, known, &properties);
                }
                retarget(state, bytes, spans, span, data);
                let mut retargeted = Out::default();
                if retarget_composer_control(state, span, data, &mut retargeted) {
                    begin_output(out, changed, bytes, length);
                    out.put(unsafe { core::slice::from_raw_parts(retargeted.bytes, retargeted.length) });
                    retargeted.discard();
                    continue;
                }
                retargeted.discard();
                let checked = checked_in(data, span);
                let flipped =
                    checked.is_some_and(|checked| state.patched.get(&span.id).is_some_and(|patched| patched.checked != Some(checked)));
                match checked {
                    Some(checked) if flipped => repatch_checked(state, span.id, checked, bytes, length, out, changed),
                    _ => reapply_after_update(state, span.id, bytes, length, out, changed),
                }
                relabel_after_child_update(state, span, data, bytes, length, out, changed);
                continue;
            }
            if span.op == Op::SetChildren || span.op == Op::EditChildren {
                promote_attached(state, bytes, spans, span, data);
            }
            if span.op == Op::SetChildren {
                release_reparented_wrapper(state, span.id, &attached_children(span, data), out, changed, bytes, length);
                if state
                    .patched
                    .get(&span.id)
                    .is_some_and(|patched| reverses(patched.written.as_ref()))
                {
                    begin_output(out, changed, bytes, length);
                    put_child_order(out, span.id, true);
                }
            }
            if span.op != Op::Create {
                continue;
            }
            let Some((identifier, kind)) = patch_identifier(data, span) else {
                continue;
            };
            note_anchor(state, span.id, &identifier);
            let identifier = within_identifier(state, bytes, spans, span.id, &identifier).unwrap_or(identifier);
            let identifier = identifier.as_slice();
            patch_ancestors(state, bytes, spans, span, identifier, out, changed, length);
            let prefix = key_offset(&state.prefixes, identifier).or_else(|| {
                (identifier == COMPOSER_SEND)
                    .then(|| key_offset(&state.prefixes, VOICE_MESSAGE))
                    .flatten()
            });
            let Some(prefix) = prefix else {
                remember_seen(state, (bytes, spans), span, identifier, kind);
                if matches!(identifier, VOICE_MESSAGE | COMPOSER_SEND) {
                    collect_wrappers(&mut state.known_wrappers, bytes, spans, span.id, &properties);
                }
                continue;
            };
            let mut patched = Patched {
                identifier: identifier.to_vec(),
                kind: kind.to_vec(),
                ..Patched::default()
            };
            capture_originals(data, span, &mut patched, &properties);
            patched.checked = checked_in(data, span);
            if unsafe { super::format::wire_color_property(bytes, span, properties.background, &mut patched.background) } != 0
                && patched.background != 0
            {
                collect_see_through(bytes, spans, span.id, patched.background, 1, &mut patched.see_through);
            }
            collect_owned_texts(&mut state.scaled, bytes, spans, span.id, identifier);
            collect_labels(&mut state.labeled, bytes, spans, span.id);
            let wrappers = collect_wrappers(&mut state.known_wrappers, bytes, spans, span.id, &properties);
            restore_orphans(state, &wrappers, out, changed, bytes, length);
            if !wrappers.is_empty() {
                state.wrappers.insert(span.id, wrappers);
            }
            let mut patch = AstralNodePatch::default();
            let result = call_patcher(prefix, span.id, &patched, &mut patch);
            if result < 0 {
                retry_later(state, span.id);
            }
            if result > 0 {
                if *changed == 0 {
                    out.put(unsafe { core::slice::from_raw_parts(bytes, length) });
                }
                *changed = 1;
                write_patch(out, span.id, &mut patched, &patch);
                write_wrappers(out, state.wrappers.get_mut(&span.id), &patch);
                write_scaled(out, &mut state.scaled, span.id, &patch);
                write_labels(out, &mut state.labeled, span.id, &patch, true);
            }
            insert_patched(state, span.id, patched);
        }
        adopt_late_texts(state, bytes, spans, out, changed, length);
    });
}

pub fn refresh_all_node_patches() {
    with_state(|state| state.refresh_all = true);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_request_node_patch_refresh() {
    refresh_all_node_patches();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_refresh_node_patches(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    if PATCHER.get::<NodePatcher>().is_none() {
        return 0;
    }
    let mut out = Out::batch();
    let any = with_state(|state| {
        let mut any = false;
        let prefixes = state.prefixes.clone();
        let full = core::mem::take(&mut state.refresh_all);
        let retrying = core::mem::take(&mut state.busy_nodes);
        if !full && retrying.is_empty() {
            return false;
        }
        let mut busy = Vec::new();
        let wrappers = &mut state.wrappers;
        for (id, patched) in state.patched.iter_mut() {
            if !full && !retrying.contains(id) {
                continue;
            }
            let mut patch = AstralNodePatch::default();
            let prefix = key_offset(&prefixes, &patched.identifier).unwrap_or(0);
            if call_patcher(prefix, *id, patched, &mut patch) < 0 {
                busy.push(*id);
                continue;
            }
            let labels_changed = patched.written.is_none_or(|written| label_differs(&written, &patch));
            let wrote = write_patch(&mut out, *id, patched, &patch) | write_wrappers(&mut out, wrappers.get_mut(id), &patch);
            let relabeled = write_labels(&mut out, &mut state.labeled, *id, &patch, labels_changed);
            any |= write_scaled(&mut out, &mut state.scaled, *id, &patch) || wrote || relabeled;
        }
        if !busy.is_empty() {
            for id in busy {
                retry_later(state, id);
            }
        }
        any
    })
    .unwrap_or(false);
    if !any {
        out.discard();
        return 0;
    }
    c_int::from(out.finish(buffer))
}
