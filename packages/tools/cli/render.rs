use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use astral_core::app::phoenix_nodes::{Node, Prop, SpanRun};
use astral_core::app::{phoenix_sheets, toasts};
use astral_core::wire::properties;
use resvg::tiny_skia::{
    Color, FillRule, IntSize, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};
use ttf_parser::{Face, OutlineBuilder, Tag};

use crate::flags::Flags;

const USAGE: &str = "usage: astral render <sheet|toast> <spec.json|-> [--output <png>] [--width 390] [--scale 2] [--font <ttf>] [--mono <ttf>] [--offline]";
const SHEET_BACKGROUND: u32 = 0xFF2B_2D31;
const TOAST_BACKGROUND: u32 = 0xFF31_3338;
const PLACEHOLDER: u32 = 0x33FF_FFFF;
const DEFAULT_TEXT: u32 = 0xFFF2_F3F5;
const DEFAULT_SIZE: f32 = 15.0;
const LINE_HEIGHT: f32 = 1.25;
const FONT_CANDIDATES: [&str; 4] = [
    "/Library/Fonts/SF-Pro.ttf",
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];
const MONO_CANDIDATES: [&str; 3] = [
    "/System/Library/Fonts/SFNSMono.ttf",
    "/System/Library/Fonts/Supplemental/Courier New.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
];
const SYNTHETIC_BOLD: f32 = 0.035;
const ELLIPSIS: char = '\u{2026}';

pub struct Fonts {
    regular: Vec<u8>,
    mono: Vec<u8>,
}

impl Fonts {
    pub fn load(font: &str, mono: &str) -> Result<Fonts, String> {
        Ok(Fonts {
            regular: usable_font(font, &FONT_CANDIDATES)?,
            mono: usable_font(mono, &MONO_CANDIDATES)?,
        })
    }

    fn face(&self, monospace: bool, weight: f32) -> Option<Face<'_>> {
        let data = if monospace { &self.mono } else { &self.regular };
        let mut face = Face::parse(data, 0).ok()?;
        face.set_variation(Tag::from_bytes(b"wght"), weight);
        Some(face)
    }
}

fn has_weight_axis(face: &Face<'_>) -> bool {
    face.variation_axes()
        .into_iter()
        .any(|axis| axis.tag == Tag::from_bytes(b"wght"))
}

fn outlines(data: &[u8]) -> bool {
    let Ok(face) = Face::parse(data, 0) else {
        return false;
    };
    let Some(glyph) = face.glyph_index('A') else {
        return false;
    };
    let mut builder = PathBuilder::new();
    let mut outline = Outline {
        builder: &mut builder,
        scale: 1.0,
        left: 0.0,
        baseline: 0.0,
    };
    face.outline_glyph(glyph, &mut outline).is_some()
}

fn usable_font(chosen: &str, candidates: &[&str]) -> Result<Vec<u8>, String> {
    if !chosen.is_empty() {
        return std::fs::read(chosen)
            .map_err(|error| format!("Failed to read font {chosen}: {error}"));
    }
    candidates
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .find(|data| outlines(data))
        .ok_or_else(|| {
            format!(
                "none of {} has drawable outlines; pass --font",
                candidates.join(", ")
            )
        })
}

#[derive(Clone)]
struct Run {
    text: String,
    color: u32,
    weight: f32,
    monospace: bool,
    background: Option<u32>,
}

#[derive(Default)]
struct Style {
    direction_row: bool,
    gap: f32,
    padding: [f32; 4],
    margin: [f32; 4],
    justify: String,
    align: String,
    flex: f32,
    width: Option<Length>,
    height: Option<Length>,
    background: Option<u32>,
    radius: f32,
    border_color: Option<u32>,
    border_width: f32,
    opacity: f32,
    font_size: f32,
    max_lines: usize,
    tint: Option<u32>,
}

#[derive(Clone, Copy)]
enum Length {
    Fill,
    Points(f32),
}

enum Content {
    Container,
    Text(Vec<Run>),
    Picture(String),
}

struct Element {
    kind: String,
    style: Style,
    content: Content,
    children: Vec<Element>,
}

struct Frame {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

fn prop<'a>(node: &'a Node, name: &str) -> Option<&'a Prop> {
    node.props()
        .iter()
        .rev()
        .find(|(id, _)| properties::name_of(*id) == Some(name))
        .map(|(_, value)| value)
}

