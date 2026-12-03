use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

use serde_json::Value;

use crate::wire::out::Out;
use crate::wire::properties::{self, AstralWireProperties};
use crate::wire::tag::Tag;

pub const PREFIX: &str = "astral.toast.";
const DEFAULT_DURATION_MS: u64 = 5000;
const MAX_TOASTS: usize = 4;
const CARD_BACKGROUND: u32 = 0xF21E_1F22;
const TITLE_COLOR: u32 = 0xFFF2_F3F5;
const CONTENT_COLOR: u32 = 0xFFB5_BAC1;
const TRACK_COLOR: u32 = 0x33FF_FFFF;
const PRIMARY_COLOR: u32 = 0xFF58_65F2;
const SECONDARY_COLOR: u32 = 0x33FF_FFFF;
const ICON_SIZE: f64 = 22.0;

static ROOT: AtomicI32 = AtomicI32::new(0);
static TOASTS: Mutex<BTreeMap<u64, Shown>> = Mutex::new(BTreeMap::new());
static ATTACHED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
static SPECS: Mutex<BTreeMap<u64, Value>> = Mutex::new(BTreeMap::new());

struct Shown {
    banner: i32,
    nodes: Vec<i32>,
    generation: u64,
}

enum Prop {
    Text(Vec<u8>),
    Number(f64),
    Int(i32),
    Long(u32),
    Flag(bool),
    Quad([f32; 4]),
    Press,
}

struct Node {
    kind: &'static [u8],
    props: Vec<(u16, Prop)>,
    children: Vec<Node>,
}

impl Node {
    fn new(kind: &'static [u8]) -> Node {
        Node {
            kind,
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    fn with(mut self, property: u16, value: Prop) -> Node {
        self.props.push((property, value));
        self
    }

    fn child(mut self, node: Node) -> Node {
        self.children.push(node);
        self
    }
}

static ANCHOR: AtomicI32 = AtomicI32::new(0);

pub fn anchor_in_use() -> i32 {
    ANCHOR.load(Ordering::Acquire)
}

fn anchor() -> i32 {
    match (ANCHOR.load(Ordering::Acquire), ROOT.load(Ordering::Acquire)) {
        (0, 0) => crate::wire::children::topmost_known().unwrap_or(0),
        (0, root) => root,
        (anchor, _) => anchor,
    }
}

pub fn note_root(root: i32) {
    if root != 0 {
        ROOT.store(root, Ordering::Release);
    }
}

fn put_prop(out: &mut Out, property: u16, value: &Prop) {
    match value {
        Prop::Text(text) => out.prop_string(property, text),
        Prop::Number(number) => out.prop_number(property, *number),
        Prop::Int(number) => out.prop_int(property, *number),
        Prop::Long(color) => out.prop_long(property, i64::from(*color)),
        Prop::Flag(flag) => out.prop_bool(property, *flag),
        Prop::Quad(quad) => out.prop_quad(property, *quad),
        Prop::Press => {
            out.put16(property);
            out.put_tag(Tag::Array);
            out.put32(1);
            out.put_tag(Tag::String);
            out.put_string(b"press");
        }
    }
}

fn emit(out: &mut Out, node: &Node, created: &mut Vec<i32>) -> i32 {
    let id = crate::wire::decorate::wire_allocate_node();
    created.push(id);
    out.create(id, node.kind, node.props.len() as u16);
    for (property, value) in &node.props {
        put_prop(out, *property, value);
    }
    let children: Vec<i32> = node.children.iter().map(|child| emit(out, child, created)).collect();
    if !children.is_empty() {
        out.put_children(id, &children);
    }
    id
}

fn text(properties: &AstralWireProperties, value: &str, size: f64, color: u32, weight: i32) -> Node {
    Node::new(b"text")
        .with(properties.text, Prop::Text(value.as_bytes().to_vec()))
        .with(properties.font_size, Prop::Number(size))
        .with(properties.color, Prop::Long(color))
        .with(properties.font_weight, Prop::Int(weight))
}

fn field<'a>(spec: &'a Value, key: &str) -> &'a str {
    spec[key].as_str().unwrap_or_default()
}

fn icon(properties: &AstralWireProperties, spec: &Value) -> Option<Node> {
    let uri = field(spec, "icon");
    let resolved = if uri.starts_with("res://") {
        crate::wire::decorate::icon_uri(uri.as_bytes())?
    } else {
        uri.as_bytes().to_vec()
    };
    if resolved.is_empty() {
        return None;
    }
    let tinted = spec["tinted_icon"].as_bool() != Some(false);
    let mut node = Node::new(b"image")
        .with(properties.uri, Prop::Text(resolved))
        .with(properties.width, Prop::Number(ICON_SIZE))
        .with(properties.height, Prop::Number(ICON_SIZE));
    if tinted {
        node = node.with(properties.tint, Prop::Long(TITLE_COLOR));
    }
    Some(node)
}

