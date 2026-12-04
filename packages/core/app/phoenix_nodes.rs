use crate::wire::out::Out;
use crate::wire::tag::{Op, Tag};

pub enum Prop {
    Text(Vec<u8>),
    Number(f64),
    Int(i32),
    Long(u32),
    Flag(bool),
    Quad([f32; 4]),
    Events(&'static [&'static str]),
    Spans(Vec<SpanRun>),
}

#[derive(Default)]
pub struct SpanRun {
    pub text: String,
    pub color: Option<u32>,
    pub bold: bool,
    pub monospace: bool,
    pub background: Option<u32>,
    pub image: Option<String>,
}

const SPAN_BACKGROUND_RADIUS: i32 = 4;
const SPAN_IMAGE_SIZE: f64 = 20.0;

fn put_span(out: &mut Out, run: &SpanRun) {
    let properties = crate::wire::properties::current();
    let fields =
        1 + u32::from(run.color.is_some()) + u32::from(run.bold) + u32::from(run.monospace) + 2 * u32::from(run.background.is_some());
    out.put_tag(Tag::Map);
    out.put32(fields);
    out.prop_string(properties.text, run.text.as_bytes());
    if let Some(color) = run.color {
        out.prop_long(properties.color, i64::from(color));
    }
    if run.bold {
        out.prop_bool(properties.bold, true);
    }
    if run.monospace {
        out.prop_string(properties.font_family, b"monospace");
    }
    if let Some(background) = run.background {
        out.prop_long(properties.bg, i64::from(background));
        out.prop_int(properties.bg_radius, SPAN_BACKGROUND_RADIUS);
    }
    if let Some(image) = &run.image {
        out.put16(properties.image);
        out.put_tag(Tag::Map);
        out.put32(2);
        out.prop_string(properties.uri, image.as_bytes());
        out.prop_number(properties.size, SPAN_IMAGE_SIZE);
    }
}

pub struct Node {
    kind: &'static [u8],
    props: Vec<(u16, Prop)>,
    children: Vec<Node>,
}

impl Node {
    pub fn new(kind: &'static [u8]) -> Node {
        Node {
            kind,
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn with(mut self, property: u16, value: Prop) -> Node {
        self.props.push((property, value));
        self
    }

    pub fn with_named(self, property: &str, value: Prop) -> Node {
        match crate::wire::properties::property_named(property) {
            Some(id) => self.with(id, value),
            None => self,
        }
    }

    pub fn child(mut self, node: Node) -> Node {
        self.children.push(node);
        self
    }

    pub fn kind(&self) -> &'static [u8] {
        self.kind
    }

    pub fn props(&self) -> &[(u16, Prop)] {
        &self.props
    }

    pub fn children(&self) -> &[Node] {
        &self.children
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
        Prop::Spans(runs) => {
            out.put16(property);
            out.put_tag(Tag::Array);
            out.put32(runs.len() as u32);
            for run in runs {
                put_span(out, run);
            }
        }
        Prop::Events(events) => {
            out.put16(property);
            out.put_tag(Tag::Array);
            out.put32(events.len() as u32);
            for event in *events {
                out.put_tag(Tag::String);
                out.put_string(event.as_bytes());
            }
        }
    }
}

pub fn emit(out: &mut Out, node: &Node, created: &mut Vec<i32>) -> i32 {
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

pub fn edit_children(out: &mut Out, parent: i32, keep: usize, drop: u32, added: &[i32]) {
    out.put_op(Op::EditChildren);
    out.put(&parent.to_le_bytes());
    out.put32(1);
    out.put32(keep as u32);
    out.put32(drop);
    out.put32(added.len() as u32);
    for id in added {
        out.put(&id.to_le_bytes());
    }
}

pub fn deliver(out: Out) {
    let mut buffer = crate::app::ffi::WireBuffer::new();
    if out.finish(unsafe { &mut *buffer.pointer() }) {
        super::host::deliver(buffer.bytes());
    }
}