fn number(node: &Node, name: &str) -> Option<f32> {
    match prop(node, name)? {
        Prop::Number(value) => Some(*value as f32),
        Prop::Int(value) => Some(*value as f32),
        _ => None,
    }
}

fn text_prop(node: &Node, name: &str) -> Option<String> {
    match prop(node, name)? {
        Prop::Text(value) => Some(String::from_utf8_lossy(value).into_owned()),
        _ => None,
    }
}

fn color(node: &Node, name: &str) -> Option<u32> {
    match prop(node, name)? {
        Prop::Long(value) => Some(*value),
        _ => None,
    }
}

fn quad(node: &Node, name: &str) -> [f32; 4] {
    match prop(node, name) {
        Some(Prop::Quad(value)) => *value,
        Some(Prop::Number(value)) => [*value as f32; 4],
        _ => [0.0; 4],
    }
}

fn length(node: &Node, name: &str) -> Option<Length> {
    match prop(node, name)? {
        Prop::Text(value) if value == b"fill" => Some(Length::Fill),
        Prop::Number(value) => Some(Length::Points(*value as f32)),
        Prop::Int(value) => Some(Length::Points(*value as f32)),
        _ => None,
    }
}

fn style_of(node: &Node) -> Style {
    Style {
        direction_row: text_prop(node, "direction").as_deref() == Some("row"),
        gap: number(node, "gap").unwrap_or_default(),
        padding: quad(node, "padding"),
        margin: quad(node, "margin"),
        justify: text_prop(node, "justify").unwrap_or_default(),
        align: text_prop(node, "align").unwrap_or_default(),
        flex: number(node, "flex").unwrap_or_default(),
        width: length(node, "width"),
        height: length(node, "height"),
        background: color(node, "background").or_else(|| color(node, "bg")),
        radius: number(node, "radius").unwrap_or_default(),
        border_color: color(node, "borderColor"),
        border_width: number(node, "borderWidth").unwrap_or_default(),
        opacity: number(node, "opacity").unwrap_or(1.0),
        font_size: number(node, "fontSize").unwrap_or(DEFAULT_SIZE),
        max_lines: number(node, "maxLines").map_or(0, |lines| lines as usize),
        tint: color(node, "tint"),
    }
}

fn span_run(span: &SpanRun, weight: f32) -> Run {
    Run {
        text: span.text.clone(),
        color: span.color.unwrap_or(DEFAULT_TEXT),
        weight: if span.bold { 700.0 } else { weight },
        monospace: span.monospace,
        background: span.background,
    }
}

fn runs_of(node: &Node) -> Vec<Run> {
    let weight = number(node, "fontWeight").unwrap_or(400.0);
    if let Some(Prop::Spans(spans)) = prop(node, "spans") {
        return spans.iter().map(|span| span_run(span, weight)).collect();
    }
    let text = text_prop(node, "text")
        .or_else(|| text_prop(node, "value"))
        .unwrap_or_default();
    vec![Run {
        text,
        color: color(node, "color").unwrap_or(DEFAULT_TEXT),
        weight,
        monospace: text_prop(node, "fontFamily").as_deref() == Some("monospace"),
        background: None,
    }]
}

fn element(node: &Node) -> Element {
    let kind = String::from_utf8_lossy(node.kind()).into_owned();
    let content = match kind.as_str() {
        "text" | "input" => Content::Text(runs_of(node)),
        "image" | "player" => Content::Picture(
            text_prop(node, "uri")
                .or_else(|| text_prop(node, "src"))
                .unwrap_or_default(),
        ),
        _ => Content::Container,
    };
    Element {
        kind,
        style: style_of(node),
        content,
        children: node.children().iter().map(element).collect(),
    }
}

struct Layout<'a> {
    fonts: &'a Fonts,
}

struct Line {
    pieces: Vec<(Run, f32)>,
    width: f32,
}

