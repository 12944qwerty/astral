use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use super::overlays::{self, SheetOptions};
use super::phoenix_nodes::{Node, Prop, SpanRun};
use crate::wire::properties::{self, AstralWireProperties};

pub const PREFIX: &str = "astral.sheet.";
const PRIMARY_TEXT: u32 = 0xFFF2_F3F5;
const MUTED_TEXT: u32 = 0xFFB5_BAC1;
const LINK_TEXT: u32 = 0xFF00_A8FC;
const POSITIVE_TEXT: u32 = 0xFF23_A55A;
const DANGER_TEXT: u32 = 0xFFF2_3F43;
const PRIMARY_BUTTON: u32 = 0xFF58_65F2;
const DANGER_BUTTON: u32 = 0xFFDA_373C;
const SECONDARY_BUTTON: u32 = 0xFF4E_5058;
const DIVIDER: u32 = 0x1FFF_FFFF;
const INSET: f32 = 16.0;
const ITEM_GAP: f64 = 12.0;
const TEXT_SIZE: f64 = 15.0;
const HEADING_SIZE: f64 = 13.0;
const TITLE_SIZE: f64 = 18.0;
const SUBTITLE_SIZE: f64 = 13.0;
const BUTTON_HEIGHT: f64 = 44.0;
const BUTTON_RADIUS: f64 = 8.0;
const BOLD: i32 = 700;
const SEMIBOLD: i32 = 600;
const REGULAR: i32 = 400;
const DISABLED_OPACITY: f64 = 0.5;
const CODE_BACKGROUND: u32 = 0x33FF_FFFF;
const CODE_TEXT: u32 = 0xFFE3_E5E8;
const PILL_BACKGROUND: u32 = 0x2958_65F2;
const PILL_TEXT: u32 = 0xFFC9_CDFB;
const PILL_SIZE: f64 = 12.0;
const PILL_RADIUS: f64 = 10.0;

#[derive(Clone, Copy, Default, PartialEq)]
struct RunStyle {
    bold: bool,
    code: bool,
    color: Option<u32>,
}

fn run_style(run: &Value) -> RunStyle {
    let mut style = RunStyle::default();
    match text_field(run, "style") {
        "bold" => style.bold = true,
        "code" => style.code = true,
        "link" => style.color = Some(LINK_TEXT),
        "muted" => style.color = Some(MUTED_TEXT),
        _ => {}
    }
    if !run["color"].is_null() {
        style.color = Some(color_value(&run["color"], PRIMARY_TEXT));
    }
    style
}

fn spans(text: &str, runs: &[Value], base: u32) -> Vec<SpanRun> {
    let mut styles = vec![RunStyle::default(); text.len()];
    for run in runs {
        let start = run["start"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
        let length = run["length"].as_u64().unwrap_or(0) as usize;
        let end = start.saturating_add(length).min(text.len());
        let style = run_style(run);
        for slot in styles.iter_mut().take(end).skip(start) {
            slot.bold |= style.bold;
            slot.code |= style.code;
            slot.color = style.color.or(slot.color);
        }
    }
    let mut out: Vec<SpanRun> = Vec::new();
    let mut current: Option<RunStyle> = None;
    for (index, character) in text.char_indices() {
        let style = styles[index];
        if current != Some(style) {
            out.push(SpanRun {
                text: String::new(),
                bold: style.bold,
                monospace: style.code,
                background: style.code.then_some(CODE_BACKGROUND),
                color: Some(style.color.unwrap_or(if style.code { CODE_TEXT } else { base })),
            });
            current = Some(style);
        }
        if let Some(last) = out.last_mut() {
            last.text.push(character);
        }
    }
    out
}

pub type EventHandler = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

struct Open {
    actions: Vec<String>,
    events: EventHandler,
}

static OPEN: Mutex<BTreeMap<u64, Open>> = Mutex::new(BTreeMap::new());

fn open_sheets() -> MutexGuard<'static, BTreeMap<u64, Open>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text_field<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or_default()
}

fn color_value(value: &Value, fallback: u32) -> u32 {
    if let Some(number) = value.as_u64() {
        let argb = number as u32;
        return if argb >> 24 == 0 { argb | 0xFF00_0000 } else { argb };
    }
    match value.as_str() {
        Some("muted") => MUTED_TEXT,
        Some("primary") => PRIMARY_TEXT,
        Some("link") => LINK_TEXT,
        Some("positive") => POSITIVE_TEXT,
        Some("danger") => DANGER_TEXT,
        Some(hex) => parse_hex(hex).unwrap_or(fallback),
        None => fallback,
    }
}

fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim_start_matches('#');
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(value | 0xFF00_0000),
        8 => Some(value),
        _ => None,
    }
}

struct Renderer<'a> {
    sheet: u64,
    properties: AstralWireProperties,
    actions: &'a mut Vec<String>,
}

impl Renderer<'_> {
    fn text(&self, value: &str, size: f64, color: u32, weight: i32) -> Node {
        Node::new(b"text")
            .with(self.properties.text, Prop::Text(value.as_bytes().to_vec()))
            .with(self.properties.font_size, Prop::Number(size))
            .with(self.properties.color, Prop::Long(color))
            .with(self.properties.font_weight, Prop::Int(weight))
    }

    fn aligned(&self, node: Node, align: &str) -> Node {
        let cross = match align {
            "center" => b"center".as_slice(),
            "end" => b"end".as_slice(),
            _ => return node,
        };
        Node::new(b"view")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.align, Prop::Text(cross.to_vec()))
            .child(node)
    }

    fn label(&self, item: &Value, size: f64, color: u32, weight: i32) -> Node {
        let size = item["size"].as_f64().unwrap_or(size);
        let weight = if item["bold"].as_bool() == Some(true) { BOLD } else { weight };
        let color = color_value(&item["color"], color);
        let text = text_field(item, "text");
        let node = match item["runs"].as_array().filter(|runs| !runs.is_empty()) {
            Some(runs) => Node::new(b"text")
                .with(self.properties.spans, Prop::Spans(spans(text, runs, color)))
                .with(self.properties.font_size, Prop::Number(size))
                .with(self.properties.font_weight, Prop::Int(weight)),
            None => self.text(text, size, color, weight),
        };
        self.aligned(node, text_field(item, "align"))
    }

    fn pill(&self, item: &Value) -> Node {
        Node::new(b"view")
            .with(
                self.properties.background,
                Prop::Long(color_value(&item["background"], PILL_BACKGROUND)),
            )
            .with(self.properties.radius, Prop::Number(PILL_RADIUS))
            .with(self.properties.padding, Prop::Quad([8.0, 3.0, 8.0, 3.0]))
            .child(self.text(
                text_field(item, "label"),
                PILL_SIZE,
                color_value(&item["color"], PILL_TEXT),
                SEMIBOLD,
            ))
    }

    fn press_target(&mut self, node: Node, action: &str) -> Node {
        self.actions.push(action.to_owned());
        let identifier = format!("{PREFIX}{}.{}", self.sheet, self.actions.len());
        node.with(self.properties.accessibility_id, Prop::Text(identifier.into_bytes()))
            .with(self.properties.role, Prop::Text(b"button".to_vec()))
            .with(self.properties.on, Prop::Events(&["press"]))
    }

    fn button(&mut self, spec: &Value, column: bool) -> Node {
        let background = match text_field(spec, "style") {
            "primary" => PRIMARY_BUTTON,
            "danger" => DANGER_BUTTON,
            _ => SECONDARY_BUTTON,
        };
        let disabled = spec["disabled"].as_bool() == Some(true);
        let mut node = Node::new(b"view")
            .with(self.properties.background, Prop::Long(background))
            .with(self.properties.radius, Prop::Number(BUTTON_RADIUS))
            .with(self.properties.height, Prop::Number(BUTTON_HEIGHT))
            .with(self.properties.justify, Prop::Text(b"center".to_vec()))
            .with(self.properties.align, Prop::Text(b"center".to_vec()))
            .child(self.text(text_field(spec, "label"), TEXT_SIZE, PRIMARY_TEXT, SEMIBOLD));
        node = if column {
            node.with(self.properties.width, Prop::Text(b"fill".to_vec()))
        } else {
            node.with(self.properties.flex, Prop::Number(1.0))
        };
        if disabled {
            return node.with(self.properties.opacity, Prop::Number(DISABLED_OPACITY));
        }
        let action = text_field(spec, "action").to_owned();
        if action.is_empty() {
            return node;
        }
        self.press_target(node, &action)
    }

    fn buttons(&mut self, item: &Value) -> Node {
        let column = text_field(item, "direction") == "column";
        let direction = if column { b"column".as_slice() } else { b"row".as_slice() };
        let mut row = Node::new(b"view")
            .with(self.properties.direction, Prop::Text(direction.to_vec()))
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.gap, Prop::Number(8.0));
        for spec in item["buttons"].as_array().into_iter().flatten() {
            row = row.child(self.button(spec, column));
        }
        row
    }

    fn group(&mut self, item: &Value, horizontal: bool) -> Node {
        let direction = if horizontal { b"row".as_slice() } else { b"column".as_slice() };
        let spacing = item["spacing"].as_f64().unwrap_or(if horizontal { 10.0 } else { 4.0 });
        let mut node = Node::new(b"view")
            .with(self.properties.direction, Prop::Text(direction.to_vec()))
            .with(self.properties.gap, Prop::Number(spacing));
        if horizontal {
            let cross = match text_field(item, "align") {
                "" => "center",
                align => align,
            };
            node = node
                .with(self.properties.width, Prop::Text(b"fill".to_vec()))
                .with(self.properties.align, Prop::Text(cross.as_bytes().to_vec()));
            let justify = text_field(item, "justify");
            if !justify.is_empty() {
                node = node.with(self.properties.justify, Prop::Text(justify.as_bytes().to_vec()));
            }
        }
        for child in item["items"].as_array().into_iter().flatten() {
            if let Some(rendered) = self.item(child) {
                node = node.child(rendered);
            }
        }
        node
    }

    fn image(&self, item: &Value) -> Option<Node> {
        let url = text_field(item, "url");
        if url.is_empty() {
            return None;
        }
        let mut node = Node::new(b"image").with(self.properties.uri, Prop::Text(url.as_bytes().to_vec()));
        if let Some(width) = item["width"].as_f64() {
            node = node.with(self.properties.width, Prop::Number(width));
        }
        if let Some(height) = item["height"].as_f64() {
            node = node.with(self.properties.height, Prop::Number(height));
        }
        if let Some(radius) = item["radius"].as_f64() {
            node = node.with(self.properties.radius, Prop::Number(radius));
        }
        Some(node)
    }

    fn item(&mut self, item: &Value) -> Option<Node> {
        let node = match text_field(item, "type") {
            "heading" => self.label(item, HEADING_SIZE, MUTED_TEXT, BOLD),
            "text" => self.label(item, TEXT_SIZE, PRIMARY_TEXT, REGULAR),
            "spacer" => Node::new(b"view").with(self.properties.height, Prop::Number(item["size"].as_f64().unwrap_or(8.0))),
            "divider" => Node::new(b"view")
                .with(self.properties.height, Prop::Number(1.0))
                .with(self.properties.width, Prop::Text(b"fill".to_vec()))
                .with(self.properties.background, Prop::Long(DIVIDER)),
            "buttons" => self.buttons(item),
            "row" => self.group(item, true),
            "column" => self.group(item, false),
            "image" => self.image(item)?,
            "pill" => self.pill(item),
            _ => return None,
        };
        let node = if item["grow"].as_bool() == Some(true) {
            node.with(self.properties.flex, Prop::Number(1.0))
        } else {
            node
        };
        let action = text_field(item, "action");
        if action.is_empty() || matches!(text_field(item, "type"), "buttons") {
            return Some(node);
        }
        Some(self.press_target(node, action))
    }

    fn section(&mut self, items: &Value) -> Option<Node> {
        let list = items.as_array().filter(|list| !list.is_empty())?;
        let mut node = Node::new(b"view")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.gap, Prop::Number(ITEM_GAP));
        for item in list {
            if let Some(rendered) = self.item(item) {
                node = node.child(rendered);
            }
        }
        Some(node)
    }

    fn content(&mut self, spec: &Value) -> Node {
        let mut body = Node::new(b"view")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.padding, Prop::Quad([INSET, INSET + 8.0, INSET, INSET]))
            .with(self.properties.gap, Prop::Number(ITEM_GAP));
        let title = text_field(spec, "title");
        if !title.is_empty() {
            body = body.child(self.aligned(self.text(title, TITLE_SIZE, PRIMARY_TEXT, BOLD), "center"));
        }
        let subtitle = text_field(spec, "subtitle");
        if !subtitle.is_empty() {
            body = body.child(self.aligned(self.text(subtitle, SUBTITLE_SIZE, MUTED_TEXT, SEMIBOLD), "center"));
        }
        for key in ["header", "items"] {
            if let Some(section) = self.section(&spec[key]) {
                body = body.child(section);
            }
        }
        if spec["compact"].as_bool() == Some(true) {
            let mut root = Node::new(b"view")
                .with(self.properties.width, Prop::Text(b"fill".to_vec()))
                .child(body);
            if let Some(footer) = self.section(&spec["footer"]) {
                root = root.child(
                    Node::new(b"view")
                        .with(self.properties.width, Prop::Text(b"fill".to_vec()))
                        .with(self.properties.padding, Prop::Quad([INSET, 8.0, INSET, INSET + 16.0]))
                        .child(footer),
                );
            }
            return root;
        }
        let scroll = Node::new(b"scroll")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.flex, Prop::Number(1.0))
            .child(body);
        let mut root = Node::new(b"view")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.height, Prop::Text(b"fill".to_vec()))
            .child(scroll);
        if let Some(footer) = self.section(&spec["footer"]) {
            root = root.child(
                Node::new(b"view")
                    .with(self.properties.width, Prop::Text(b"fill".to_vec()))
                    .with(self.properties.padding, Prop::Quad([INSET, 8.0, INSET, INSET + 16.0]))
                    .child(footer),
            );
        }
        root
    }
}

