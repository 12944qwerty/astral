use std::collections::{BTreeMap, HashMap};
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
const CARD_PADDING: f64 = 12.0;
const CARD_RADIUS: f64 = 12.0;
const CODE_SIZE: f64 = 13.0;
const ICON_SIZE: f64 = 20.0;
const VIDEO_HEIGHT: f64 = 200.0;
const AVATAR_SIZE: f64 = 40.0;
const ICON_IMAGES: [(&str, &str); 3] = [
    ("info", "circle_information"),
    ("chevron_right", "chevron_small_right"),
    ("file", "attachment"),
];

#[derive(Clone, Default, PartialEq)]
struct RunStyle {
    bold: bool,
    code: bool,
    color: Option<u32>,
    image: Option<String>,
}

fn run_style(run: &Value) -> RunStyle {
    let mut style = RunStyle::default();
    match text_field(run, "style") {
        "bold" => style.bold = true,
        "code" => style.code = true,
        "link" => style.color = Some(LINK_TEXT),
        "muted" => style.color = Some(MUTED_TEXT),
        "image" => style.image = Some(text_field(run, "image").to_owned()).filter(|image| image.starts_with("https://")),
        _ => {}
    }
    if !run["color"].is_null() {
        style.color = Some(color_value(&run["color"], PRIMARY_TEXT));
    }
    style
}