impl Layout<'_> {
    fn advance(&self, run: &Run, text: &str, size: f32) -> f32 {
        let Some(face) = self.fonts.face(run.monospace, run.weight) else {
            return text.chars().count() as f32 * size * 0.5;
        };
        let scale = size / f32::from(face.units_per_em());
        text.chars()
            .map(|character| {
                face.glyph_index(character)
                    .and_then(|glyph| face.glyph_hor_advance(glyph))
                    .map_or(size * 0.5, |advance| f32::from(advance) * scale)
            })
            .sum()
    }

    fn lines(&self, runs: &[Run], size: f32, max_width: f32, max_lines: usize) -> Vec<Line> {
        let mut lines = vec![Line {
            pieces: Vec::new(),
            width: 0.0,
        }];
        for run in runs {
            for (index, paragraph) in run.text.split('\n').enumerate() {
                if index > 0 {
                    lines.push(Line {
                        pieces: Vec::new(),
                        width: 0.0,
                    });
                }
                for word in paragraph.split_inclusive(' ') {
                    let width = self.advance(run, word, size);
                    let trimmed = self.advance(run, word.trim_end(), size);
                    let current = lines.last_mut().expect("at least one line");
                    if current.width + trimmed > max_width && current.width > 0.0 {
                        lines.push(Line {
                            pieces: Vec::new(),
                            width: 0.0,
                        });
                    }
                    let current = lines.last_mut().expect("at least one line");
                    let piece = Run {
                        text: word.to_owned(),
                        ..run.clone()
                    };
                    current.pieces.push((piece, width));
                    current.width += width;
                }
            }
        }
        if max_lines > 0 && lines.len() > max_lines {
            lines.truncate(max_lines);
            if let Some((piece, width)) = lines.last_mut().and_then(|line| line.pieces.last_mut()) {
                piece.text = format!("{}{ELLIPSIS}", piece.text.trim_end());
                *width = self.advance(piece, &piece.text.clone(), size);
            }
        }
        lines
    }

    fn text_size(&self, element: &Element, max_width: f32) -> (f32, f32) {
        let Content::Text(runs) = &element.content else {
            return (0.0, 0.0);
        };
        let size = element.style.font_size;
        let lines = self.lines(runs, size, max_width.max(1.0), element.style.max_lines);
        let width = lines.iter().map(|line| line.width).fold(0.0, f32::max);
        (
            width.min(max_width),
            lines.len() as f32 * size * LINE_HEIGHT,
        )
    }

    fn fixed(length: Option<Length>, available: f32) -> Option<f32> {
        match length? {
            Length::Fill => Some(available),
            Length::Points(points) => Some(points),
        }
    }

    fn measure(&self, element: &Element, available: f32) -> (f32, f32) {
        let style = &element.style;
        let horizontal = style.padding[0] + style.padding[2];
        let vertical = style.padding[1] + style.padding[3];
        let outer = available - style.margin[0] - style.margin[2];
        let width = Self::fixed(style.width, outer);
        let inner = width.unwrap_or(outer) - horizontal;
        let (content_width, content_height) = match &element.content {
            Content::Text(_) => self.text_size(element, inner),
            Content::Picture(_) => {
                let side = width.unwrap_or(inner);
                (side, Self::fixed(style.height, side).unwrap_or(side))
            }
            Content::Container => self.children_size(element, inner),
        };
        let measured_width = width.unwrap_or(content_width + horizontal);
        let measured_height = match style.height {
            Some(Length::Points(points)) => points,
            _ => content_height + vertical,
        };
        (measured_width, measured_height)
    }

    fn children_size(&self, element: &Element, inner: f32) -> (f32, f32) {
        let children = &element.children;
        if children.is_empty() {
            return (0.0, 0.0);
        }
        let gaps = element.style.gap * (children.len() - 1) as f32;
        if element.kind == "stack" {
            return children
                .iter()
                .map(|child| self.measure(child, inner))
                .fold(
                    (0.0, 0.0),
                    |(width, height), (child_width, child_height)| {
                        (width.max(child_width), height.max(child_height))
                    },
                );
        }
        if !element.style.direction_row {
            let sizes: Vec<_> = children
                .iter()
                .map(|child| self.outer(child, inner))
                .collect();
            let width = sizes.iter().map(|size| size.0).fold(0.0, f32::max);
            return (width, sizes.iter().map(|size| size.1).sum::<f32>() + gaps);
        }
        let widths = self.row_widths(element, inner);
        let height = children
            .iter()
            .zip(&widths)
            .map(|(child, width)| self.outer(child, *width).1)
            .fold(0.0, f32::max);
        (widths.iter().sum::<f32>() + gaps, height)
    }

    fn outer(&self, element: &Element, available: f32) -> (f32, f32) {
        let (width, height) = self.measure(element, available);
        let margin = element.style.margin;
        (
            width + margin[0] + margin[2],
            height + margin[1] + margin[3],
        )
    }

    fn row_widths(&self, element: &Element, inner: f32) -> Vec<f32> {
        let children = &element.children;
        let gaps = element.style.gap * children.len().saturating_sub(1) as f32;
        let mut widths: Vec<f32> = children
            .iter()
            .map(|child| {
                if child.style.flex > 0.0 {
                    0.0
                } else {
                    self.outer(child, inner).0
                }
            })
            .collect();
        let used: f32 = widths.iter().sum::<f32>() + gaps;
        let flex: f32 = children.iter().map(|child| child.style.flex).sum();
        if flex > 0.0 {
            let share = (inner - used).max(0.0) / flex;
            for (width, child) in widths.iter_mut().zip(children) {
                if child.style.flex > 0.0 {
                    *width = share * child.style.flex;
                }
            }
        }
        widths
    }

    fn place<'tree>(
        &self,
        element: &'tree Element,
        frame: Frame,
        inherited: f32,
        out: &mut Vec<(Frame, &'tree Element, f32)>,
    ) {
        let style = &element.style;
        let inner_left = frame.left + style.padding[0];
        let inner_top = frame.top + style.padding[1];
        let inner_width = frame.width - style.padding[0] - style.padding[2];
        let inner_height = frame.height - style.padding[1] - style.padding[3];
        out.push((frame, element, inherited));
        let inherited = inherited * style.opacity;
        if element.children.is_empty() {
            return;
        }
        if element.kind == "stack" {
            for child in &element.children {
                self.place(
                    child,
                    Frame {
                        left: inner_left,
                        top: inner_top,
                        width: inner_width,
                        height: inner_height,
                    },
                    inherited,
                    out,
                );
            }
            return;
        }
        let row = style.direction_row;
        let main_sizes: Vec<f32> = if row {
            self.row_widths(element, inner_width)
        } else {
            element
                .children
                .iter()
                .map(|child| self.outer(child, inner_width).1)
                .collect()
        };
        let mut main_sizes = main_sizes;
        let available_main = if row { inner_width } else { inner_height };
        let gaps = style.gap * (element.children.len() - 1) as f32;
        let mut free = available_main - main_sizes.iter().sum::<f32>() - gaps;
        let flex: f32 = element.children.iter().map(|child| child.style.flex).sum();
        if !row && flex > 0.0 && free > 0.0 {
            for (size, child) in main_sizes.iter_mut().zip(&element.children) {
                *size += free * child.style.flex / flex;
            }
            free = 0.0;
        }
        let (mut cursor, spacing) = match style.justify.as_str() {
            "center" => (free.max(0.0) / 2.0, style.gap),
            "end" => (free.max(0.0), style.gap),
            "between" | "space-between" if element.children.len() > 1 => (
                0.0,
                style.gap + free.max(0.0) / (element.children.len() - 1) as f32,
            ),
            _ => (0.0, style.gap),
        };
        for (child, main) in element.children.iter().zip(main_sizes) {
            let margin = child.style.margin;
            let cross_available = if row { inner_height } else { inner_width };
            let natural = if row {
                self.outer(child, main).1
            } else {
                self.outer(child, inner_width).0
            };
            let stretch = style.align.is_empty() || style.align == "stretch";
            let explicit = if row {
                child.style.height
            } else {
                child.style.width
            };
            let cross = match explicit {
                Some(Length::Points(points)) => {
                    points
                        + if row {
                            margin[1] + margin[3]
                        } else {
                            margin[0] + margin[2]
                        }
                }
                Some(Length::Fill) => cross_available,
                None if stretch => cross_available,
                None => natural.min(cross_available),
            };
            let offset = match style.align.as_str() {
                "center" => (cross_available - cross) / 2.0,
                "end" => cross_available - cross,
                _ => 0.0,
            };
            let child_frame = if row {
                Frame {
                    left: inner_left + cursor + margin[0],
                    top: inner_top + offset + margin[1],
                    width: main - margin[0] - margin[2],
                    height: cross - margin[1] - margin[3],
                }
            } else {
                Frame {
                    left: inner_left + offset + margin[0],
                    top: inner_top + cursor + margin[1],
                    width: cross - margin[0] - margin[2],
                    height: main - margin[1] - margin[3],
                }
            };
            self.place(child, child_frame, inherited, out);
            cursor += main + spacing;
        }
    }
}