const SUPPORTED_ITEMS: [&str; 9] = ["heading", "text", "spacer", "divider", "buttons", "row", "column", "image", "pill"];

fn items_supported(items: &Value) -> bool {
    items
        .as_array()
        .into_iter()
        .flatten()
        .all(|item| SUPPORTED_ITEMS.contains(&text_field(item, "type")) && items_supported(&item["items"]))
}

pub fn supports(spec: &Value) -> bool {
    ["header", "items", "footer"].iter().all(|key| items_supported(&spec[*key]))
}

pub fn is_open(sheet: u64) -> bool {
    open_sheets().contains_key(&sheet)
}

fn render(sheet: u64, spec: &Value) -> (Node, Vec<String>) {
    let mut actions = Vec::new();
    let mut renderer = Renderer {
        sheet,
        properties: properties::current(),
        actions: &mut actions,
    };
    let content = renderer.content(spec);
    (content, actions)
}

fn options(spec: &Value) -> SheetOptions {
    SheetOptions {
        expanded: spec["expanded"].as_bool() == Some(true) || spec["compact"].as_bool() != Some(true),
        dismissable: spec["dismissable"].as_bool() != Some(false),
        grabber: spec["grabber"].as_bool() != Some(false),
    }
}

pub fn open(sheet: u64, spec: &Value, events: EventHandler) -> bool {
    let (content, actions) = render(sheet, spec);
    open_sheets().insert(
        sheet,
        Open {
            actions,
            events: events.clone(),
        },
    );
    let on_close = Box::new(move || {
        open_sheets().remove(&sheet);
        events("", "", true);
    });
    let presented = overlays::present_sheet(sheet, content, &options(spec), on_close);
    if !presented {
        open_sheets().remove(&sheet);
    }
    presented
}

pub fn update(sheet: u64, spec: &Value) -> bool {
    let (content, actions) = render(sheet, spec);
    match open_sheets().get_mut(&sheet) {
        Some(open) => open.actions = actions,
        None => return false,
    }
    overlays::update_sheet(sheet, &content)
}

pub fn close(sheet: u64) -> bool {
    let events = open_sheets().remove(&sheet).map(|open| open.events);
    let closed = overlays::dismiss(sheet);
    if let Some(events) = events {
        events("", "", true);
    }
    closed
}

pub fn press(identifier: &str) -> bool {
    let Some((sheet, index)) = identifier.strip_prefix(PREFIX).and_then(|rest| rest.split_once('.')) else {
        return false;
    };
    let (Ok(sheet), Ok(index)) = (sheet.parse::<u64>(), index.parse::<usize>()) else {
        return false;
    };
    let target = open_sheets().get(&sheet).and_then(|open| {
        let action = open.actions.get(index.checked_sub(1)?)?.clone();
        Some((action, open.events.clone()))
    });
    let Some((action, events)) = target else { return false };
    std::thread::spawn(move || events(&action, "", false));
    true
}