fn progress(properties: &AstralWireProperties, fraction: f64) -> Node {
    let fraction = fraction.clamp(0.0, 1.0);
    let segment = |grow: f64, color: u32| {
        Node::new(b"view")
            .with(properties.flex, Prop::Number(grow))
            .with(properties.height, Prop::Text(b"fill".to_vec()))
            .with(properties.radius, Prop::Number(2.0))
            .with(properties.background, Prop::Long(color))
    };
    Node::new(b"view")
        .with(properties.direction, Prop::Text(b"row".to_vec()))
        .with(properties.width, Prop::Text(b"fill".to_vec()))
        .with(properties.height, Prop::Number(4.0))
        .with(properties.radius, Prop::Number(2.0))
        .with(properties.margin, Prop::Quad([10.0, 0.0, 0.0, 0.0]))
        .with(properties.background, Prop::Long(TRACK_COLOR))
        .child(segment(fraction, PRIMARY_COLOR))
        .child(segment(1.0 - fraction, 0))
}

fn buttons(properties: &AstralWireProperties, toast: u64, spec: &Value) -> Option<Node> {
    let entries = spec["buttons"].as_array().filter(|entries| !entries.is_empty())?;
    let mut row = Node::new(b"view")
        .with(properties.direction, Prop::Text(b"row".to_vec()))
        .with(properties.justify, Prop::Text(b"end".to_vec()))
        .with(properties.width, Prop::Text(b"fill".to_vec()))
        .with(properties.gap, Prop::Number(8.0))
        .with(properties.margin, Prop::Quad([10.0, 0.0, 0.0, 0.0]));
    for (index, entry) in entries.iter().enumerate() {
        let variant = field(entry, "variant");
        let (background, color) = match variant {
            "" | "primary" => (PRIMARY_COLOR, TITLE_COLOR),
            "tertiary" => (0, CONTENT_COLOR),
            _ => (SECONDARY_COLOR, TITLE_COLOR),
        };
        let identifier = format!("{PREFIX}{toast}.{}", index + 1);
        row = row.child(
            Node::new(b"view")
                .with(properties.background, Prop::Long(background))
                .with(properties.radius, Prop::Number(8.0))
                .with(properties.padding, Prop::Quad([6.0, 12.0, 6.0, 12.0]))
                .with(properties.accessibility_id, Prop::Text(identifier.into_bytes()))
                .with(properties.role, Prop::Text(b"button".to_vec()))
                .with(properties.on, Prop::Press)
                .child(text(properties, field(entry, "content"), 14.0, color, 600)),
        );
    }
    Some(row)
}

fn card(toast: u64, spec: &Value) -> Node {
    let properties = properties::current();
    let mut words = Node::new(b"view").with(properties.flex, Prop::Number(1.0));
    if !field(spec, "title").is_empty() {
        words = words.child(text(&properties, field(spec, "title"), 15.0, TITLE_COLOR, 600));
    }
    if !field(spec, "content").is_empty() {
        words = words.child(text(&properties, field(spec, "content"), 13.0, CONTENT_COLOR, 400));
    }
    let mut header = Node::new(b"view")
        .with(properties.direction, Prop::Text(b"row".to_vec()))
        .with(properties.gap, Prop::Number(10.0))
        .with(properties.align, Prop::Text(b"center".to_vec()));
    if let Some(icon) = icon(&properties, spec) {
        header = header.child(icon);
    }
    let mut card = Node::new(b"view")
        .with(properties.background, Prop::Long(CARD_BACKGROUND))
        .with(properties.radius, Prop::Number(16.0))
        .with(properties.padding, Prop::Quad([12.0, 14.0, 12.0, 14.0]))
        .with(properties.margin, Prop::Quad([8.0, 12.0, 0.0, 12.0]))
        .with(properties.width, Prop::Text(b"fill".to_vec()))
        .child(header.child(words));
    if let Some(fraction) = spec["progress"].as_f64() {
        card = card.child(progress(&properties, fraction));
    }
    if let Some(row) = buttons(&properties, toast, spec) {
        card = card.child(row);
    }
    card
}

fn banner(properties: &AstralWireProperties) -> Node {
    let open = properties::property_named("open").unwrap_or_default();
    let dismissible = properties::property_named("dismissible").unwrap_or_default();
    Node::new(b"banner")
        .with(open, Prop::Flag(true))
        .with(dismissible, Prop::Flag(true))
        .with(properties.width, Prop::Text(b"fill".to_vec()))
}