struct Outline<'a> {
    builder: &'a mut PathBuilder,
    scale: f32,
    left: f32,
    baseline: f32,
}

impl Outline<'_> {
    fn point(&self, horizontal: f32, vertical: f32) -> (f32, f32) {
        (
            self.left + horizontal * self.scale,
            self.baseline - vertical * self.scale,
        )
    }
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, horizontal: f32, vertical: f32) {
        let (left, top) = self.point(horizontal, vertical);
        self.builder.move_to(left, top);
    }

    fn line_to(&mut self, horizontal: f32, vertical: f32) {
        let (left, top) = self.point(horizontal, vertical);
        self.builder.line_to(left, top);
    }

    fn quad_to(&mut self, control_x: f32, control_y: f32, horizontal: f32, vertical: f32) {
        let control = self.point(control_x, control_y);
        let end = self.point(horizontal, vertical);
        self.builder.quad_to(control.0, control.1, end.0, end.1);
    }

    fn curve_to(
        &mut self,
        first_x: f32,
        first_y: f32,
        second_x: f32,
        second_y: f32,
        horizontal: f32,
        vertical: f32,
    ) {
        let first = self.point(first_x, first_y);
        let second = self.point(second_x, second_y);
        let end = self.point(horizontal, vertical);
        self.builder
            .cubic_to(first.0, first.1, second.0, second.1, end.0, end.1);
    }

    fn close(&mut self) {
        self.builder.close();
    }
}