fn spans(text: &str, runs: &[Value], base: u32) -> Vec<SpanRun> {
    let mut styles = vec![RunStyle::default(); text.encode_utf16().count()];
    for run in runs {
        let from = run["from"].as_u64().unwrap_or(0) as usize;
        let to = (run["to"].as_u64().unwrap_or(0) as usize).min(styles.len());
        let style = run_style(run);
        for slot in styles.iter_mut().take(to).skip(from) {
            slot.bold |= style.bold;
            slot.code |= style.code;
            slot.color = style.color.or(slot.color);
            if style.image.is_some() {
                slot.image.clone_from(&style.image);
            }
        }
    }
    let mut out: Vec<SpanRun> = Vec::new();
    let mut current: Option<RunStyle> = None;
    let mut position = 0;
    for character in text.chars() {
        let style = styles[position].clone();
        position += character.len_utf16();
        if current.as_ref() != Some(&style) {
            out.push(SpanRun {
                text: String::new(),
                bold: style.bold,
                monospace: style.code,
                background: style.code.then_some(CODE_BACKGROUND),
                color: Some(style.color.unwrap_or(if style.code { CODE_TEXT } else { base })),
                image: style.image.clone(),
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

#[derive(Clone, Default)]
struct InputSpec {
    key: String,
    action: String,
    change_action: String,
}

#[derive(Default)]
struct Layout {
    actions: Vec<String>,
    inputs: Vec<InputSpec>,
}

struct Open {
    layout: Layout,
    values: HashMap<String, String>,
    events: EventHandler,
}

pub const INPUT_PREFIX: &str = "astral.input.";
const SEND_MARKER: &str = "\u{1}send:";
const INPUT_BACKGROUND: u32 = 0xFF1E_1F22;
const INPUT_HEIGHT: f64 = 44.0;
const INPUT_EVENTS: &[&str] = &["changeText", "submit"];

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
    layout: &'a mut Layout,
    values: &'a HashMap<String, String>,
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
        let node = match item["lines"].as_i64().filter(|lines| *lines > 0) {
            Some(lines) => node.with(self.properties.max_lines, Prop::Int(lines as i32)),
            None => node,
        };
        self.aligned(node, text_field(item, "align"))
    }

    fn card(&self, node: Node, item: &Value) -> Node {
        let background = !item["background"].is_null();
        let border = !item["border"].is_null();
        if !background && !border || matches!(text_field(item, "type"), "pill" | "input") {
            return node;
        }
        let padding = item["padding"].as_f64().unwrap_or(CARD_PADDING) as f32;
        let mut card = Node::new(b"view")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.radius, Prop::Number(item["radius"].as_f64().unwrap_or(CARD_RADIUS)))
            .with(self.properties.padding, Prop::Quad([padding; 4]));
        if background {
            card = card.with(
                self.properties.background,
                Prop::Long(color_value(&item["background"], INPUT_BACKGROUND)),
            );
        }
        if border {
            card = card
                .with(self.properties.border_color, Prop::Long(color_value(&item["border"], DIVIDER)))
                .with(
                    self.properties.border_width,
                    Prop::Number(item["border_width"].as_f64().unwrap_or(1.0)),
                );
        }
        card.child(node)
    }

    fn code(&self, item: &Value) -> Node {
        let text = Node::new(b"text")
            .with(self.properties.text, Prop::Text(text_field(item, "text").as_bytes().to_vec()))
            .with(self.properties.font_family, Prop::Text(b"monospace".to_vec()))
            .with(self.properties.font_size, Prop::Number(item["size"].as_f64().unwrap_or(CODE_SIZE)))
            .with(self.properties.color, Prop::Long(color_value(&item["color"], CODE_TEXT)))
            .with_named("selectable", Prop::Flag(true));
        let mut block = Node::new(b"scroll")
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.background, Prop::Long(INPUT_BACKGROUND))
            .with(self.properties.radius, Prop::Number(BUTTON_RADIUS))
            .with(self.properties.padding, Prop::Quad([12.0; 4]))
            .child(text);
        if let Some(height) = item["height"].as_f64() {
            block = block.with(self.properties.height, Prop::Number(height));
        }
        if item["fill"].as_bool() == Some(true) {
            block = block.with(self.properties.flex, Prop::Number(1.0));
        }
        block
    }

    fn icon(&self, item: &Value) -> Node {
        let size = item["size"].as_f64().unwrap_or(ICON_SIZE);
        let name = text_field(item, "name");
        let image = ICON_IMAGES
            .iter()
            .find(|(alias, _)| *alias == name)
            .map_or(name, |(_, image)| image);
        Node::new(b"image")
            .with(self.properties.uri, Prop::Text(format!("res://ic_mana_{image}").into_bytes()))
            .with(self.properties.width, Prop::Number(size))
            .with(self.properties.height, Prop::Number(size))
            .with(self.properties.tint, Prop::Long(color_value(&item["color"], MUTED_TEXT)))
    }

    fn video(&self, item: &Value) -> Option<Node> {
        let url = text_field(item, "url");
        if url.is_empty() {
            return None;
        }
        let mut node = Node::new(b"player")
            .with(self.properties.src, Prop::Text(url.as_bytes().to_vec()))
            .with(self.properties.looping, Prop::Flag(true))
            .with(self.properties.muted, Prop::Flag(true))
            .with(self.properties.playing, Prop::Flag(true))
            .with(
                self.properties.radius,
                Prop::Number(item["radius"].as_f64().unwrap_or(BUTTON_RADIUS)),
            );
        node = node.with(
            self.properties.width,
            match item["width"].as_f64() {
                Some(width) => Prop::Number(width),
                None => Prop::Text(b"fill".to_vec()),
            },
        );
        node = node.with(
            self.properties.height,
            Prop::Number(item["height"].as_f64().unwrap_or(VIDEO_HEIGHT)),
        );
        if !text_field(item, "fit").is_empty() {
            node = node.with(self.properties.resize_mode, Prop::Text(text_field(item, "fit").as_bytes().to_vec()));
        }
        Some(node)
    }

    fn attachment(&self, item: &Value) -> Node {
        Node::new(b"view")
            .with(self.properties.direction, Prop::Text(b"row".to_vec()))
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.align, Prop::Text(b"center".to_vec()))
            .with(self.properties.gap, Prop::Number(10.0))
            .with(self.properties.background, Prop::Long(INPUT_BACKGROUND))
            .with(self.properties.radius, Prop::Number(BUTTON_RADIUS))
            .with(self.properties.padding, Prop::Quad([12.0; 4]))
            .child(self.icon(&serde_json::json!({ "name": "attachment", "size": 22, "color": "muted" })))
            .child(
                self.text(text_field(item, "filename"), TEXT_SIZE - 1.0, PRIMARY_TEXT, SEMIBOLD)
                    .with(self.properties.max_lines, Prop::Int(2))
                    .with(self.properties.flex, Prop::Number(1.0)),
            )
    }

    fn message(&mut self, item: &Value) -> Node {
        let author = &item["author"];
        let mut body = Node::new(b"view")
            .with(self.properties.flex, Prop::Number(1.0))
            .with(self.properties.gap, Prop::Number(2.0));
        let mut name_row = Node::new(b"view")
            .with(self.properties.direction, Prop::Text(b"row".to_vec()))
            .with(self.properties.align, Prop::Text(b"center".to_vec()))
            .with(self.properties.gap, Prop::Number(6.0))
            .child(self.text(
                text_field(author, "name"),
                TEXT_SIZE,
                color_value(&author["color"], PRIMARY_TEXT),
                SEMIBOLD,
            ));
        let tag = text_field(author, "guild_tag");
        if !tag.is_empty() {
            name_row = name_row.child(self.pill(&serde_json::json!({ "label": tag })));
        }
        body = body.child(name_row);
        let content = text_field(item, "content");
        if !content.is_empty() {
            body = body.child(self.label(
                &serde_json::json!({ "text": content, "runs": item["runs"] }),
                TEXT_SIZE,
                PRIMARY_TEXT,
                REGULAR,
            ));
        }
        for attachment in item["attachments"].as_array().into_iter().flatten() {
            if let Some(rendered) = self.item(attachment) {
                body = body.child(rendered);
            }
        }
        let mut row = Node::new(b"view")
            .with(self.properties.direction, Prop::Text(b"row".to_vec()))
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.gap, Prop::Number(10.0));
        let avatar = text_field(author, "avatar_url");
        if !avatar.is_empty() {
            row = row.child(
                Node::new(b"image")
                    .with(self.properties.uri, Prop::Text(avatar.as_bytes().to_vec()))
                    .with(self.properties.width, Prop::Number(AVATAR_SIZE))
                    .with(self.properties.height, Prop::Number(AVATAR_SIZE))
                    .with(self.properties.radius, Prop::Number(AVATAR_SIZE / 2.0)),
            );
        }
        row.child(body)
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

    fn input(&mut self, item: &Value) -> Node {
        self.layout.inputs.push(InputSpec {
            key: text_field(item, "key").to_owned(),
            action: text_field(item, "action").to_owned(),
            change_action: text_field(item, "change_action").to_owned(),
        });
        let index = self.layout.inputs.len();
        let kept = self
            .values
            .get(&value_key(&self.layout.inputs[index - 1], index))
            .cloned()
            .unwrap_or_default();
        let identifier = format!("{INPUT_PREFIX}{}.{index}", self.sheet);
        let field = Node::new(b"input")
            .with(self.properties.accessibility_id, Prop::Text(identifier.into_bytes()))
            .with(self.properties.value, Prop::Text(kept.into_bytes()))
            .with_named("placeholder", Prop::Text(text_field(item, "placeholder").as_bytes().to_vec()))
            .with_named("placeholderColor", Prop::Long(MUTED_TEXT))
            .with(self.properties.color, Prop::Long(PRIMARY_TEXT))
            .with(self.properties.font_size, Prop::Number(TEXT_SIZE))
            .with(self.properties.background, Prop::Long(INPUT_BACKGROUND))
            .with(self.properties.radius, Prop::Number(BUTTON_RADIUS))
            .with(self.properties.padding, Prop::Quad([12.0, 10.0, 12.0, 10.0]))
            .with_named("minHeight", Prop::Number(INPUT_HEIGHT))
            .with(self.properties.flex, Prop::Number(1.0))
            .with(self.properties.on, Prop::Events(INPUT_EVENTS));
        let action = text_field(item, "action");
        if action.is_empty() {
            return field;
        }
        let send = Node::new(b"view")
            .with(self.properties.background, Prop::Long(PRIMARY_BUTTON))
            .with(self.properties.radius, Prop::Number(BUTTON_RADIUS))
            .with(self.properties.height, Prop::Number(INPUT_HEIGHT))
            .with(self.properties.padding, Prop::Quad([14.0, 0.0, 14.0, 0.0]))
            .with(self.properties.justify, Prop::Text(b"center".to_vec()))
            .child(self.text(
                match text_field(item, "send_label") {
                    "" => "Send",
                    label => label,
                },
                TEXT_SIZE,
                PRIMARY_TEXT,
                SEMIBOLD,
            ));
        let send = self.press_target(send, &format!("{SEND_MARKER}{index}"));
        Node::new(b"view")
            .with(self.properties.direction, Prop::Text(b"row".to_vec()))
            .with(self.properties.width, Prop::Text(b"fill".to_vec()))
            .with(self.properties.gap, Prop::Number(8.0))
            .with(self.properties.align, Prop::Text(b"center".to_vec()))
            .child(field)
            .child(send)
    }

    fn press_target(&mut self, node: Node, action: &str) -> Node {
        self.layout.actions.push(action.to_owned());
        let identifier = format!("{PREFIX}{}.{}", self.sheet, self.layout.actions.len());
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
                "top" => "start",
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
            if let Some(mut rendered) = self.item(child) {
                if horizontal && text_field(child, "type") == "column" && child["grow"].as_bool() != Some(true) {
                    rendered = rendered.with(self.properties.flex, Prop::Number(1.0));
                }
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
        let size = item["size"].as_f64().unwrap_or(AVATAR_SIZE);
        let width = item["width"].as_f64().unwrap_or(size);
        let height = item["height"].as_f64().or(item["width"].as_f64()).unwrap_or(size);
        let sized = |node: Node| {
            node.with(self.properties.width, Prop::Number(width))
                .with(self.properties.height, Prop::Number(height))
        };
        let radius = if item["round"].as_bool() == Some(true) {
            width.min(height) / 2.0
        } else {
            item["radius"].as_f64().unwrap_or(0.0)
        };
        let mut picture = sized(Node::new(b"image").with(self.properties.uri, Prop::Text(url.as_bytes().to_vec())));
        if radius > 0.0 {
            picture = picture.with(self.properties.radius, Prop::Number(radius));
        }
        if !text_field(item, "fit").is_empty() {
            picture = picture.with(self.properties.resize_mode, Prop::Text(text_field(item, "fit").as_bytes().to_vec()));
        }
        let decoration = text_field(item, "decoration_url");
        if decoration.is_empty() {
            return Some(picture);
        }
        Some(sized(Node::new(b"stack")).child(picture).child(sized(
            Node::new(b"image").with(self.properties.uri, Prop::Text(decoration.as_bytes().to_vec())),
        )))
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
            "input" => self.input(item),
            "code" => self.code(item),
            "icon" => self.icon(item),
            "video" => self.video(item)?,
            "attachment" => self.attachment(item),
            "message" => self.message(item),
            _ => return None,
        };
        let node = self.card(node, item);
        let node = if item["grow"].as_bool() == Some(true) {
            node.with(self.properties.flex, Prop::Number(1.0))
        } else {
            node
        };
        let action = text_field(item, "action");
        if action.is_empty() || matches!(text_field(item, "type"), "buttons" | "input") {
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

const SUPPORTED_ITEMS: [&str; 15] = [
    "heading",
    "text",
    "spacer",
    "divider",
    "buttons",
    "row",
    "column",
    "image",
    "pill",
    "input",
    "code",
    "icon",
    "video",
    "attachment",
    "message",
];

fn items_supported(items: &Value) -> bool {
    items.as_array().into_iter().flatten().all(|item| {
        SUPPORTED_ITEMS.contains(&text_field(item, "type")) && text_field(item, "long_action").is_empty() && items_supported(&item["items"])
    })
}

pub fn supports(spec: &Value) -> bool {
    ["header", "items", "footer"].iter().all(|key| items_supported(&spec[*key]))
}

pub fn is_open(sheet: u64) -> bool {
    open_sheets().contains_key(&sheet)
}

fn value_key(input: &InputSpec, index: usize) -> String {
    if input.key.is_empty() {
        format!("#{index}")
    } else {
        input.key.clone()
    }
}

fn render(sheet: u64, spec: &Value, values: &HashMap<String, String>) -> (Node, Layout) {
    let mut layout = Layout::default();
    let mut renderer = Renderer {
        sheet,
        properties: properties::current(),
        layout: &mut layout,
        values,
    };
    let mut resolved = spec.clone();
    super::sheet_text::resolve_rich_text(&mut resolved);
    let content = renderer.content(&resolved);
    (content, layout)
}

pub fn preview(spec: &Value) -> Node {
    render(0, spec, &HashMap::new()).0
}

fn options(spec: &Value) -> SheetOptions {
    SheetOptions {
        expanded: spec["expanded"].as_bool() == Some(true) || spec["compact"].as_bool() != Some(true),
        dismissable: spec["dismissable"].as_bool() != Some(false),
        grabber: spec["grabber"].as_bool() != Some(false),
    }
}

pub fn open(sheet: u64, spec: &Value, events: EventHandler) -> bool {
    let (content, layout) = render(sheet, spec, &HashMap::new());
    open_sheets().insert(
        sheet,
        Open {
            layout,
            values: HashMap::new(),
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
    let Some(values) = open_sheets().get(&sheet).map(|open| open.values.clone()) else {
        return false;
    };
    let (content, layout) = render(sheet, spec, &values);
    if let Some(open) = open_sheets().get_mut(&sheet) {
        open.layout = layout;
    }
    overlays::update_sheet(sheet, &content)
}

fn input_target(identifier: &str) -> Option<(u64, usize)> {
    let (sheet, index) = identifier.strip_prefix(INPUT_PREFIX)?.split_once('.')?;
    Some((sheet.parse().ok()?, index.parse().ok()?))
}

fn dispatch(events: EventHandler, action: String, value: String) {
    if action.is_empty() {
        return;
    }
    crate::support::executor::spawn(move || events(&action, &value, false));
}

pub fn input_changed(identifier: &str, text: &str) -> bool {
    let Some((sheet, index)) = input_target(identifier) else {
        return false;
    };
    let mut sheets = open_sheets();
    let Some(open) = sheets.get_mut(&sheet) else { return false };
    let Some(input) = open.layout.inputs.get(index.wrapping_sub(1)).cloned() else {
        return false;
    };
    open.values.insert(value_key(&input, index), text.to_owned());
    let events = open.events.clone();
    drop(sheets);
    dispatch(events, input.change_action, text.to_owned());
    true
}

const SUBMIT_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(400);
static LAST_SUBMIT: Mutex<Option<(u64, usize, std::time::Instant)>> = Mutex::new(None);

fn repeated_submit(sheet: u64, index: usize) -> bool {
    let mut last = LAST_SUBMIT.lock().unwrap_or_else(PoisonError::into_inner);
    let now = std::time::Instant::now();
    let repeated = last.is_some_and(|(previous_sheet, previous_index, at)| {
        previous_sheet == sheet && previous_index == index && now.duration_since(at) < SUBMIT_DEBOUNCE
    });
    *last = Some((sheet, index, now));
    repeated
}

fn submit_input(sheet: u64, index: usize) -> bool {
    if repeated_submit(sheet, index) {
        return true;
    }
    let sheets = open_sheets();
    let Some(open) = sheets.get(&sheet) else { return false };
    let Some(input) = open.layout.inputs.get(index.wrapping_sub(1)).cloned() else {
        return false;
    };
    let value = open.values.get(&value_key(&input, index)).cloned().unwrap_or_default();
    let events = open.events.clone();
    drop(sheets);
    dispatch(events, input.action, value);
    true
}

pub fn input_event(node: i32, payload: Option<&[u8]>) -> bool {
    let Some(identifier) = crate::wire::identifiers::identifier(node) else {
        return false;
    };
    let identifier = String::from_utf8_lossy(&identifier).into_owned();
    match payload {
        Some(payload) => {
            let text = crate::wire::events::event_text(payload).unwrap_or_default();
            input_changed(&identifier, &text)
        }
        None => input_target(&identifier).is_some_and(|(sheet, index)| submit_input(sheet, index)),
    }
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
        let action = open.layout.actions.get(index.checked_sub(1)?)?.clone();
        Some((action, open.events.clone()))
    });
    let Some((action, events)) = target else { return false };
    if let Some(input) = action.strip_prefix(SEND_MARKER).and_then(|index| index.parse::<usize>().ok()) {
        return submit_input(sheet, input);
    }
    dispatch(events, action, String::new());
    true
}

const CONFIRM_ACTION: &str = "confirm";
const CANCEL_ACTION: &str = "cancel";
const CONFIRM_SHEETS: u64 = 1 << 61;
const CONFIRM_IMAGE: f64 = 64.0;
static NEXT_CONFIRM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(CONFIRM_SHEETS);

fn confirm_spec(spec: &Value) -> Value {
    let mut items = Vec::new();
    let image = text_field(spec, "image");
    if image.starts_with("https://") {
        items.push(serde_json::json!({ "type": "row", "justify": "center", "items": [
            { "type": "image", "url": image, "width": CONFIRM_IMAGE, "height": CONFIRM_IMAGE, "radius": CARD_RADIUS }
        ] }));
    }
    for (key, color) in [("message", "primary"), ("details", "muted")] {
        let text = text_field(spec, key);
        if !text.is_empty() {
            items.push(serde_json::json!({ "type": "text", "text": text, "color": color, "align": "center" }));
        }
    }
    let style = if spec["destructive"].as_bool() == Some(true) {
        "danger"
    } else {
        "primary"
    };
    let mut buttons = vec![serde_json::json!({ "label": text_field(spec, "confirm"), "action": CONFIRM_ACTION, "style": style })];
    let cancel = text_field(spec, "cancel");
    if !cancel.is_empty() {
        buttons.push(serde_json::json!({ "label": cancel, "action": CANCEL_ACTION }));
    }
    serde_json::json!({
        "compact": true,
        "title": text_field(spec, "title"),
        "subtitle": text_field(spec, "subtitle"),
        "items": items,
        "footer": [{ "type": "buttons", "direction": "column", "buttons": buttons }],
    })
}

pub fn confirm(request: u64, spec: &Value, answered: Arc<dyn Fn(u64, bool) + Send + Sync>) -> bool {
    let sheet = NEXT_CONFIRM.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let answer = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let events: EventHandler = Arc::new(move |action: &str, _: &str, closed: bool| {
        if closed {
            if !answer.swap(true, std::sync::atomic::Ordering::AcqRel) {
                answered(request, false);
            }
            return;
        }
        if action != CONFIRM_ACTION && action != CANCEL_ACTION {
            return;
        }
        if !answer.swap(true, std::sync::atomic::Ordering::AcqRel) {
            answered(request, action == CONFIRM_ACTION);
        }
        close(sheet);
    });
    open(sheet, &confirm_spec(spec), events)
}