fn deliver(out: Out) {
    let mut buffer = crate::app::ffi::WireBuffer::new();
    if out.finish(unsafe { &mut *buffer.pointer() }) {
        super::host::deliver(buffer.bytes());
    }
}

fn attached() -> std::sync::MutexGuard<'static, Vec<i32>> {
    ATTACHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn edit_root(out: &mut Out, root: i32, keep: usize, drop: u32, added: &[i32]) {
    out.put_op(crate::wire::tag::Op::EditChildren);
    out.put(&root.to_le_bytes());
    out.put32(1);
    out.put32(keep as u32);
    out.put32(drop);
    out.put32(added.len() as u32);
    for id in added {
        out.put(&id.to_le_bytes());
    }
}

fn attach(out: &mut Out, root: i32, banner: i32) {
    let discord = crate::wire::children::discord_children(root).len();
    let mut attached = attached();
    edit_root(out, root, discord + attached.len(), 0, &[banner]);
    attached.push(banner);
    ANCHOR.store(root, Ordering::Release);
}

fn detach(out: &mut Out, root: i32, banner: i32, nodes: &[i32]) {
    let discord = crate::wire::children::discord_children(root).len();
    let mut attached = attached();
    if let Some(position) = attached.iter().position(|child| *child == banner) {
        edit_root(out, root, discord + position, 1, &[]);
        attached.remove(position);
    }
    if attached.is_empty() {
        ANCHOR.store(0, Ordering::Release);
    }
    out.remove(nodes);
}

pub fn root_children_replaced() {
    attached().clear();
    ANCHOR.store(0, Ordering::Release);
    let shown: Vec<u64> = TOASTS.lock().map(|toasts| toasts.keys().copied().collect()).unwrap_or_default();
    for toast in shown {
        if let Some(spec) = SPECS.lock().ok().and_then(|specs| specs.get(&toast).cloned()) {
            std::thread::spawn(move || {
                show(toast, &spec);
            });
        }
    }
}

fn schedule_close(toast: u64, generation: u64, spec: &Value) {
    if spec["progress"].is_number() {
        return;
    }
    let duration = spec["duration"]
        .as_f64()
        .map_or(DEFAULT_DURATION_MS, |milliseconds| milliseconds.max(0.0) as u64);
    if duration == 0 {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(duration));
        let current = TOASTS
            .lock()
            .ok()
            .and_then(|toasts| toasts.get(&toast).map(|shown| shown.generation));
        if current == Some(generation) {
            close(toast);
        }
    });
}

pub fn show(toast: u64, spec: &Value) -> bool {
    let root = anchor();
    if root == 0 {
        return false;
    }
    let mut toasts = TOASTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if toasts.len() >= MAX_TOASTS && !toasts.contains_key(&toast) {
        return false;
    }
    let mut out = Out::batch();
    let generation = toasts.get(&toast).map_or(0, |shown| shown.generation + 1);
    if let Some(previous) = toasts.remove(&toast) {
        detach(&mut out, root, previous.banner, &previous.nodes);
    }
    let properties = properties::current();
    let mut nodes = Vec::new();
    let banner = emit(&mut out, &banner(&properties).child(card(toast, spec)), &mut nodes);
    attach(&mut out, root, banner);
    toasts.insert(toast, Shown { banner, nodes, generation });
    drop(toasts);
    if let Ok(mut specs) = SPECS.lock() {
        specs.insert(toast, spec.clone());
    }
    deliver(out);
    schedule_close(toast, generation, spec);
    true
}

pub fn close(toast: u64) {
    let root = anchor();
    let Some(shown) = TOASTS.lock().ok().and_then(|mut toasts| toasts.remove(&toast)) else {
        return;
    };
    if let Ok(mut specs) = SPECS.lock() {
        specs.remove(&toast);
    }
    let mut out = Out::batch();
    detach(&mut out, root, shown.banner, &shown.nodes);
    deliver(out);
    if toast != 0 {
        std::thread::spawn(move || crate::lua::host::sheet_event(toast, "closed", "", true));
    }
}

pub fn press(identifier: &str) -> bool {
    let Some((toast, index)) = identifier.strip_prefix(PREFIX).and_then(|rest| rest.split_once('.')) else {
        return false;
    };
    let (Ok(toast), Ok(index)) = (toast.parse::<u64>(), index.parse::<u32>()) else {
        return false;
    };
    let value = index.to_string();
    std::thread::spawn(move || crate::lua::host::sheet_event(toast, "press", &value, false));
    true
}