fn paint(argb: u32, opacity: f32) -> Paint<'static> {
    let [alpha, red, green, blue] = argb.to_be_bytes();
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(
        red,
        green,
        blue,
        (f32::from(alpha) * opacity).round() as u8,
    ));
    paint.anti_alias = true;
    paint
}

fn rounded(frame: &Frame, radius: f32) -> Option<resvg::tiny_skia::Path> {
    let radius = radius
        .min(frame.width / 2.0)
        .min(frame.height / 2.0)
        .max(0.0);
    if radius <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(
            frame.left,
            frame.top,
            frame.width,
            frame.height,
        )?));
    }
    let kappa = 0.552_284_8 * radius;
    let (left, top, right, bottom) = (
        frame.left,
        frame.top,
        frame.left + frame.width,
        frame.top + frame.height,
    );
    let mut builder = PathBuilder::new();
    builder.move_to(left + radius, top);
    builder.line_to(right - radius, top);
    builder.cubic_to(
        right - radius + kappa,
        top,
        right,
        top + radius - kappa,
        right,
        top + radius,
    );
    builder.line_to(right, bottom - radius);
    builder.cubic_to(
        right,
        bottom - radius + kappa,
        right - radius + kappa,
        bottom,
        right - radius,
        bottom,
    );
    builder.line_to(left + radius, bottom);
    builder.cubic_to(
        left + radius - kappa,
        bottom,
        left,
        bottom - radius + kappa,
        left,
        bottom - radius,
    );
    builder.line_to(left, top + radius);
    builder.cubic_to(
        left,
        top + radius - kappa,
        left + radius - kappa,
        top,
        left + radius,
        top,
    );
    builder.close();
    builder.finish()
}

struct Painter<'a> {
    pixmap: Pixmap,
    transform: Transform,
    layout: Layout<'a>,
    images: HashMap<String, Option<Pixmap>>,
    offline: bool,
}

