use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::phoenix_nodes::{Node, Prop, deliver, edit_children, emit};
use crate::wire::out::Out;

const CORNER_RADIUS: f64 = 24.0;
const SHEET_BACKGROUND: u32 = 0xFF12_1214;
const HANDLE_COLOR: u32 = 0xFFFB_FBFB;
const SCRIM_COLOR: u32 = 0x800F_1014;
const SHEET_EVENTS: &[&str] = &["dismiss", "opened"];
const READER_LOCK: &[u8] = b"stack";
const FILL: &[u8] = b"fill";
pub const IDENTIFIER_PREFIX: &str = "astral.overlay.";
const STRETCH: &[u8] = b"stretch";

pub struct SheetOptions {
    pub expanded: bool,
    pub dismissable: bool,
    pub grabber: bool,
}

type CloseHandler = Box<dyn Fn() + Send>;

struct Presented {
    host: i32,
    wrapper: i32,
    sheet: i32,
    stack: i32,
    content: Vec<i32>,
    nodes: Vec<i32>,
    on_close: CloseHandler,
}

static PRESENTED: Mutex<BTreeMap<u64, Presented>> = Mutex::new(BTreeMap::new());
static ATTACHED: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

fn presented() -> MutexGuard<'static, BTreeMap<u64, Presented>> {
    PRESENTED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn attached() -> MutexGuard<'static, Vec<(i32, i32)>> {
    ATTACHED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn launch_pad_host() -> Option<i32> {
    let pad = crate::wire::identifiers::launch_pad();
    let parent = crate::wire::children::wire_discord_parent(pad);
    let host = crate::wire::children::wire_discord_parent(parent);
    (pad > 0 && parent > 0 && host > 0).then_some(host)
}

pub fn overlay_host() -> Option<i32> {
    launch_pad_host()
        .or_else(crate::wire::children::topmost_known)
        .filter(|host| *host > 0)
}

fn sheet(id: u64, options: &SheetOptions) -> Node {
    let properties = crate::wire::properties::current();
    Node::new(b"sheet")
        .with(
            properties.accessibility_id,
            Prop::Text(format!("{IDENTIFIER_PREFIX}{id}").into_bytes()),
        )
        .with(properties.background, Prop::Long(SHEET_BACKGROUND))
        .with_named("radiusTopLeft", Prop::Number(CORNER_RADIUS))
        .with_named("radiusTopRight", Prop::Number(CORNER_RADIUS))
        .with_named("expanded", Prop::Flag(options.expanded))
        .with_named("readerLock", Prop::Text(READER_LOCK.to_vec()))
        .with_named("handleOverlay", Prop::Flag(options.grabber))
        .with_named("sheetClip", Prop::Flag(true))
        .with_named("handleColor", Prop::Long(HANDLE_COLOR))
        .with_named("mana", Prop::Flag(true))
        .with_named("scrollable", Prop::Flag(true))
        .with_named("dismissLabel", Prop::Text(b"Dismiss".to_vec()))
        .with_named("scrimColor", Prop::Long(SCRIM_COLOR))
        .with_named("on", Prop::Events(if options.dismissable { SHEET_EVENTS } else { &["opened"] }))
}

fn filled(kind: &'static [u8]) -> Node {
    let properties = crate::wire::properties::current();
    Node::new(kind)
        .with(properties.width, Prop::Text(FILL.to_vec()))
        .with(properties.height, Prop::Text(FILL.to_vec()))
}

fn attach(out: &mut Out, host: i32, wrapper: i32) {
    let discord = crate::wire::children::discord_children(host).len();
    let mut attached = attached();
    let ours = attached.iter().filter(|(owner, _)| *owner == host).count();
    edit_children(out, host, discord + ours, 0, &[wrapper]);
    attached.push((host, wrapper));
}

fn detach(out: &mut Out, shown: &Presented) {
    let discord = crate::wire::children::discord_children(shown.host).len();
    let mut attached = attached();
    let position = attached
        .iter()
        .filter(|(owner, _)| *owner == shown.host)
        .position(|(_, wrapper)| *wrapper == shown.wrapper);
    if let Some(position) = position {
        edit_children(out, shown.host, discord + position, 1, &[]);
        attached.retain(|entry| *entry != (shown.host, shown.wrapper));
    }
    out.remove(&shown.nodes);
}

pub fn present_sheet(id: u64, content: Node, options: &SheetOptions, on_close: CloseHandler) -> bool {
    let Some(host) = overlay_host() else { return false };
    let properties = crate::wire::properties::current();
    let mut out = Out::batch();
    let mut presented = presented();
    if let Some(previous) = presented.remove(&id) {
        detach(&mut out, &previous);
    }
    let stack = filled(b"stack").child(content);
    let tree = filled(b"view")
        .with(properties.absolute, Prop::Flag(true))
        .with(properties.align, Prop::Text(STRETCH.to_vec()))
        .child(sheet(id, options).child(stack));
    let mut nodes = Vec::new();
    let wrapper = emit(&mut out, &tree, &mut nodes);
    let (sheet, stack) = (nodes[1], nodes[2]);
    let content = nodes[3..].to_vec();
    attach(&mut out, host, wrapper);
    presented.insert(
        id,
        Presented {
            host,
            wrapper,
            sheet,
            stack,
            content,
            nodes,
            on_close,
        },
    );
    drop(presented);
    deliver(out);
    true
}

pub fn update_sheet(id: u64, content: &Node) -> bool {
    let mut presented = presented();
    let Some(shown) = presented.get_mut(&id) else { return false };
    let mut out = Out::batch();
    let mut created = Vec::new();
    let root = emit(&mut out, content, &mut created);
    out.put_children(shown.stack, &[root]);
    out.remove(&shown.content);
    shown.nodes.retain(|node| !shown.content.contains(node));
    shown.nodes.extend(&created);
    shown.content = created;
    drop(presented);
    deliver(out);
    true
}

pub fn dismiss(id: u64) -> bool {
    let Some(shown) = presented().remove(&id) else { return false };
    let mut out = Out::batch();
    detach(&mut out, &shown);
    deliver(out);
    true
}

pub fn owns(node: i32) -> bool {
    presented().values().any(|shown| shown.nodes.contains(&node))
}

pub fn dismissed(node: i32) -> bool {
    let id = presented().iter().find(|(_, shown)| shown.sheet == node).map(|(id, _)| *id);
    let Some(shown) = id.and_then(|id| presented().remove(&id)) else {
        return false;
    };
    let mut out = Out::batch();
    detach(&mut out, &shown);
    deliver(out);
    (shown.on_close)();
    true
}

pub fn dismissed_identifier(identifier: &str) -> bool {
    let Some(id) = identifier.strip_prefix(IDENTIFIER_PREFIX).and_then(|id| id.parse::<u64>().ok()) else {
        return false;
    };
    let Some(sheet) = presented().get(&id).map(|shown| shown.sheet) else {
        return false;
    };
    dismissed(sheet)
}

pub fn hosts_in_use() -> Vec<i32> {
    attached().iter().map(|(host, _)| *host).collect()
}

pub fn host_children_replaced(host: i32) {
    let closed: Vec<Presented> = {
        let mut presented = presented();
        let ids: Vec<u64> = presented
            .iter()
            .filter(|(_, shown)| shown.host == host)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter().filter_map(|id| presented.remove(&id)).collect()
    };
    attached().retain(|(owner, _)| *owner != host);
    for shown in closed {
        (shown.on_close)();
    }
}