impl Painter<'_> {
    fn fill(&mut self, frame: &Frame, radius: f32, argb: u32, opacity: f32) {
        if let Some(path) = rounded(frame, radius) {
            self.pixmap.fill_path(
                &path,
                &paint(argb, opacity),
                FillRule::Winding,
                self.transform,
                None,
            );
        }
    }

    fn border(&mut self, frame: &Frame, style: &Style, opacity: f32) {
        let Some(argb) = style.border_color.filter(|_| style.border_width > 0.0) else {
            return;
        };
        let half = style.border_width / 2.0;
        let inset = Frame {
            left: frame.left + half,
            top: frame.top + half,
            width: frame.width - style.border_width,
            height: frame.height - style.border_width,
        };
        if let Some(path) = rounded(&inset, style.radius - half) {
            let stroke = Stroke {
                width: style.border_width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint(argb, opacity), &stroke, self.transform, None);
        }
    }

    fn glyphs(&mut self, run: &Run, size: f32, left: f32, baseline: f32, opacity: f32) {
        let Some(face) = self.layout.fonts.face(run.monospace, run.weight) else {
            return;
        };
        let scale = size / f32::from(face.units_per_em());
        let mut builder = PathBuilder::new();
        let mut cursor = left;
        for character in run.text.chars() {
            let Some(glyph) = face.glyph_index(character) else {
                cursor += size * 0.5;
                continue;
            };
            let mut outline = Outline {
                builder: &mut builder,
                scale,
                left: cursor,
                baseline,
            };
            face.outline_glyph(glyph, &mut outline);
            cursor += face
                .glyph_hor_advance(glyph)
                .map_or(size * 0.5, |advance| f32::from(advance) * scale);
        }
        let Some(path) = builder.finish() else { return };
        let paint = paint(run.color, opacity);
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
        if run.weight >= 600.0 && !has_weight_axis(&face) {
            let stroke = Stroke {
                width: size * SYNTHETIC_BOLD,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, self.transform, None);
        }
    }

    fn text(&mut self, element: &Element, frame: &Frame, opacity: f32) {
        let Content::Text(runs) = &element.content else {
            return;
        };
        let style = &element.style;
        let size = style.font_size;
        let inner = Frame {
            left: frame.left + style.padding[0],
            top: frame.top + style.padding[1],
            width: frame.width - style.padding[0] - style.padding[2],
            height: frame.height - style.padding[1] - style.padding[3],
        };
        let lines = self
            .layout
            .lines(runs, size, inner.width.max(1.0), style.max_lines);
        let line_height = size * LINE_HEIGHT;
        let block = lines.len() as f32 * line_height;
        let mut top = if element.kind == "input" {
            inner.top + (inner.height - block).max(0.0) / 2.0
        } else {
            inner.top
        };
        for line in lines {
            let mut left = inner.left;
            let baseline = top + size * 0.95 + (line_height - size) / 2.0;
            for (run, width) in line.pieces {
                if let Some(background) = run.background {
                    let highlight = Frame {
                        left,
                        top,
                        width,
                        height: line_height,
                    };
                    self.fill(&highlight, 4.0, background, opacity);
                }
                self.glyphs(&run, size, left, baseline, opacity);
                left += width;
            }
            top += line_height;
        }
    }

    fn fetch(&mut self, uri: &str) -> Option<Pixmap> {
        if let Some(cached) = self.images.get(uri) {
            return cached.clone();
        }
        let loaded = if uri.starts_with("https://") && !self.offline {
            ureq::get(uri)
                .timeout(Duration::from_secs(5))
                .call()
                .ok()
                .and_then(|response| {
                    let mut bytes = Vec::new();
                    std::io::Read::read_to_end(&mut response.into_reader(), &mut bytes).ok()?;
                    Pixmap::decode_png(&bytes).ok()
                })
        } else if Path::new(uri).is_file() {
            Pixmap::load_png(uri).ok()
        } else {
            None
        };
        self.images.insert(uri.to_owned(), loaded.clone());
        loaded
    }

    fn picture(&mut self, element: &Element, frame: &Frame, opacity: f32) {
        let Content::Picture(uri) = &element.content else {
            return;
        };
        let style = &element.style;
        let Some(image) = self.fetch(uri) else {
            self.fill(
                frame,
                style.radius.max(if uri.starts_with("res://") {
                    frame.width / 2.0
                } else {
                    0.0
                }),
                style.tint.unwrap_or(PLACEHOLDER),
                opacity * 0.6,
            );
            return;
        };
        let Some(path) = rounded(frame, style.radius) else {
            return;
        };
        let size = IntSize::from_wh(self.pixmap.width(), self.pixmap.height());
        let mut mask = size.and_then(|size| Mask::new(size.width(), size.height()));
        if let Some(mask) = mask.as_mut() {
            mask.fill_path(&path, FillRule::Winding, true, self.transform);
        }
        let scale = (frame.width / image.width() as f32).max(frame.height / image.height() as f32);
        let left = frame.left + (frame.width - image.width() as f32 * scale) / 2.0;
        let top = frame.top + (frame.height - image.height() as f32 * scale) / 2.0;
        let placement = self
            .transform
            .pre_translate(left, top)
            .pre_scale(scale, scale);
        let paint = PixmapPaint {
            opacity,
            ..PixmapPaint::default()
        };
        self.pixmap
            .draw_pixmap(0, 0, image.as_ref(), &paint, placement, mask.as_ref());
    }

    fn draw(&mut self, element: &Element, frame: &Frame, parent_opacity: f32) {
        let opacity = parent_opacity * element.style.opacity;
        if let Some(background) = element.style.background {
            self.fill(frame, element.style.radius, background, opacity);
        }
        self.border(frame, &element.style, opacity);
        match element.content {
            Content::Text(_) => self.text(element, frame, opacity),
            Content::Picture(_) => self.picture(element, frame, opacity),
            Content::Container => {}
        }
    }
}

fn read_spec(source: &str) -> Result<serde_json::Value, String> {
    let text = if source == "-" {
        std::io::read_to_string(std::io::stdin()).map_err(|error| error.to_string())?
    } else {
        std::fs::read_to_string(source)
            .map_err(|error| format!("Failed to read {source}: {error}"))?
    };
    serde_json::from_str(&text).map_err(|error| format!("Failed to parse {source}: {error}"))
}

pub fn png(
    kind: &str,
    spec: &serde_json::Value,
    width: f32,
    scale: f32,
    fonts: &Fonts,
    offline: bool,
) -> Result<Vec<u8>, String> {
    let (node, background) = match kind {
        "sheet" => (phoenix_sheets::preview(spec), SHEET_BACKGROUND),
        "toast" => (toasts::preview(spec), TOAST_BACKGROUND),
        other => return Err(format!("unknown kind {other}\n{USAGE}")),
    };
    let root = element(&node);
    let layout = Layout { fonts };
    let (_, height) = layout.outer(&root, width);
    let mut frames = Vec::new();
    let margin = root.style.margin;
    let root_frame = Frame {
        left: margin[0],
        top: margin[1],
        width: width - margin[0] - margin[2],
        height: height - margin[1] - margin[3],
    };
    layout.place(&root, root_frame, 1.0, &mut frames);
    let pixel_width = (width * scale).ceil() as u32;
    let pixel_height = (height.max(1.0) * scale).ceil() as u32;
    let mut pixmap = Pixmap::new(pixel_width, pixel_height).ok_or("the render is empty")?;
    let [alpha, red, green, blue] = background.to_be_bytes();
    pixmap.fill(Color::from_rgba8(red, green, blue, alpha));
    let mut painter = Painter {
        pixmap,
        transform: Transform::from_scale(scale, scale),
        layout: Layout { fonts },
        images: HashMap::new(),
        offline,
    };
    for (frame, element, inherited) in &frames {
        painter.draw(element, frame, *inherited);
    }
    painter
        .pixmap
        .encode_png()
        .map_err(|error| error.to_string())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("render")
        .string("output", "")
        .string("width", "390")
        .string("scale", "2")
        .string("font", "")
        .string("mono", "")
        .boolean("offline")
        .parse(arguments)?;
    let [kind, source] = flags.rest.as_slice() else {
        return Err(USAGE.into());
    };
    let spec = read_spec(source)?;
    let width: f32 = flags
        .get("width")
        .parse()
        .map_err(|_| "--width must be a number")?;
    let scale: f32 = flags
        .get("scale")
        .parse()
        .map_err(|_| "--scale must be a number")?;
    let fonts = Fonts::load(&flags.get("font"), &flags.get("mono"))?;
    let bytes = png(kind, &spec, width, scale, &fonts, flags.flag("offline"))?;
    let output = match flags.get("output") {
        path if path.is_empty() => format!(
            "{}.png",
            Path::new(source)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|_| source != "-")
                .unwrap_or(kind)
        ),
        path => path,
    };
    std::fs::write(&output, bytes).map_err(|error| format!("Failed to write {output}: {error}"))?;
    println!("{output}");
    Ok(())
}
