use super::fast_map::{HashMap, HashSet};
use super::tag::{Op, Tag};
use crate::lua::enums::{BubbleGrouping, ReplyPlacement, TimePlacement};
use core::ffi::{c_char, c_int};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use super::abi::{Callback, Tracked};
use super::children::discord_children;
use super::cursor::Cursor;
use super::format::{Span, child, find_string, property_cursor, spans_of, type_is, wire_child_list, wire_creation};
use super::ids::{avatar_user, current_channel, prefixed, wire_set_current_channel};
use super::insert::{INSERT_CAPACITY, wire_inserted_children};
use super::message_text::wire_apply_message_text;
use super::out::{AstralWireBuffer, Out};
use super::patch::{message_of_identifier, read_identifier, wire_mark_refresh_busy, wire_patching_active};
use super::properties;

const OPAQUE_ALPHA: u32 = 0xFF;
const LUMA_RED: u32 = 299;
const LUMA_GREEN: u32 = 587;
const LUMA_BLUE: u32 = 114;
const LUMA_SCALE: u32 = 1000;
const DARK_LUMA: u32 = 64;

pub const TRACK_NONE: u8 = 0;
pub const TRACK_AUTHOR: u8 = 1;
pub const TRACK_AVATAR: u8 = 2;
pub const TRACK_AVATAR_IMAGE: u8 = 3;
pub const TRACK_CHANNEL: u8 = 4;
pub const TRACK_TIMESTAMP: u8 = 5;

const TRACK_CAPACITY: usize = 32768;
const MAX_TAGS: usize = 4;
const MAX_BADGES: usize = 1024;
const MAX_BADGE_LABEL: usize = 12;
const BADGE_HEIGHT: f64 = 16.0;
const BADGE_RADIUS: f64 = 8.0;
const BADGE_JOINER: &[u8] = " · ".as_bytes();
const MAX_DECORATED: usize = 4096;
const MAX_TAGGED_CHILDREN: usize = 64;
const MERGED_CHILDREN: usize = 68;
const FIRST_TAG_ID: i32 = 0x7b00_0000;
const TAG_ID_RANGE: i32 = 0x00f0_0000;

const ROW_CAPACITY: usize = 512;
const MEDIA_CAPACITY: usize = 512;
const INSIDE_CAPACITY: usize = 256;
const BUBBLE_CHILDREN: usize = 4;
const BUBBLE_BLOCKS: usize = 6;
const STICKER_DEPTH: usize = 8;
const EMBEDDED_MEDIA_DEPTH: usize = 12;
const EMBEDDED_MEDIA_NODES: usize = 128;
const TIME_TEXT_CAPACITY: usize = 48;

const ICON_TAG_SIZE: f64 = 16.0;
const CONTENT_PREFIX: &[u8] = b"message.content:";
const FORWARDED_MESSAGE: &[u8] = b"forwarded-message";
const FORWARDED_CAPACITY: usize = 256;
const FORWARDED_WRAPPER_DEPTH: usize = 2;
const BUBBLE_PADDING: [f32; 4] = [14.0, 10.0, 14.0, 10.0];
const MEDIA_BLOCK_PADDING: [f32; 4] = [0.0, 8.0, 0.0, 0.0];
const MEDIA_SIZE_DEPTH: usize = 8;
const AVATAR_PREFIX: &[u8] = b"message.avatar:";
const MEDIA_SIZE_NODES: usize = 32;
const MEDIA_INSET: f32 = 8.0;
const REPLY_PADDING: [f32; 4] = [8.0, 3.0, 8.0, 3.0];
const NO_PADDING: [f32; 4] = [0.0; 4];
const AVATAR_DECORATION_INSET: f32 = 4.0;
const SQUARED_CORNER_RATIO: f64 = 0.3;
const CORNER_TOP_LEFT: i32 = 1;
const CORNER_TOP_RIGHT: i32 = 2;
const CORNER_BOTTOM_LEFT: i32 = 4;
const CORNER_BOTTOM_RIGHT: i32 = 8;
const CORNERS_ALL: i32 = 15;
const GROUP_GAP: f32 = 4.0;
const REPLY_RADIUS: f64 = 9.0;
const QUOTE_PADDING: [f32; 4] = [8.0, 4.0, 8.0, 4.0];
const QUOTE_COLOR: i64 = 0x2600_0000;

const TAG_ORIGINAL_POSTER: c_int = 1;
const TAG_ICON: c_int = 2;
const TAG_TEXT: c_int = 3;
const TAG_BARS: c_int = 4;

const ICON_CACHE_SIZE: usize = 8;
const MAX_ICON_FILE_BYTES: usize = 64 * 1024;
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AstralTag {
    pub text: [c_char; 32],
    pub action_id: [c_char; 96],
    pub background: u32,
    pub foreground: u32,
    pub gradient: [u32; 3],
    pub gradient_count: u32,
    pub shape: c_int,
    pub icon: [c_char; 512],
    pub tint: u32,
    pub sheen: u32,
    pub joins_badge: u32,
    pub trailing: u32,
}

impl AstralTag {
    pub const fn zeroed() -> Self {
        AstralTag {
            text: [0; 32],
            action_id: [0; 96],
            background: 0,
            foreground: 0,
            gradient: [0; 3],
            gradient_count: 0,
            shape: 0,
            icon: [0; 512],
            tint: 0,
            sheen: 0,
            joins_badge: 0,
            trailing: 0,
        }
    }
}

#[repr(C)]
pub struct Decorated {
    pub parent: i32,
    pub tags: [i32; MAX_TAGS * 4],
    pub count: u32,
    pub roots: [i32; MAX_TAGS],
    pub root_count: u32,
    pub message: u64,
    pub signature: u64,
}

#[repr(C)]
pub struct AstralDecorationContext {
    pub prefix: *const c_char,
    pub message_id: u64,
    pub user_id: u64,
    pub channel_id: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AstralWireStats {
    pub authors: u64,
    pub with_user: u64,
    pub with_channel: u64,
    pub tagged: u64,
}

#[repr(C)]
pub struct AstralMessageBackgroundContext {
    pub message_id: u64,
    pub user_id: u64,
    pub channel_id: u64,
}

#[repr(C)]
#[derive(Default)]
pub struct AstralMessageBackgroundStyle {
    pub color: u32,
    pub radius: f64,
    pub bubble: c_int,
    pub reply: ReplyPlacement,
    pub name_inside: c_int,
    pub time: TimePlacement,
    pub padding_x: f64,
    pub padding_y: f64,
    pub grouping: BubbleGrouping,
    pub surface: BubbleSurface,
}

pub const MEDIA_CORNERS_UNCHANGED: c_int = 0;
pub const MEDIA_CORNERS_CONCENTRIC: c_int = 1;
pub const MEDIA_CORNERS_FLUSH: c_int = 2;
pub const MEDIA_CORNERS_REROUND: c_int = 3;
const DISCORD_MEDIA_RADIUS: f64 = 8.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleSurface {
    pub blur: f64,
    pub circular: c_int,
    pub media_corners: c_int,
    pub round_outer: c_int,
    pub group_spacing: f64,
    pub group_gap: f64,
    pub roomy: c_int,
    pub border_color: u32,
    pub border_width: f64,
}

impl Default for BubbleSurface {
    fn default() -> Self {
        Self {
            blur: 0.0,
            circular: 0,
            media_corners: MEDIA_CORNERS_UNCHANGED,
            round_outer: 0,
            group_spacing: -1.0,
            group_gap: -1.0,
            roomy: 0,
            border_color: 0,
            border_width: 0.0,
        }
    }
}

pub type AstralDecorator = unsafe extern "C" fn(*const AstralDecorationContext, *mut AstralTag, usize) -> usize;
pub type AstralMessageBackgroundDecorator =
    unsafe extern "C" fn(*const AstralMessageBackgroundContext, *mut AstralMessageBackgroundStyle) -> c_int;

static DECORATOR: Callback = Callback::new();
static BACKGROUND_DECORATOR: Callback = Callback::new();
static TRACKING: AtomicBool = AtomicBool::new(false);
static FORWARDED: Mutex<Option<HashSet<i32>>> = Mutex::new(None);
static NEXT_TAG_ID: AtomicI32 = AtomicI32::new(FIRST_TAG_ID);

static STAT_AUTHORS: AtomicU64 = AtomicU64::new(0);
static STAT_WITH_USER: AtomicU64 = AtomicU64::new(0);
static STAT_WITH_CHANNEL: AtomicU64 = AtomicU64::new(0);
static STAT_TAGGED: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Tags {
    nodes: Vec<i32>,
    roots: Vec<i32>,
    trailing: Vec<i32>,
    absorbed: i32,
    message: u64,
    signature: u64,
}

#[derive(Clone, Default)]
struct Block {
    id: i32,
    parent: i32,
    media: bool,
    card: i32,
    card_color: u32,
    card_radius: f64,
    accent: i32,
    accent_color: u32,
    padding: [f32; 4],
    margin: [f32; 4],
    children: Vec<i32>,
    wide: bool,
    has_content: bool,
    sticker: bool,
    media_node: bool,
    sized: Vec<SizedNode>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SizedNode {
    id: i32,
    width: f64,
    height: f64,
    radius: Option<f64>,
}

#[derive(Default)]
struct Row {
    id: i32,
    message: u64,
    user: u64,
    channel: u64,
    original_color: u32,
    applied_color: u32,
    original_radius: f64,
    applied_radius: f64,
    applied_padding: [f32; 4],
    has_original: bool,
    active: bool,
    bubble: bool,
    reply_shown: ReplyPlacement,
    column: i32,
    reply: i32,
    reply_bar: i32,
    bar_children: Vec<i32>,
    bar_padding: [f32; 4],
    bar_margin: [f32; 4],
    reply_width_fill: bool,
    quoted_in: i32,
    quote_box: i32,
    media_host: i32,
    header: i32,
    timestamp: i32,
    time_parent: i32,
    time_parent_children: Vec<i32>,
    time_text: Vec<u8>,
    column_children: Vec<i32>,
    name_shown: bool,
    avatar: i32,
    avatar_margin: [f32; 4],
    avatar_shifted: bool,
    corners: i32,
    grouping: BubbleGrouping,
    group_start: bool,
    group_end: bool,
    inner: i32,
    inner_padding: [f32; 4],
    inner_applied: Option<[f32; 4]>,
    merged: bool,
    column_flex: Option<f64>,
    column_fill: Option<bool>,
    time_shown: TimePlacement,
    blocks: Vec<Block>,
    shown_blocks: usize,
    surface: BubbleSurface,
}

#[derive(Default)]
struct Backgrounds {
    rows: HashMap<i32, Row>,
    inside: Vec<i32>,
}

struct LateBlocks<'a> {
    contents: &'a [i32],
    media: &'a [i32],
    stickers: &'a [i32],
}

#[derive(Clone, Copy)]
enum LateBlockKind {
    Content,
    Media,
    Sticker,
}

#[derive(Clone, Copy, Default)]
struct ListedRow {
    id: i32,
    message: u64,
    user: u64,
    content: i32,
}

type Icons = Vec<(Vec<u8>, Vec<u8>)>;
type InlineTimes = HashMap<u64, (i32, Vec<u8>)>;

static TRACKED: Mutex<Option<HashMap<i32, Tracked>>> = Mutex::new(None);
static AUTHORS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static UNAUTHORED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static AUTHORS_LEARNED: AtomicBool = AtomicBool::new(false);
static DECORATED: Mutex<Option<HashMap<i32, Tags>>> = Mutex::new(None);
static BADGES: Mutex<Option<HashMap<i32, Vec<u8>>>> = Mutex::new(None);
static BACKGROUNDS: Mutex<Option<Backgrounds>> = Mutex::new(None);
static INLINE_TIMES: Mutex<Option<InlineTimes>> = Mutex::new(None);
static ENSURED_TIMES: Mutex<Option<HashMap<u64, Vec<u8>>>> = Mutex::new(None);
static ICONS: Mutex<(Icons, usize)> = Mutex::new((Vec::new(), 0));

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn with_tracked<T>(work: impl FnOnce(&mut HashMap<i32, Tracked>) -> T) -> T {
    let mut guard = lock(&TRACKED);
    work(guard.get_or_insert_with(HashMap::default))
}

fn with_decorated<T>(work: impl FnOnce(&mut HashMap<i32, Tags>) -> T) -> T {
    let mut guard = lock(&DECORATED);
    work(guard.get_or_insert_with(HashMap::default))
}

fn with_backgrounds<T>(work: impl FnOnce(&mut Backgrounds) -> T) -> T {
    let mut guard = lock(&BACKGROUNDS);
    work(guard.get_or_insert_with(Backgrounds::default))
}

fn with_inline_times<T>(work: impl FnOnce(&mut InlineTimes) -> T) -> T {
    let mut guard = lock(&INLINE_TIMES);
    work(guard.get_or_insert_with(HashMap::default))
}

pub fn tracked(id: i32) -> Option<Tracked> {
    with_tracked(|tracked| tracked.get(&id).copied()).filter(|slot| slot.kind != TRACK_NONE)
}

pub fn tracked_value(id: i32, kind: u8) -> Option<u64> {
    tracked(id).filter(|slot| slot.kind == kind).map(|slot| slot.value)
}

fn track(tracked: &mut HashMap<i32, Tracked>, id: i32, kind: u8, value: u64) {
    if tracked.len() < TRACK_CAPACITY || tracked.contains_key(&id) {
        tracked.insert(id, Tracked { id, kind, value });
    }
}

fn kind_of(tracked: &HashMap<i32, Tracked>, id: i32) -> u8 {
    tracked.get(&id).map_or(TRACK_NONE, |slot| slot.kind)
}

fn author_slot(message: u64) -> usize {
    (message % TRACK_CAPACITY as u64) as usize
}

const MAX_UNAUTHORED: usize = 256;

fn remember_author(message: u64, user: u64) {
    let mut authors = lock(&AUTHORS);
    if authors.is_empty() {
        authors.resize(TRACK_CAPACITY, (0, 0));
    }
    let slot = &mut authors[author_slot(message)];
    if *slot == (message, user) {
        return;
    }
    *slot = (message, user);
    drop(authors);
    if forget_unauthored(message) {
        AUTHORS_LEARNED.store(true, Ordering::Release);
    }
}

fn note_unauthored(message: u64) {
    let mut unauthored = lock(&UNAUTHORED);
    if unauthored.contains(&message) {
        return;
    }
    if unauthored.len() >= MAX_UNAUTHORED {
        unauthored.remove(0);
    }
    unauthored.push(message);
}

fn forget_unauthored(message: u64) -> bool {
    let mut unauthored = lock(&UNAUTHORED);
    let Some(position) = unauthored.iter().position(|entry| *entry == message) else {
        return false;
    };
    unauthored.swap_remove(position);
    true
}

pub fn authors_learned() -> bool {
    AUTHORS_LEARNED.load(Ordering::Acquire)
}

pub fn mark_authors_learned() {
    AUTHORS_LEARNED.store(true, Ordering::Release);
}

pub fn take_authors_learned() -> bool {
    AUTHORS_LEARNED.swap(false, Ordering::AcqRel)
}

pub fn author_of(message: u64) -> u64 {
    if message == 0 {
        return 0;
    }
    let authors = lock(&AUTHORS);
    authors
        .get(author_slot(message))
        .filter(|entry| entry.0 == message)
        .map_or(0, |entry| entry.1)
}

#[unsafe(export_name = "wireMessageAuthor")]
pub extern "C" fn wire_message_author(message: u64) -> u64 {
    author_of(message)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_set_decorator(decorator: Option<AstralDecorator>) {
    DECORATOR.set(decorator);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_set_message_background_decorator(decorator: Option<AstralMessageBackgroundDecorator>) {
    BACKGROUND_DECORATOR.set(decorator);
}

pub fn set_tracking(enabled: bool) {
    TRACKING.store(enabled, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_stats() -> AstralWireStats {
    AstralWireStats {
        authors: STAT_AUTHORS.load(Ordering::Relaxed),
        with_user: STAT_WITH_USER.load(Ordering::Relaxed),
        with_channel: STAT_WITH_CHANNEL.load(Ordering::Relaxed),
        tagged: STAT_TAGGED.load(Ordering::Relaxed),
    }
}

fn tag_id() -> i32 {
    NEXT_TAG_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
            Some(if id + 1 >= FIRST_TAG_ID + TAG_ID_RANGE {
                FIRST_TAG_ID
            } else {
                id + 1
            })
        })
        .unwrap_or(FIRST_TAG_ID)
}

#[unsafe(export_name = "wireAllocateNode")]
pub extern "C" fn wire_allocate_node() -> i32 {
    tag_id()
}

#[unsafe(export_name = "wireRowMessage")]
pub extern "C" fn wire_row_message(row: i32) -> u64 {
    with_backgrounds(|backgrounds| {
        backgrounds
            .rows
            .get(&row)
            .filter(|state| state.has_original)
            .map_or(0, |state| state.message)
    })
}

fn field(text: &[c_char]) -> &[u8] {
    let length = text.iter().position(|byte| *byte == 0).unwrap_or(text.len());
    unsafe { core::slice::from_raw_parts(text.as_ptr().cast::<u8>(), length) }
}

fn put_original_once(out: &mut Out, original: &[u8], changed: &mut c_int) {
    if *changed == 0 {
        out.put(original);
    }
    *changed = 1;
}

struct Batch<'a> {
    bytes: &'a [u8],
    spans: &'a [Span],
}

impl<'a> Batch<'a> {
    fn creation(&self, id: i32) -> Option<&'a Span> {
        unsafe { wire_creation(self.spans.as_ptr(), self.spans.len(), id).as_ref() }
    }

    fn list(&self, id: i32) -> Option<&'a Span> {
        unsafe { wire_child_list(self.bytes.as_ptr(), self.spans.as_ptr(), self.spans.len(), id).as_ref() }
    }

    fn child(&self, span: &Span, position: u32) -> i32 {
        child(self.bytes, span, position)
    }

    fn children(&self, span: &Span, limit: usize) -> Vec<i32> {
        (0..span.child_count)
            .take(limit)
            .map(|position| self.child(span, position))
            .collect()
    }

    fn child_of(&self, parent: i32, position: u32) -> i32 {
        self.list(parent)
            .filter(|list| position < list.child_count)
            .map_or(0, |list| self.child(list, position))
    }

    fn was_removed(&self, id: i32) -> bool {
        self.spans
            .iter()
            .filter(|span| span.op == Op::Remove)
            .any(|span| (0..span.child_count).any(|position| self.child(span, position) == id))
    }
}

fn property_value<'a>(bytes: &'a [u8], span: &Span, wanted: u16, accepts: impl Fn(u8) -> bool) -> Option<Cursor<'a>> {
    let (mut cursor, count) = property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted && accepts(tag) {
            return Some(cursor);
        }
        cursor.skip_value(tag, 0);
    }
    None
}

pub(crate) fn number_property(bytes: &[u8], span: &Span, wanted: u16) -> Option<f64> {
    let mut cursor = property_value(bytes, span, wanted, |tag| tag == Tag::Double)?;
    Some(f64::from_le_bytes(cursor.take(8)?.try_into().ok()?))
}

fn quad_property(bytes: &[u8], span: &Span, wanted: u16) -> Option<[f32; 4]> {
    let mut cursor = property_value(bytes, span, wanted, |tag| tag == Tag::Quad)?;
    let data = cursor.take(16)?;
    let mut quad = [0.0; 4];
    let (chunks, _) = data.as_chunks::<4>();
    for (value, chunk) in quad.iter_mut().zip(chunks) {
        *value = f32::from_le_bytes(*chunk);
    }
    Some(quad)
}

fn color_property(bytes: &[u8], span: &Span, wanted: u16) -> Option<u32> {
    let mut cursor = property_value(bytes, span, wanted, |tag| tag == Tag::Int || tag == Tag::Long)?;
    let value = cursor.read32();
    (!cursor.failed()).then_some(value)
}

fn string_is(bytes: &[u8], span: &Span, wanted: u16, value: &[u8]) -> bool {
    find_string(bytes, span, wanted) == Some(value)
}

fn observe_properties(bytes: &[u8], span: &Span) {
    let properties = properties::current();
    let (mut cursor, count) = property_cursor(bytes, span);
    let mut selected = None;
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if tag == Tag::Null && property == properties.accessibility_id && span.op == Op::Update {
            with_tracked(|tracked| tracked.remove(&span.id));
            continue;
        }
        if tag == Tag::String && (property == properties.accessibility_id || property == properties.uri) {
            let length = cursor.read32() as usize;
            let Some(text) = cursor.take(length) else { return };
            if let Some((kind, value)) = observed_kind(property == properties.accessibility_id, text) {
                with_tracked(|tracked| track(tracked, span.id, kind, value));
            }
            continue;
        }
        if property == properties.accessibility_selected && (tag == Tag::False || tag == Tag::True) {
            selected = Some(tag == Tag::True);
            continue;
        }
        cursor.skip_value(tag, 0);
    }
    let Some(selected) = selected else { return };
    let Some(channel) = tracked_value(span.id, TRACK_CHANNEL) else {
        return;
    };
    if selected {
        wire_set_current_channel(channel);
    } else if current_channel() == channel {
        wire_set_current_channel(0);
    }
}

fn observed_kind(accessibility: bool, text: &[u8]) -> Option<(u8, u64)> {
    if !accessibility {
        let user = avatar_user(text);
        return (user != 0).then_some((TRACK_AVATAR_IMAGE, user));
    }
    [
        (b"message.author:".as_slice(), TRACK_AUTHOR),
        (b"message.avatar:", TRACK_AVATAR),
        (b"message.timestamp:", TRACK_TIMESTAMP),
        (b"navigation.channel:", TRACK_CHANNEL),
    ]
    .into_iter()
    .find_map(|(prefix, kind)| prefixed(text, prefix).map(|value| (kind, value)))
}

fn propagate_avatars(batch: &Batch) {
    with_tracked(|tracked| {
        for _ in 0..3 {
            for span in batch.spans {
                if span.op != Op::SetChildren || span.child_count == 0 || span.child_count > 4 {
                    continue;
                }
                for position in 0..span.child_count {
                    let Some(image) = tracked.get(&batch.child(span, position)).copied() else {
                        continue;
                    };
                    if image.kind != TRACK_AVATAR_IMAGE {
                        continue;
                    }
                    let holder = tracked.get(&span.id).copied();
                    match holder.map_or(TRACK_NONE, |holder| holder.kind) {
                        TRACK_AVATAR => remember_author(holder.map_or(0, |holder| holder.value), image.value),
                        TRACK_NONE | TRACK_AVATAR_IMAGE => track(tracked, span.id, TRACK_AVATAR_IMAGE, image.value),
                        _ => {}
                    }
                    break;
                }
            }
        }
    });
}

fn remove_tags(out: &mut Out, slot: &mut Tags) {
    if slot.nodes.is_empty() {
        return;
    }
    out.remove(&slot.nodes);
    slot.nodes.iter().for_each(|node| super::tween::wire_tween_forget(*node));
    slot.nodes.clear();
    slot.roots.clear();
    slot.trailing.clear();
    slot.absorbed = 0;
}

fn with_badges<T>(work: impl FnOnce(&mut HashMap<i32, Vec<u8>>) -> T) -> T {
    let mut guard = lock(&BADGES);
    work(guard.get_or_insert_with(HashMap::default))
}

fn badge_label<'a>(bytes: &'a [u8], span: &Span) -> Option<&'a [u8]> {
    let properties = properties::current();
    let shaped = type_is(bytes, span, b"view")
        && number_property(bytes, span, properties.height) == Some(BADGE_HEIGHT)
        && number_property(bytes, span, properties.radius) == Some(BADGE_RADIUS)
        && string_is(bytes, span, properties.role, b"image");
    shaped
        .then(|| find_string(bytes, span, properties.accessibility_label))
        .flatten()
        .filter(|label| !label.is_empty() && label.len() <= MAX_BADGE_LABEL)
}

fn observe_badge(bytes: &[u8], span: &Span) {
    match badge_label(bytes, span) {
        Some(label) => with_badges(|badges| {
            if badges.len() < MAX_BADGES || badges.contains_key(&span.id) {
                badges.insert(span.id, label.to_vec());
            }
        }),
        None => with_badges(|badges| {
            badges.remove(&span.id);
        }),
    }
}

fn joined_text(label: &[u8], text: &[c_char]) -> Vec<u8> {
    let joined = String::from_utf8_lossy(&[label, BADGE_JOINER, field(text)].concat()).into_owned();
    let mut end = joined.len().min(text.len() - 1);
    while !joined.is_char_boundary(end) {
        end -= 1;
    }
    joined.as_bytes()[..end].to_vec()
}

fn absorb_badge(children: &[i32], tags: &mut [AstralTag]) -> i32 {
    let Some(tag) = tags.iter_mut().find(|tag| tag.joins_badge != 0) else {
        return 0;
    };
    let Some((badge, label)) = with_badges(|badges| {
        children
            .iter()
            .find_map(|child| badges.get(child).map(|label| (*child, label.clone())))
    }) else {
        return 0;
    };
    let text = joined_text(&label, &tag.text);
    tag.text = [0; 32];
    for (slot, byte) in tag.text.iter_mut().zip(&text) {
        *slot = *byte as c_char;
    }
    badge
}

fn valid_style(style: &AstralMessageBackgroundStyle) -> bool {
    style.radius.is_finite() && (0.0..=32.0).contains(&style.radius)
}

fn put_unset_width(out: &mut Out, node: i32, fill: bool) {
    let properties = properties::current();
    out.update(node, 1);
    if fill {
        out.prop_string(properties.width, b"fill");
    } else {
        out.prop_unset(properties.width);
    }
}

fn write_card_update(out: &mut Out, block: &Block, shown: bool, color: u32) {
    let properties = properties::current();
    out.update(block.card, 2);
    out.prop_long(properties.background, i64::from(if shown { color } else { block.card_color }));
    out.prop_number(properties.radius, block.card_radius);
    if block.accent == 0 {
        return;
    }
    out.update(block.accent, 1);
    out.prop_long(properties.background, if shown { 0 } else { i64::from(block.accent_color) });
}

fn bubble_padding(style: &AstralMessageBackgroundStyle) -> [f32; 4] {
    let x = if style.padding_x > 0.0 {
        style.padding_x as f32
    } else {
        BUBBLE_PADDING[0]
    };
    let y = if style.padding_y > 0.0 {
        style.padding_y as f32
    } else {
        BUBBLE_PADDING[1]
    };
    [x, y, x, y]
}

fn media_radius(block: &Block) -> f64 {
    block.sized.iter().find_map(|node| node.radius).unwrap_or(DISCORD_MEDIA_RADIUS)
}

fn media_block_radius(block: &Block, radius: f64, surface: &BubbleSurface) -> f64 {
    match surface.media_corners {
        MEDIA_CORNERS_CONCENTRIC => media_radius(block) + f64::from(MEDIA_INSET),
        MEDIA_CORNERS_FLUSH => media_radius(block),
        _ => radius,
    }
}

#[derive(Clone, Copy)]
struct BlockLook<'surface> {
    shown: bool,
    merged: bool,
    color: u32,
    radius: f64,
    bubble_padding: [f32; 4],
    surface: &'surface BubbleSurface,
}

fn write_block_update(out: &mut Out, block: &Block, look: BlockLook<'_>) {
    let BlockLook {
        shown,
        merged,
        color,
        radius,
        bubble_padding,
        surface,
    } = look;
    if block.card != 0 {
        write_card_update(out, block, shown, color);
        if block.media {
            let (padding, margin) = if shown && merged {
                (NO_PADDING, merged_media_margin(block))
            } else {
                (block.padding, block.margin)
            };
            out.update(block.id, 2);
            out.prop_quad(properties::current().padding, padding);
            out.prop_quad(properties::current().margin, margin);
        }
        return;
    }
    let properties = properties::current();
    let shown = shown && !block.media_node;
    let padding = if block.media { block.padding } else { NO_PADDING };
    let width_count = u16::from(!block.media_node);
    out.update(block.id, if block.media { 4 } else { 3 } + width_count);
    let flush = surface.media_corners == MEDIA_CORNERS_FLUSH;
    let block_radius = if block.media {
        media_block_radius(block, radius, surface)
    } else {
        radius
    };
    out.prop_long(properties.background, if shown { i64::from(color) } else { 0 });
    out.prop_number(properties.radius, if shown { block_radius } else { 0.0 });
    let inner = match (shown, block.media) {
        (false, _) => padding,
        (true, true) if merged || flush => NO_PADDING,
        (true, true) => [MEDIA_INSET; 4],
        (true, false) => bubble_padding,
    };
    out.prop_quad(properties.padding, inner);
    if block.media {
        let margin = if shown {
            let horizontal = if merged { MEDIA_INSET } else { 0.0 };
            let vertical = if merged {
                block.padding[1]
            } else {
                (block.padding[1] - MEDIA_INSET).max(0.0)
            };
            [
                block.margin[0] + horizontal,
                block.margin[1] + vertical,
                block.margin[2] + horizontal,
                block.margin[3] + horizontal,
            ]
        } else {
            block.margin
        };
        out.prop_quad(properties.margin, margin);
    }
    let fill = !shown || block.wide;
    if !block.media_node && fill {
        out.prop_string(properties.width, b"fill");
    } else if !block.media_node {
        out.prop_unset(properties.width);
    }
    for node in &block.children {
        put_unset_width(out, *node, fill);
    }
    if block.media {
        write_media_sizes(out, block, shown && !flush);
        write_media_corners(out, block, shown, radius, surface);
    }
}

fn write_media_corners(out: &mut Out, block: &Block, shown: bool, radius: f64, surface: &BubbleSurface) {
    let properties = properties::current();
    for node in &block.sized {
        let rerounded = shown && surface.media_corners == MEDIA_CORNERS_REROUND;
        out.update(node.id, 1);
        match (rerounded, node.radius) {
            (true, _) => out.prop_number(properties.radius, (radius - f64::from(MEDIA_INSET)).max(0.0)),
            (false, Some(original)) => out.prop_number(properties.radius, original),
            (false, None) => out.prop_unset(properties.radius),
        }
    }
}

fn put_corner(out: &mut Out, property: u16, shown: bool, rounded: bool, radius: f64) {
    if !shown {
        out.prop_unset(property);
        return;
    }
    out.prop_number(property, if rounded { radius } else { radius * SQUARED_CORNER_RATIO });
}

fn bubble_targets(state: &Row) -> Vec<i32> {
    if state.merged {
        return vec![state.column];
    }
    state
        .blocks
        .iter()
        .filter(|block| block.card == 0 && !block.media_node)
        .map(|block| block.id)
        .collect()
}

fn write_surface(out: &mut Out, state: &Row, shown: bool) {
    let properties = properties::current();
    let surface = state.surface;
    let curve = properties::property_named("borderCurve");
    let blur = properties::property_named("backdropBlur");
    let count = 2 + u16::from(curve.is_some()) + u16::from(blur.is_some());
    for target in bubble_targets(state) {
        out.update(target, count);
        if let Some(curve) = curve {
            if shown {
                out.prop_string(curve, if surface.circular != 0 { b"circular" } else { b"continuous" });
            } else {
                out.prop_unset(curve);
            }
        }
        if let Some(blur) = blur {
            if shown && surface.blur > 0.0 {
                out.prop_number(blur, surface.blur);
            } else {
                out.prop_unset(blur);
            }
        }
        if shown && surface.border_width > 0.0 {
            out.prop_long(properties.border_color, i64::from(surface.border_color));
            out.prop_number(properties.border_width, surface.border_width);
        } else {
            out.prop_unset(properties.border_color);
            out.prop_unset(properties.border_width);
        }
    }
}

fn shown_corners(state: &Row) -> i32 {
    let corners = if state.corners >= 0 { state.corners } else { CORNERS_ALL };
    if state.surface.round_outer != 0 {
        corners | CORNER_TOP_RIGHT | CORNER_BOTTOM_RIGHT
    } else {
        corners
    }
}

fn write_corners(out: &mut Out, state: &Row, shown: bool, radius: f64) {
    let properties = properties::current();
    let corners = shown_corners(state);
    let targets: Vec<i32> = if state.merged {
        vec![state.column]
    } else {
        state
            .blocks
            .iter()
            .filter(|block| block.card == 0 && !block.media_node)
            .map(|block| block.id)
            .collect()
    };
    for target in targets {
        out.update(target, 4);
        put_corner(out, properties.radius_top_left, shown, corners & CORNER_TOP_LEFT != 0, radius);
        put_corner(out, properties.radius_top_right, shown, corners & CORNER_TOP_RIGHT != 0, radius);
        put_corner(out, properties.radius_bottom_left, shown, corners & CORNER_BOTTOM_LEFT != 0, radius);
        put_corner(
            out,
            properties.radius_bottom_right,
            shown,
            corners & CORNER_BOTTOM_RIGHT != 0,
            radius,
        );
    }
}

fn header_in_block(state: &Row) -> bool {
    state.header != 0 && state.blocks.iter().any(|block| block.id == state.header)
}

fn mergeable(state: &Row, bubble: bool, header_inside_or_absent: bool) -> bool {
    bubble
        && (header_inside_or_absent || header_in_block(state))
        && state.column != 0
        && state.blocks.iter().all(|block| block.parent == state.column)
        && state.blocks.iter().any(|block| block.media)
        && state.blocks.iter().any(|block| !block.media)
        && column_holds_only_bubble(state)
}

fn column_holds_only_bubble(state: &Row) -> bool {
    state.column_children.iter().all(|child| {
        [state.header, state.media_host, state.reply_bar].contains(child)
            || state.blocks.iter().any(|block| block.id == *child)
            || discord_children(*child).is_empty()
    })
}

fn write_column_bubble(out: &mut Out, state: &Row, merged: bool, color: u32, radius: f64) {
    let properties = properties::current();
    out.update(state.column, 5);
    out.prop_bool(properties.clip, merged);
    out.prop_long(properties.background, if merged { i64::from(color) } else { 0 });
    out.prop_number(properties.radius, if merged { radius } else { 0.0 });
    if merged || state.column_fill == Some(false) {
        out.prop_unset(properties.width);
    } else if state.column_fill == Some(true) {
        out.prop_string(properties.width, b"fill");
    } else {
        out.prop_unset(properties.width);
    }
    match (merged, state.column_flex) {
        (true, _) | (false, None) => out.prop_unset(properties.flex),
        (false, Some(flex)) => out.prop_number(properties.flex, flex),
    }
}

fn write_bubble_update(out: &mut Out, state: &mut Row, shown: bool, merged: bool, color: u32, radius: f64) {
    let was_merged = state.merged;
    if was_merged && !merged {
        write_corners(out, state, false, radius);
    }
    state.merged = merged;
    let block_color = if merged { 0 } else { color };
    let block_radius = if merged { 0.0 } else { radius };
    let surface = state.surface;
    let look = BlockLook {
        shown,
        merged,
        color: block_color,
        radius: block_radius,
        bubble_padding: state.applied_padding,
        surface: &surface,
    };
    for block in &state.blocks {
        write_block_update(out, block, look);
    }
    if merged || was_merged {
        write_column_bubble(out, state, merged, color, radius);
    }
    write_corners(out, state, shown, radius);
    write_surface(out, state, shown);
}

fn write_preview_style(out: &mut Out, state: &Row, mode: ReplyPlacement, color: u32) {
    let properties = properties::current();
    let bubble = mode == ReplyPlacement::Bubble;
    out.update(state.reply, 3 + u16::from(state.reply_width_fill));
    out.prop_long(properties.background, if bubble { i64::from(color) } else { 0 });
    out.prop_number(properties.radius, if bubble { REPLY_RADIUS } else { 0.0 });
    out.prop_quad(properties.padding, if bubble { REPLY_PADDING } else { NO_PADDING });
    if state.reply_width_fill {
        if bubble {
            out.prop_unset(properties.width);
        } else {
            out.prop_string(properties.width, b"fill");
        }
    }
}

fn write_background_update(out: &mut Out, row: i32, color: u32, radius: f64) {
    let properties = properties::current();
    out.update(row, 2);
    out.prop_long(properties.background, i64::from(color));
    out.prop_number(properties.radius, radius);
}

fn parent_in(links: &HashMap<i32, i32>, id: i32) -> i32 {
    if id == 0 {
        return 0;
    }
    links.get(&id).copied().unwrap_or(0)
}

fn known_parent(links: &HashMap<i32, i32>, id: i32) -> i32 {
    match parent_in(links, id) {
        0 if id != 0 => super::children::wire_discord_parent(id),
        parent => parent,
    }
}

fn ancestor_row(rows: &HashMap<i32, Row>, links: &HashMap<i32, i32>, block: i32) -> Option<i32> {
    let mut node = known_parent(links, block);
    for _ in 0..24 {
        if node == 0 {
            return None;
        }
        if rows.contains_key(&node) {
            return Some(node);
        }
        if let Some(row) = row_for_column(rows, node) {
            return Some(row);
        }
        node = known_parent(links, node);
    }
    None
}

fn row_for_node(links: &HashMap<i32, i32>, rows: &HashSet<i32>, mut id: i32) -> i32 {
    for _ in 0..24 {
        if id == 0 {
            break;
        }
        if rows.contains(&id) {
            return id;
        }
        id = known_parent_of(links, id);
    }
    0
}

fn capture_original(batch: &Batch, creation: Option<&Span>, state: &mut Row) {
    let properties = properties::current();
    state.original_color = creation
        .and_then(|creation| color_property(batch.bytes, creation, properties.background))
        .unwrap_or(0);
    state.original_radius = creation
        .and_then(|creation| number_property(batch.bytes, creation, properties.radius))
        .unwrap_or(0.0);
    state.inner = batch.child_of(state.id, 0);
    state.inner_padding = batch
        .creation(state.inner)
        .and_then(|inner| quad_property(batch.bytes, inner, properties.padding))
        .unwrap_or(NO_PADDING);
    state.has_original = true;
}

fn grouped_corners(state: &Row) -> i32 {
    let (start, end) = (state.group_start, state.group_end);
    match state.grouping {
        BubbleGrouping::Separate => CORNERS_ALL,
        BubbleGrouping::Grouped => {
            CORNER_TOP_RIGHT | CORNER_BOTTOM_RIGHT | if start { CORNER_TOP_LEFT } else { 0 } | if end { CORNER_BOTTOM_LEFT } else { 0 }
        }
        BubbleGrouping::Joined => {
            (if start { CORNER_TOP_LEFT | CORNER_TOP_RIGHT } else { 0 }) | if end { CORNER_BOTTOM_LEFT | CORNER_BOTTOM_RIGHT } else { 0 }
        }
    }
}

fn wanted_group_gap(state: &Row) -> Option<f32> {
    if !state.bubble {
        return None;
    }
    let surface = state.surface;
    if state.group_end {
        return (surface.group_gap >= 0.0).then_some(surface.group_gap as f32);
    }
    if state.grouping == BubbleGrouping::Joined {
        return Some(0.0);
    }
    Some(if surface.group_spacing >= 0.0 {
        surface.group_spacing as f32
    } else {
        GROUP_GAP
    })
}

fn roomy_padding(state: &Row) -> f32 {
    if state.bubble && state.surface.roomy != 0 {
        state.applied_padding[1] / 2.0
    } else {
        0.0
    }
}

fn wanted_inner_padding(state: &Row) -> Option<[f32; 4]> {
    let gap = wanted_group_gap(state);
    let roomy = roomy_padding(state);
    if gap.is_none() && !state.merged && roomy == 0.0 {
        return None;
    }
    let mut padding = state.inner_padding;
    if let Some(gap) = gap {
        padding[3] = gap;
    }
    padding[1] += roomy;
    padding[3] += roomy;
    Some(padding)
}

fn merged_media_margin(block: &Block) -> [f32; 4] {
    [
        block.margin[0] + MEDIA_INSET,
        block.margin[1] + block.padding[1],
        block.margin[2] + MEDIA_INSET,
        block.margin[3] + MEDIA_INSET,
    ]
}

fn write_inner_padding(out: &mut Out, state: &mut Row) {
    let wanted = wanted_inner_padding(state);
    if state.inner == 0 || wanted == state.inner_applied {
        return;
    }
    out.update(state.inner, 1);
    out.prop_quad(properties::current().padding, wanted.unwrap_or(state.inner_padding));
    state.inner_applied = wanted;
}

fn is_media_block(batch: &Batch, span: &Span) -> bool {
    let properties = properties::current();
    span.op == Op::Create
        && type_is(batch.bytes, span, b"view")
        && string_is(batch.bytes, span, properties.width, b"fill")
        && quad_property(batch.bytes, span, properties.padding)
            .is_some_and(|padding| padding[0] == 0.0 && padding[2] == 0.0 && padding[3] == 0.0 && padding[1] > 0.0 && padding[1] <= 12.0)
}

fn has_property(bytes: &[u8], span: &Span, wanted: u16) -> bool {
    property_value(bytes, span, wanted, |_| true).is_some()
}

fn embedded_media_flags(batch: &Batch, id: i32) -> (bool, bool, bool) {
    let properties = properties::current();
    let mut nodes = vec![(id, 0)];
    let mut seen = HashSet::default();
    let (mut video, mut image, mut interactive) = (false, false, false);
    while let Some((node, depth)) = nodes.pop() {
        if !seen.insert(node) {
            continue;
        }
        if seen.len() > EMBEDDED_MEDIA_NODES {
            break;
        }
        let Some(creation) = batch.creation(node) else { continue };
        if find_string(batch.bytes, creation, properties.accessibility_id).is_some_and(|id| id.starts_with(AVATAR_PREFIX)) {
            return (false, false, false);
        }
        video |= type_is(batch.bytes, creation, b"player") && !is_sticker_node(batch, creation);
        image |= (type_is(batch.bytes, creation, b"image") && find_string(batch.bytes, creation, properties.uri).is_some())
            || (type_is(batch.bytes, creation, b"lottie") && is_sticker_node(batch, creation));
        interactive |= string_is(batch.bytes, creation, properties.role, b"button")
            || find_string(batch.bytes, creation, properties.link).is_some()
            || has_property(batch.bytes, creation, properties.on);
        if depth >= EMBEDDED_MEDIA_DEPTH {
            continue;
        }
        if let Some(list) = batch.list(node) {
            let remaining = EMBEDDED_MEDIA_NODES.saturating_sub(seen.len() + nodes.len());
            for position in (0..list.child_count.min(remaining as u32)).rev() {
                nodes.push((batch.child(list, position), depth + 1));
            }
        }
    }
    (video, image, interactive)
}

fn is_embedded_media_block(batch: &Batch, span: &Span) -> bool {
    let properties = properties::current();
    if span.op != Op::Create || !type_is(batch.bytes, span, b"view") || !string_is(batch.bytes, span, properties.width, b"fill") {
        return false;
    }
    let (video, image, interactive) = embedded_media_flags(batch, span.id);
    video || (image && interactive)
}

fn has_media_wrapper_ancestor(batch: &Batch, links: &HashMap<i32, i32>, id: i32) -> bool {
    let mut node = id;
    for _ in 0..EMBEDDED_MEDIA_DEPTH {
        let Some(parent) = links.get(&node).copied() else { return false };
        let Some(creation) = batch.creation(parent) else { return false };
        if is_media_block(batch, creation) {
            return true;
        }
        node = parent;
    }
    false
}

fn is_nested_media_candidate(links: &HashMap<i32, i32>, candidate: i32, other: i32) -> bool {
    let mut node = other;
    for _ in 0..EMBEDDED_MEDIA_DEPTH {
        let Some(parent) = links.get(&node).copied() else { return false };
        if parent == candidate {
            return true;
        }
        node = parent;
    }
    false
}

fn embedded_media_blocks(batch: &Batch, links: &HashMap<i32, i32>) -> Vec<i32> {
    let candidates: Vec<i32> = batch
        .spans
        .iter()
        .filter(|span| is_embedded_media_block(batch, span))
        .take(MEDIA_CAPACITY)
        .map(|span| span.id)
        .collect();
    candidates
        .iter()
        .copied()
        .filter(|candidate| {
            !has_media_wrapper_ancestor(batch, links, *candidate)
                && !candidates
                    .iter()
                    .any(|other| other != candidate && is_nested_media_candidate(links, *candidate, *other))
        })
        .collect()
}

fn is_sticker_node(batch: &Batch, span: &Span) -> bool {
    if span.op != Op::Create {
        return false;
    }
    let properties = properties::current();
    let source = if type_is(batch.bytes, span, b"lottie") {
        properties.src
    } else if type_is(batch.bytes, span, b"image") || type_is(batch.bytes, span, b"player") {
        properties.uri
    } else {
        return false;
    };
    find_string(batch.bytes, span, source).is_some_and(|url| crate::support::bytes::contains(url, b"/stickers/"))
}

fn sticker_bubble_block(batch: &Batch, links: &HashMap<i32, i32>, id: i32) -> Option<i32> {
    let properties = properties::current();
    let mut child = id;
    for _ in 0..STICKER_DEPTH {
        let Some(parent) = links.get(&child).copied() else {
            return Some(id);
        };
        let Some(creation) = batch.creation(parent) else { return Some(id) };
        if type_is(batch.bytes, creation, b"view") && is_media_block(batch, creation) {
            return None;
        }
        child = parent;
        if find_string(batch.bytes, creation, properties.accessibility_id).is_some_and(|value| value.starts_with(CONTENT_PREFIX)) {
            return Some(parent);
        }
    }
    Some(id)
}

fn is_forwarded_message(batch: &Batch, id: i32) -> bool {
    let properties = properties::current();
    let created = batch
        .creation(id)
        .is_some_and(|creation| string_is(batch.bytes, creation, properties.accessibility_id, FORWARDED_MESSAGE));
    if created {
        remember_forwarded(id);
        return true;
    }
    remembered_forwarded(id)
}

fn remembered_forwarded(id: i32) -> bool {
    FORWARDED
        .lock()
        .is_ok_and(|forwarded| forwarded.as_ref().is_some_and(|ids| ids.contains(&id)))
}

fn remember_forwarded(id: i32) {
    if let Ok(mut forwarded) = FORWARDED.lock() {
        let ids = forwarded.get_or_insert_with(HashSet::default);
        if ids.len() >= FORWARDED_CAPACITY {
            ids.clear();
        }
        ids.insert(id);
    }
}

fn forwarded_ancestor(batch: &Batch, links: &HashMap<i32, i32>, id: i32) -> Option<i32> {
    let mut node = id;
    for _ in 0..EMBEDDED_MEDIA_DEPTH {
        let parent = known_parent_of(links, node);
        if parent == 0 {
            return None;
        }
        if is_forwarded_message(batch, parent) {
            return Some(parent);
        }
        node = parent;
    }
    None
}

fn is_content_block(batch: &Batch, span: &Span) -> bool {
    let identifier = properties::current().accessibility_id;
    let content = (span.op == Op::Create || span.op == Op::Update)
        && find_string(batch.bytes, span, identifier).is_some_and(|text| text.starts_with(CONTENT_PREFIX));
    content || (span.op == Op::Create && string_is(batch.bytes, span, identifier, FORWARDED_MESSAGE))
}

fn forwarded_wrapper(batch: &Batch, links: &HashMap<i32, i32>, forward: i32) -> i32 {
    let identifier = properties::current().accessibility_id;
    let mut block = forward;
    for _ in 0..FORWARDED_WRAPPER_DEPTH {
        let parent = known_parent_of(links, block);
        let only_child = batch.list(parent).is_some_and(|list| list.child_count == 1);
        let plain = batch
            .creation(parent)
            .is_some_and(|creation| find_string(batch.bytes, creation, identifier).is_none());
        if parent == 0 || !only_child || !plain {
            break;
        }
        block = parent;
    }
    block
}

fn lift_forwarded_blocks(batch: &Batch, links: &HashMap<i32, i32>, contents: &mut [i32]) {
    for content in contents.iter_mut() {
        if is_forwarded_message(batch, *content) {
            *content = forwarded_wrapper(batch, links, *content);
            remember_forwarded(*content);
        }
    }
}

fn drop_forwarded_parts(batch: &Batch, links: &HashMap<i32, i32>, blocks: &mut Vec<i32>) {
    blocks.retain(|block| forwarded_ancestor(batch, links, *block).is_none());
}

fn add_block(state: &mut Row, id: i32, media: bool) -> Option<usize> {
    if let Some(index) = state.blocks.iter().position(|block| block.id == id) {
        return Some(index);
    }
    if state.blocks.len() >= BUBBLE_BLOCKS {
        return None;
    }
    state.blocks.push(Block {
        id,
        media,
        padding: MEDIA_BLOCK_PADDING,
        ..Block::default()
    });
    Some(state.blocks.len() - 1)
}

fn is_dark_opaque(color: u32) -> bool {
    let red = (color >> 16) & 0xFF;
    let green = (color >> 8) & 0xFF;
    let blue = color & 0xFF;
    color >> 24 == OPAQUE_ALPHA && red * LUMA_RED + green * LUMA_GREEN + blue * LUMA_BLUE < DARK_LUMA * LUMA_SCALE
}

fn remember_default_accent(batch: &Batch, block: &mut Block) {
    let properties = properties::current();
    block.accent = 0;
    let mut node = block.card;
    for _ in 0..2 {
        node = batch.child_of(node, 0);
        let Some(creation) = batch.creation(node) else { return };
        match number_property(batch.bytes, creation, properties.width) {
            Some(width) if width <= 6.0 => {}
            _ => continue,
        }
        let Some(color) = color_property(batch.bytes, creation, properties.background).filter(|color| is_dark_opaque(*color)) else {
            return;
        };
        block.accent = node;
        block.accent_color = color;
        return;
    }
}

fn remember_block_children(batch: &Batch, block: &mut Block) {
    let properties = properties::current();
    let Some(list) = batch.list(block.id) else { return };
    block.children.clear();
    block.wide = false;
    block.has_content = list.child_count > 0;
    for position in 0..list.child_count {
        if block.children.len() >= BUBBLE_CHILDREN {
            break;
        }
        let node = batch.child(list, position);
        let creation = batch.creation(node);
        let card_color = creation.and_then(|creation| color_property(batch.bytes, creation, properties.background));
        if block.media
            && position == 0
            && let Some(card_color) = card_color.filter(|color| *color != 0)
        {
            block.card = node;
            block.card_color = card_color;
            block.card_radius = creation
                .and_then(|creation| number_property(batch.bytes, creation, properties.radius))
                .unwrap_or(0.0);
            remember_default_accent(batch, block);
            return;
        }
        if block.media && !creation.is_some_and(|creation| string_is(batch.bytes, creation, properties.width, b"fill")) {
            continue;
        }
        block.wide |= !block.media && holds_code(batch, node);
        block.children.push(node);
    }
}

fn full_width_media(batch: &Batch, block: i32) -> Vec<SizedNode> {
    let properties = properties::current();
    let mut sized = Vec::new();
    let mut queue = vec![(block, 0)];
    let mut cursor = 0;
    while cursor < queue.len() && cursor < MEDIA_SIZE_NODES {
        let (node, depth) = queue[cursor];
        cursor += 1;
        if let Some(creation) = batch.creation(node)
            && let Some(width) = number_property(batch.bytes, creation, properties.width)
            && let Some(height) = number_property(batch.bytes, creation, properties.height)
        {
            let radius = number_property(batch.bytes, creation, properties.radius);
            sized.push(SizedNode {
                id: node,
                width,
                height,
                radius,
            });
        }
        if depth >= MEDIA_SIZE_DEPTH {
            continue;
        }
        if let Some(list) = batch.list(node) {
            for child in batch.children(list, MEDIA_SIZE_NODES) {
                queue.push((child, depth + 1));
            }
        }
    }
    let widest = sized.iter().map(|node| node.width).fold(0.0, f64::max);
    sized.retain(|node| node.width == widest);
    sized
}

fn inset_size(node: &SizedNode) -> (f64, f64) {
    let inset = f64::from(MEDIA_INSET) * 2.0;
    if node.width <= inset {
        return (node.width, node.height);
    }
    let width = node.width - inset;
    (width, node.height * width / node.width)
}

fn write_media_sizes(out: &mut Out, block: &Block, inset: bool) {
    let properties = properties::current();
    for node in &block.sized {
        let (width, height) = if inset { inset_size(node) } else { (node.width, node.height) };
        out.update(node.id, 2);
        out.prop_number(properties.width, width);
        out.prop_number(properties.height, height);
    }
}

const VOICE_PLAYER_DEPTH: usize = 6;
const VOICE_IDENTIFIERS: [&[u8]; 2] = [b"Play", b"Pause"];
const VOICE_LABEL: &[u8] = b"Voice Message";

fn holds_voice_player(batch: &Batch, node: i32) -> bool {
    let properties = properties::current();
    let mut queue = vec![(node, 0)];
    let mut cursor = 0;
    while cursor < queue.len() && cursor < MEDIA_SIZE_NODES {
        let (current, depth) = queue[cursor];
        cursor += 1;
        if let Some(creation) = batch.creation(current) {
            let identifier = find_string(batch.bytes, creation, properties.accessibility_id);
            let label = find_string(batch.bytes, creation, properties.accessibility_label);
            if identifier.is_some_and(|id| VOICE_IDENTIFIERS.contains(&id)) || label == Some(VOICE_LABEL) {
                return true;
            }
        }
        if depth < VOICE_PLAYER_DEPTH
            && let Some(list) = batch.list(current)
        {
            queue.extend((0..list.child_count).map(|position| (batch.child(list, position), depth + 1)));
        }
    }
    false
}

fn holds_code(batch: &Batch, node: i32) -> bool {
    let is_code = |id: i32| {
        batch
            .creation(id)
            .is_some_and(|creation| super::code_blocks::is_code_block(batch.bytes, creation))
    };
    is_code(node)
        || batch
            .list(node)
            .is_some_and(|list| (0..list.child_count).any(|position| is_code(batch.child(list, position))))
}

const HIGHLIGHT_DEPTH: usize = 4;

fn view_with_direction(batch: &Batch, node: i32, direction: &[u8]) -> bool {
    let properties = properties::current();
    batch.creation(node).is_some_and(|creation| {
        type_is(batch.bytes, creation, b"view") && string_is(batch.bytes, creation, properties.direction, direction)
    })
}

fn column_among_first(batch: &Batch, parent: i32) -> Option<i32> {
    (0..2)
        .map(|position| batch.child_of(parent, position))
        .find(|node| view_with_direction(batch, *node, b"column"))
}

fn only_child(batch: &Batch, node: i32) -> Option<i32> {
    batch
        .list(node)
        .filter(|list| list.child_count == 1)
        .map(|list| batch.child(list, 0))
}

fn highlight_body(batch: &Batch, row: i32) -> Option<i32> {
    let mut node = row;
    for _ in 0..HIGHLIGHT_DEPTH {
        let child = only_child(batch, node)?;
        let bar = batch.child_of(child, 0);
        if view_with_direction(batch, child, b"row") && bar != 0 && batch.list(bar).is_none() {
            return column_among_first(batch, child);
        }
        node = child;
    }
    None
}

fn reply_body(batch: &Batch, row: i32) -> i32 {
    highlight_body(batch, row).or_else(|| column_among_first(batch, row)).unwrap_or(0)
}

fn reply_bar(batch: &Batch, body: i32) -> i32 {
    let bar = batch.child_of(body, 0);
    match batch.list(bar) {
        Some(list) if list.child_count == 1 => batch.child(list, 0),
        _ => bar,
    }
}

fn reply_preview_type(batch: &Batch, preview: &Span) -> bool {
    type_is(batch.bytes, preview, b"stack") || type_is(batch.bytes, preview, b"view")
}

fn remember_reply(batch: &Batch, state: &mut Row, row: i32) {
    let properties = properties::current();
    let body = reply_body(batch, row);
    if body == 0 {
        return;
    }
    let bar = reply_bar(batch, body);
    let preview = batch.child_of(bar, 1);
    let (Some(bar_creation), Some(bar_list), Some(preview_creation)) = (batch.creation(bar), batch.list(bar), batch.creation(preview))
    else {
        return;
    };
    let spine_stack = batch
        .creation(batch.child_of(bar, 0))
        .is_some_and(|span| type_is(batch.bytes, span, b"stack"));
    if !spine_stack || !reply_preview_type(batch, preview_creation) {
        return;
    }
    state.reply = preview;
    state.reply_bar = bar;
    state.bar_children = batch.children(bar_list, BUBBLE_CHILDREN);
    state.bar_padding = quad_property(batch.bytes, bar_creation, properties.padding).unwrap_or(NO_PADDING);
    state.bar_margin = quad_property(batch.bytes, bar_creation, properties.margin).unwrap_or(NO_PADDING);
    state.reply_width_fill = string_is(batch.bytes, preview_creation, properties.width, b"fill");
}

const RECYCLED_REPLY_DEPTH: usize = HIGHLIGHT_DEPTH + 2;

fn known_children(batch: &Batch, id: i32) -> Vec<i32> {
    match batch.list(id) {
        Some(list) => batch.children(list, BUBBLE_CHILDREN),
        None => super::children::discord_children(id).into_iter().take(BUBBLE_CHILDREN).collect(),
    }
}

fn new_reply_bar(batch: &Batch, node: i32) -> Option<(i32, i32)> {
    let creation = batch.creation(node)?;
    if !type_is(batch.bytes, creation, b"view") {
        return None;
    }
    let list = batch.list(node).filter(|list| list.child_count == 2)?;
    let (spine, preview) = (batch.child(list, 0), batch.child(list, 1));
    let spine_stack = batch.creation(spine).is_some_and(|span| type_is(batch.bytes, span, b"stack"));
    let preview_shaped = batch.creation(preview).is_some_and(|span| reply_preview_type(batch, span));
    (spine_stack && preview_shaped).then_some((node, preview))
}

fn recycled_reply(batch: &Batch, row: i32) -> Option<(i32, i32)> {
    let mut level = vec![row];
    for _ in 0..RECYCLED_REPLY_DEPTH {
        let mut next = Vec::new();
        for node in level {
            let children = known_children(batch, node);
            if let Some(found) = children.first().and_then(|first| new_reply_bar(batch, *first)) {
                return Some(found);
            }
            next.extend(children.into_iter().take(2));
        }
        level = next;
    }
    None
}

fn remember_recycled_reply(batch: &Batch, state: &mut Row, row: i32) {
    let Some((bar, preview)) = recycled_reply(batch, row) else { return };
    let (Some(bar_creation), Some(bar_list), Some(preview_creation)) = (batch.creation(bar), batch.list(bar), batch.creation(preview))
    else {
        return;
    };
    let properties = properties::current();
    state.reply = preview;
    state.reply_bar = bar;
    state.bar_children = batch.children(bar_list, BUBBLE_CHILDREN);
    state.bar_padding = quad_property(batch.bytes, bar_creation, properties.padding).unwrap_or(NO_PADDING);
    state.bar_margin = quad_property(batch.bytes, bar_creation, properties.margin).unwrap_or(NO_PADDING);
    state.reply_width_fill = string_is(batch.bytes, preview_creation, properties.width, b"fill");
}

fn find_block(state: &Row, id: i32) -> Option<Block> {
    state.blocks.iter().find(|block| block.id == id).cloned()
}

fn mark_sticker_block(batch: &Batch, state: &mut Row, id: i32) {
    let media_node = batch.creation(id).is_some_and(|span| is_sticker_node(batch, span));
    if let Some(block) = state.blocks.iter_mut().find(|block| block.id == id) {
        block.sticker = true;
        block.media_node |= media_node;
    }
}

fn text_block(state: &Row) -> Option<Block> {
    state.blocks.iter().find(|block| !block.media && !block.sticker).cloned()
}

fn create_quote_box(out: &mut Out, state: &Row, radius: f64) -> i32 {
    let properties = properties::current();
    let node = tag_id();
    let jump = crate::app::reply_jump::identifier(state.channel, state.message);
    out.create(node, b"view", 8);
    out.prop_string(properties.accessibility_id, jump.as_bytes());
    out.prop_events(properties.on, b"press");
    out.prop_string(properties.direction, b"column");
    out.prop_string(properties.align, b"start");
    out.prop_long(properties.background, QUOTE_COLOR);
    out.prop_number(properties.radius, (radius - 4.0).max(4.0));
    out.prop_quad(properties.padding, QUOTE_PADDING);
    out.prop_quad(properties.margin, [0.0, 0.0, 0.0, 6.0]);
    node
}

fn write_bar_layout(out: &mut Out, state: &Row, inside: bool) {
    let properties = properties::current();
    out.put_children(state.reply_bar, if inside { &[] } else { &state.bar_children });
    out.update(state.reply_bar, 2);
    out.prop_quad(properties.padding, if inside { NO_PADDING } else { state.bar_padding });
    out.prop_quad(properties.margin, if inside { NO_PADDING } else { state.bar_margin });
}

fn write_text_direction(out: &mut Out, text: i32, inside: bool) {
    let properties = properties::current();
    out.update(text, 1);
    if inside {
        out.prop_string(properties.direction, b"column");
    } else {
        out.prop_unset(properties.direction);
    }
}

fn is_ancestor(node: i32, of: i32) -> bool {
    let mut current = of;
    for _ in 0..64 {
        if current == 0 {
            return false;
        }
        if current == node {
            return true;
        }
        current = super::children::wire_discord_parent(current);
    }
    false
}

fn put_safe_children(out: &mut Out, parent: i32, children: &[i32]) {
    let safe: Vec<i32> = children.iter().copied().filter(|child| !is_ancestor(*child, parent)).collect();
    out.put_children(parent, &safe);
}

fn leading_children(state: &Row) -> Vec<i32> {
    let mut children = Vec::new();
    if state.name_shown && state.header != 0 {
        children.push(state.header);
    }
    if state.quote_box != 0 {
        children.push(state.quote_box);
    }
    children
}

fn write_host_layout(out: &mut Out, state: &Row, text: &Block) {
    let mut inserted = [0i32; INSERT_CAPACITY];
    let mut at_start: c_int = 0;
    let count = unsafe { wire_inserted_children(text.id, inserted.as_mut_ptr(), INSERT_CAPACITY as u32, &mut at_start) } as usize;
    let inserted = &inserted[..count.min(INSERT_CAPACITY)];
    let leading = leading_children(state);
    let mut children = leading.clone();
    if at_start != 0 {
        children.extend_from_slice(inserted);
    }
    children.extend_from_slice(&text.children);
    if at_start == 0 {
        children.extend_from_slice(inserted);
    }
    put_safe_children(out, text.id, &children);
    write_text_direction(out, text.id, !leading.is_empty());
}

fn write_column_layout(out: &mut Out, state: &Row) {
    if state.column == 0 || state.column_children.is_empty() {
        return;
    }
    let children: Vec<i32> = state
        .column_children
        .iter()
        .filter_map(|node| match *node {
            node if state.name_shown && node == state.header => (state.media_host != 0).then_some(state.media_host),
            node => Some(node),
        })
        .collect();
    put_safe_children(out, state.column, &children);
}

fn wants_media_host(state: &Row, bubble: bool, name_inside: bool) -> bool {
    bubble
        && name_inside
        && state.header != 0
        && state.column != 0
        && state.column_children.contains(&state.header)
        && !state.blocks.is_empty()
        && state.blocks.iter().all(|block| block.media || block.id == state.media_host)
}

fn create_media_host(out: &mut Out, state: &mut Row) {
    let properties = properties::current();
    let node = tag_id();
    out.create(node, b"view", 2);
    out.prop_string(properties.direction, b"column");
    out.prop_string(properties.width, b"fill");
    let Some(index) = add_block(state, node, false) else {
        out.remove(&[node]);
        return;
    };
    state.blocks[index].parent = state.column;
    state.media_host = node;
}

fn detach_media_host(state: &mut Row) -> i32 {
    let host = state.media_host;
    state.media_host = 0;
    state.blocks.retain(|block| block.id != host);
    host
}

fn remove_media_host(out: &mut Out, host: i32) {
    if host != 0 {
        out.put_children(host, &[]);
        out.remove(&[host]);
    }
}

fn release_quote_box(out: &mut Out, state: &mut Row) {
    write_bar_layout(out, state, false);
    if state.quote_box != 0 {
        out.put_children(state.quote_box, &[]);
        out.remove(&[state.quote_box]);
        state.quote_box = 0;
    }
}

fn write_quote_move(out: &mut Out, state: &mut Row, text: &Block, inside: bool, radius: f64) {
    if inside && state.quote_box == 0 {
        state.quote_box = create_quote_box(out, state, radius);
    }
    write_bar_layout(out, state, inside);
    if inside {
        put_safe_children(out, state.quote_box, &[state.reply]);
    }
    let quote_box = state.quote_box;
    if !inside {
        state.quote_box = 0;
    }
    write_host_layout(out, state, text);
    if inside || quote_box == 0 {
        return;
    }
    out.put_children(quote_box, &[]);
    out.remove(&[quote_box]);
}

fn write_time_parent_layout(out: &mut Out, state: &Row) {
    let children: Vec<i32> = state
        .time_parent_children
        .iter()
        .copied()
        .filter(|node| !(state.time_shown != TimePlacement::Header && *node == state.timestamp))
        .collect();
    put_safe_children(out, state.time_parent, &children);
}

fn can_move_time(state: &Row) -> bool {
    state.timestamp != 0 && state.time_parent != 0 && !state.time_parent_children.is_empty()
}

fn shows_inside(state: &Row) -> bool {
    state.reply_shown == ReplyPlacement::Inside || state.name_shown || state.time_shown != TimePlacement::Header
}

fn publish_time(state: &Row, listed: bool) {
    with_inline_times(|times| {
        if listed && state.time_shown == TimePlacement::Inline && !state.time_text.is_empty() && state.message != 0 {
            times.insert(state.message, (state.id, state.time_text.clone()));
        } else {
            times.retain(|_, (row, _)| *row != state.id);
        }
    });
}

fn unpublish_row(row: i32) {
    with_inline_times(|times| times.retain(|_, (owner, _)| *owner != row));
}

fn publish_times(backgrounds: &Backgrounds) -> Vec<u64> {
    let published: HashMap<u64, Vec<u8>> = with_inline_times(|times| {
        times.clear();
        for state in backgrounds.inside.iter().filter_map(|id| backgrounds.rows.get(id)) {
            if state.time_shown == TimePlacement::Inline && !state.time_text.is_empty() && state.message != 0 {
                times.insert(state.message, (state.id, state.time_text.clone()));
            }
        }
        times.iter().map(|(message, (_, text))| (*message, text.clone())).collect()
    });
    let mut guard = lock(&ENSURED_TIMES);
    let ensured = guard.get_or_insert_with(HashMap::default);
    let fresh = published
        .iter()
        .filter(|(message, text)| ensured.get(*message) != Some(*text))
        .map(|(message, _)| *message)
        .collect();
    *ensured = published;
    fresh
}

fn reapply_times(messages: &[u64], bytes: &[u8], out: &mut Out, changed: &mut c_int) {
    if messages.is_empty() {
        return;
    }
    let mut update = Out::default();
    if super::message_text::reapply_message_texts(&mut update, messages) && update.failed == 0 {
        put_original_once(out, bytes, changed);
        out.put(unsafe { core::slice::from_raw_parts(update.bytes, update.length) });
    }
    update.discard();
}

fn track_inside(inside: &mut Vec<i32>, state: &Row, shown: bool) {
    match inside.iter().position(|row| *row == state.id) {
        Some(position) if !shown => {
            inside.remove(position);
        }
        None if shown && inside.len() < INSIDE_CAPACITY => inside.push(state.id),
        _ => {}
    }
    publish_time(state, inside.contains(&state.id));
}

fn untrack_inside(inside: &mut Vec<i32>, row: i32) {
    inside.retain(|listed| *listed != row);
    unpublish_row(row);
}

pub fn inline_time(message: u64) -> Vec<u8> {
    with_inline_times(|times| times.get(&message).map(|(_, text)| text.clone()).unwrap_or_default())
}

fn write_avatar_shift(out: &mut Out, state: &mut Row, shifted: bool) {
    if state.avatar == 0 || shifted == state.avatar_shifted {
        return;
    }
    let properties = properties::current();
    let margin = state.avatar_margin;
    let top = margin[1] + if shifted { AVATAR_DECORATION_INSET } else { 0.0 };
    out.update(state.avatar, 1);
    out.prop_quad(properties.margin, [margin[0], top, margin[2], margin[3]]);
    state.avatar_shifted = shifted;
}

fn write_header_layout(out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, text: Option<&Block>, name: bool, time: TimePlacement) {
    state.name_shown = name;
    state.time_shown = time;
    write_column_layout(out, state);
    write_avatar_shift(out, state, name);
    if let Some(text) = text {
        write_host_layout(out, state, text);
    }
    if can_move_time(state) {
        write_time_parent_layout(out, state);
        if time == TimePlacement::Header {
            write_header_fit(out, state);
        }
    }
    track_inside(inside, state, shows_inside(state));
    if state.message != 0 {
        unsafe { wire_apply_message_text(out, state.message) };
    }
}

fn author_node(node: i32, depth: u32) -> Option<i32> {
    if tracked_value(node, TRACK_AUTHOR).is_some() {
        return Some(node);
    }
    if depth >= 3 {
        return None;
    }
    discord_children(node).into_iter().find_map(|child| author_node(child, depth + 1))
}

fn write_header_fit(out: &mut Out, state: &Row) {
    let properties = properties::current();
    for group in state.time_parent_children.iter().copied().filter(|node| *node != state.timestamp) {
        let Some(author) = author_node(group, 0).filter(|author| *author != group) else {
            continue;
        };
        out.update(group, 1);
        out.prop_bool(properties.clip, true);
        out.update(author, 1);
        out.prop_number(properties.shrink, 0.0);
    }
}

fn content_message(batch: &Batch, content: i32) -> u64 {
    let created = batch
        .creation(content)
        .and_then(|creation| read_identifier(batch.bytes, creation))
        .map(|(identifier, _)| message_of_identifier(identifier))
        .filter(|message| *message != 0);
    created
        .or_else(|| super::content_views::view_message(batch.bytes.as_ptr(), batch.spans, content))
        .unwrap_or(0)
}

fn host_row(backgrounds: &Backgrounds, parent: i32) -> Option<i32> {
    backgrounds
        .inside
        .iter()
        .copied()
        .find(|row| backgrounds.rows.get(row).is_some_and(|state| state.quoted_in == parent))
}

#[unsafe(export_name = "wireWriteHostLayout")]
pub unsafe extern "C" fn wire_write_host_layout(out: *mut Out, parent: i32) -> c_int {
    let Some(out) = (unsafe { out.as_mut() }) else { return 0 };
    with_backgrounds(|backgrounds| {
        let Some(state) = host_row(backgrounds, parent).and_then(|row| backgrounds.rows.get(&row)) else {
            return 0;
        };
        let Some(text) = find_block(state, parent) else { return 0 };
        write_host_layout(out, state, &text);
        1
    })
}

fn write_reply_style(out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, mode: ReplyPlacement, color: u32, radius: f64) {
    if state.reply_shown == ReplyPlacement::Inside && mode != ReplyPlacement::Inside {
        match find_block(state, state.quoted_in) {
            Some(quoted) => write_quote_move(out, state, &quoted, false, radius),
            None => release_quote_box(out, state),
        }
        if !state.name_shown && state.time_shown != TimePlacement::Inline {
            state.quoted_in = 0;
        }
    }
    if mode == ReplyPlacement::Inside
        && let Some(text) = text_block(state)
    {
        write_quote_move(out, state, &text, true, radius);
        state.quoted_in = text.id;
    }
    write_preview_style(out, state, mode, color);
    state.reply_shown = mode;
    track_inside(inside, state, shows_inside(state));
}

fn read_time_text(bytes: &[u8], span: &Span) -> Vec<u8> {
    find_string(bytes, span, properties::current().text)
        .filter(|text| text.len() < TIME_TEXT_CAPACITY)
        .map(<[u8]>::to_vec)
        .unwrap_or_default()
}

fn known_parent_of(links: &HashMap<i32, i32>, id: i32) -> i32 {
    match parent_in(links, id) {
        0 if id != 0 => super::children::wire_discord_parent(id),
        parent => parent,
    }
}

fn remember_timestamp(batch: &Batch, links: &HashMap<i32, i32>, state: &mut Row) {
    let timestamps = batch.spans.iter().filter(|span| span.op == Op::Create || span.op == Op::Update);
    for span in timestamps {
        if tracked_value(span.id, TRACK_TIMESTAMP).is_none() {
            continue;
        }
        let parent = known_parent_of(links, span.id);
        let mut ancestor = parent;
        for _ in 0..6 {
            if ancestor == 0 || ancestor == state.header {
                break;
            }
            ancestor = known_parent_of(links, ancestor);
        }
        if parent == 0 || ancestor != state.header {
            continue;
        }
        let children = match batch.list(parent) {
            Some(list) => batch.children(list, BUBBLE_CHILDREN * 2),
            None => super::children::discord_children(parent)
                .into_iter()
                .take(BUBBLE_CHILDREN * 2)
                .collect(),
        };
        let text = read_time_text(batch.bytes, span);
        if children.is_empty() || (span.op == Op::Update && text.is_empty()) {
            continue;
        }
        state.timestamp = span.id;
        state.time_parent = parent;
        state.time_text = text;
        state.time_parent_children = children;
        return;
    }
}

fn remember_avatar(batch: &Batch, links: &HashMap<i32, i32>, rows: &HashSet<i32>, state: &mut Row) {
    let margin = properties::current().margin;
    let found = batch
        .spans
        .iter()
        .filter(|span| span.op == Op::Create)
        .find(|span| tracked_value(span.id, TRACK_AVATAR).is_some() && row_for_node(links, rows, span.id) == state.id);
    if let Some(span) = found {
        state.avatar = span.id;
        state.avatar_margin = quad_property(batch.bytes, span, margin).unwrap_or(NO_PADDING);
    }
}

fn holds_author(node: i32, depth: u32) -> bool {
    if tracked_value(node, TRACK_AUTHOR).is_some() {
        return true;
    }
    depth < 4 && discord_children(node).into_iter().any(|child| holds_author(child, depth + 1))
}

fn release_moved_header(out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, old_header: i32) {
    if !state.name_shown || old_header == 0 {
        state.name_shown = false;
        return;
    }
    let new_header = state.header;
    state.header = old_header;
    let quoted = find_block(state, state.quoted_in);
    write_header_layout(out, state, inside, quoted.as_ref(), false, TimePlacement::Header);
    state.header = new_header;
    if state.reply_shown != ReplyPlacement::Inside {
        state.quoted_in = 0;
    }
}

fn header_is_current(state: &Row) -> bool {
    state.header != 0 && state.column != 0 && discord_children(state.column).contains(&state.header)
}

fn remember_known_header(batch: &Batch, links: &HashMap<i32, i32>, state: &mut Row) {
    if state.column == 0 {
        return;
    }
    let column_children: Vec<i32> = discord_children(state.column).into_iter().take(BUBBLE_CHILDREN * 2).collect();
    let text = text_block(state).map_or(0, |block| block.id);
    let Some(header) = column_children
        .iter()
        .copied()
        .find(|child| holds_author(*child, 0) && !is_ancestor(*child, text))
    else {
        return;
    };
    state.header = header;
    state.column_children = column_children;
    remember_timestamp(batch, links, state);
}

fn remember_header(batch: &Batch, links: &HashMap<i32, i32>, authors: &[i32], state: &mut Row) {
    if state.column == 0 {
        return;
    }
    let column_children = match batch.list(state.column) {
        Some(list) => batch.children(list, BUBBLE_CHILDREN * 2),
        None => discord_children(state.column).into_iter().take(BUBBLE_CHILDREN * 2).collect(),
    };
    if column_children.is_empty() {
        return;
    }
    let text = text_block(state).map_or(0, |block| block.id);
    for author in authors {
        let mut node = *author;
        let mut parent = known_parent(links, node);
        for _ in 0..8 {
            if parent == 0 || parent == state.column {
                break;
            }
            node = parent;
            parent = known_parent(links, node);
        }
        if parent != state.column || has_ancestor(links, text, node) {
            continue;
        }
        state.header = node;
        state.column_children = column_children;
        remember_timestamp(batch, links, state);
        return;
    }
    remember_known_header(batch, links, state);
}

fn keep_quotes_inside(batch: &Batch, backgrounds: &mut Backgrounds, out: &mut Out, changed: &mut c_int) {
    let Backgrounds { rows, inside } = backgrounds;
    for row in inside.clone() {
        let Some(state) = rows.get_mut(&row) else {
            untrack_inside(inside, row);
            continue;
        };
        let quoting = state.reply_shown == ReplyPlacement::Inside;
        if !quoting && !state.name_shown && state.time_shown == TimePlacement::Header {
            untrack_inside(inside, row);
            continue;
        }
        let bar_list = if quoting { batch.list(state.reply_bar) } else { None };
        let text_list = batch.list(state.quoted_in);
        let column_list = if state.name_shown { batch.list(state.column) } else { None };
        let time_list = if state.time_shown != TimePlacement::Header {
            batch.list(state.time_parent)
        } else {
            None
        };
        if let Some(time_list) = time_list {
            state.time_parent_children = batch.children(time_list, BUBBLE_CHILDREN * 2);
            put_original_once(out, batch.bytes, changed);
            write_time_parent_layout(out, state);
        }
        if bar_list.is_none() && text_list.is_none() && column_list.is_none() {
            continue;
        }
        if let Some(bar_list) = bar_list {
            state.bar_children = batch.children(bar_list, BUBBLE_CHILDREN);
            if state.bar_children.len() > 1 {
                state.reply = state.bar_children[1];
            }
        }
        if let Some(column_list) = column_list {
            state.column_children = batch.children(column_list, BUBBLE_CHILDREN * 2);
        }
        let Some(index) = state.blocks.iter().position(|block| block.id == state.quoted_in) else {
            continue;
        };
        if text_list.is_some() {
            remember_block_children(batch, &mut state.blocks[index]);
        }
        put_original_once(out, batch.bytes, changed);
        let text = state.blocks[index].clone();
        if quoting {
            write_quote_move(out, state, &text, true, state.applied_radius);
            if bar_list.is_some() {
                write_preview_style(out, state, ReplyPlacement::Inside, state.applied_color);
            }
        }
        if column_list.is_some() {
            write_column_layout(out, state);
        }
        if !quoting {
            write_host_layout(out, state, &text);
        }
    }
}

fn row_for_column(rows: &HashMap<i32, Row>, column: i32) -> Option<i32> {
    if column == 0 {
        return None;
    }
    rows.values().find(|state| state.column == column).map(|state| state.id)
}

fn restore_recycled_row(batch: &Batch, out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, changed: &mut c_int) {
    put_original_once(out, batch.bytes, changed);
    if state.quote_box != 0 {
        match find_block(state, state.quoted_in) {
            Some(quoted) => write_quote_move(out, state, &quoted, false, state.applied_radius),
            None => release_quote_box(out, state),
        }
    }
    state.name_shown = false;
    state.time_shown = TimePlacement::Header;
    if let Some(text) = text_block(state).filter(|text| batch.list(text.id).is_none()) {
        write_host_layout(out, state, &text);
    }
    if state.column != 0 && batch.list(state.column).is_none() {
        write_column_layout(out, state);
    }
    if can_move_time(state) && batch.list(state.time_parent).is_none() {
        write_time_parent_layout(out, state);
    }
    let host = detach_media_host(state);
    clear_bubble_style(out, state, inside, changed);
    remove_media_host(out, host);
    reset_bubble_nodes(state, inside);
}

fn reset_bubble_nodes(state: &mut Row, inside: &mut Vec<i32>) {
    state.blocks.clear();
    state.shown_blocks = 0;
    state.column = 0;
    state.reply = 0;
    state.bubble = false;
    state.reply_shown = ReplyPlacement::Above;
    state.reply_width_fill = false;
    state.column_flex = None;
    state.column_fill = None;
    state.reply_bar = 0;
    state.quoted_in = 0;
    state.quote_box = 0;
    state.media_host = 0;
    state.header = 0;
    state.timestamp = 0;
    state.time_parent = 0;
    state.time_parent_children.clear();
    state.column_children.clear();
    state.name_shown = false;
    state.time_shown = TimePlacement::Header;
    state.avatar = 0;
    state.avatar_shifted = false;
    state.corners = -1;
    track_inside(inside, state, false);
}

fn has_ancestor(links: &HashMap<i32, i32>, id: i32, ancestor: i32) -> bool {
    let mut node = id;
    for _ in 0..24 {
        if node == 0 {
            return false;
        }
        if node == ancestor {
            return true;
        }
        node = known_parent_of(links, node);
    }
    false
}

fn block_column(links: &HashMap<i32, i32>, state: &Row, id: i32) -> i32 {
    if state.column != 0 && has_ancestor(links, id, state.column) {
        return state.column;
    }
    known_parent_of(links, id)
}

fn inside_reply(links: &HashMap<i32, i32>, state: &Row, id: i32) -> bool {
    state.reply_bar != 0 && (has_ancestor(links, id, state.reply_bar) || has_ancestor(links, state.reply_bar, id))
}

fn remember_block(batch: &Batch, links: &HashMap<i32, i32>, state: &mut Row, id: i32, media: bool) {
    if inside_reply(links, state, id) {
        return;
    }
    let voice = media && holds_voice_player(batch, id);
    let media = media && !voice;
    let text = text_block(state);
    if media && text.as_ref().is_some_and(|block| has_ancestor(links, block.id, id)) {
        return;
    }
    let Some(index) = add_block(state, id, media) else { return };
    let properties = properties::current();
    if media
        && let Some(quad) = batch
            .creation(id)
            .and_then(|creation| quad_property(batch.bytes, creation, properties.padding))
    {
        state.blocks[index].padding = quad;
    }
    if media
        && let Some(quad) = batch
            .creation(id)
            .and_then(|creation| quad_property(batch.bytes, creation, properties.margin))
    {
        state.blocks[index].margin = quad;
    }
    remember_block_children(batch, &mut state.blocks[index]);
    state.blocks[index].sticker |= voice;
    if media {
        state.blocks[index].sized = full_width_media(batch, id);
    }
    let primary = !media && text.is_none_or(|block| block.id == id);
    let column = if primary {
        known_parent_of(links, id)
    } else {
        block_column(links, state, id)
    };
    state.blocks[index].parent = column;
    if column != 0 && (state.column == 0 || primary || state.column == column) {
        if column != state.column {
            state.column = column;
            state.column_flex = None;
            state.column_fill = None;
            for block in &mut state.blocks {
                if has_ancestor(links, block.id, column) {
                    block.parent = column;
                }
            }
        }
        if let Some(creation) = batch.creation(column) {
            state.column_flex = number_property(batch.bytes, creation, properties.flex);
            state.column_fill = Some(string_is(batch.bytes, creation, properties.width, b"fill"));
        }
    }
}

fn replace_text_block(state: &mut Row, id: i32) {
    let Some(index) = state.blocks.iter().position(|block| !block.media && block.id != id) else {
        return;
    };
    if state.quoted_in == state.blocks[index].id {
        state.quoted_in = id;
    }
    state.blocks[index] = Block { id, ..Block::default() };
    if state.shown_blocks > index {
        state.shown_blocks = index;
    }
}

fn bubble_late_blocks(
    batch: &Batch,
    links: &HashMap<i32, i32>,
    backgrounds: &mut Backgrounds,
    blocks: &[i32],
    kind: LateBlockKind,
    out: &mut Out,
    changed: &mut c_int,
) {
    for block in blocks.iter().copied().filter(|block| *block != 0) {
        let Some(row) = ancestor_row(&backgrounds.rows, links, block) else {
            continue;
        };
        let Backgrounds { rows, inside } = backgrounds;
        let Some(state) = rows.get_mut(&row) else { continue };
        if matches!(kind, LateBlockKind::Content) {
            replace_text_block(state, block);
        }
        remember_block(batch, links, state, block, matches!(kind, LateBlockKind::Media));
        if matches!(kind, LateBlockKind::Sticker) {
            mark_sticker_block(batch, state, block);
        }
        let header = state.header;
        if !header_is_current(state) {
            state.header = 0;
            remember_known_header(batch, links, state);
        }
        let moved = state.header != header;
        if moved && state.name_shown {
            put_original_once(out, batch.bytes, changed);
            release_moved_header(out, state, inside, header);
        }
        if !state.bubble || moved {
            if state.has_original {
                apply_background_style(out, state, inside, Some(batch.bytes), changed);
            }
            continue;
        }
        if state.shown_blocks == state.blocks.len() {
            continue;
        }
        put_original_once(out, batch.bytes, changed);
        let merged = mergeable(state, true, state.header == 0 || state.name_shown);
        let (color, radius) = (state.applied_color, state.applied_radius);
        write_bubble_update(out, state, true, merged, color, radius);
        state.shown_blocks = state.blocks.len();
        if state.reply_shown == ReplyPlacement::Inside
            && let Some(quoted) = find_block(state, state.quoted_in)
        {
            write_quote_move(out, state, &quoted, true, state.applied_radius);
        }
    }
}

fn has_block_content(state: &Row) -> bool {
    state
        .blocks
        .iter()
        .any(|block| block.has_content || !block.children.is_empty() || block.card != 0)
}

fn background_style(state: &Row) -> Option<(c_int, AstralMessageBackgroundStyle)> {
    let mut style = AstralMessageBackgroundStyle::default();
    let Some(decorator) = BACKGROUND_DECORATOR.get::<AstralMessageBackgroundDecorator>() else {
        return Some((0, style));
    };
    let context = AstralMessageBackgroundContext {
        message_id: state.message,
        user_id: state.user,
        channel_id: state.channel,
    };
    let result = unsafe { decorator(&context, &mut style) };
    if result < 0 {
        wire_mark_refresh_busy();
        return None;
    }
    Some((result, style))
}

fn apply_background_style(out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, original: Option<&[u8]>, changed: &mut c_int) {
    let Some((result, style)) = background_style(state) else { return };
    let active = result > 0 && valid_style(&style);
    let bubble = active && style.bubble != 0 && has_block_content(state);
    let hosted = wants_media_host(state, bubble, style.name_inside != 0);
    if hosted && state.media_host == 0 {
        match original {
            Some(original) => put_original_once(out, original, changed),
            None => *changed = 1,
        }
        create_media_host(out, state);
    }
    let stale_host = if hosted { 0 } else { detach_media_host(state) };
    let text = text_block(state);
    let mut reply = if bubble && state.reply != 0 {
        style.reply
    } else {
        ReplyPlacement::Above
    };
    if reply == ReplyPlacement::Inside && text.is_none() {
        reply = ReplyPlacement::Bubble;
    }
    let name = bubble && style.name_inside != 0 && state.header != 0 && !state.column_children.is_empty() && text.is_some();
    let mut time = if bubble && can_move_time(state) {
        style.time
    } else {
        TimePlacement::Header
    };
    let has_text = text
        .as_ref()
        .is_some_and(|text| text.id != state.media_host && !remembered_forwarded(text.id));
    if time == TimePlacement::Inline && (!name || !has_text) {
        time = TimePlacement::Header;
    }
    let color = if active { style.color } else { state.original_color };
    let radius = if active { style.radius } else { state.original_radius };
    if stale_host == 0
        && active == state.active
        && bubble == state.bubble
        && reply == state.reply_shown
        && name == state.name_shown
        && time == state.time_shown
        && style.grouping == state.grouping
        && mergeable(state, bubble, state.header == 0 || name) == state.merged
        && (!bubble || state.shown_blocks == state.blocks.len())
        && (!active || (color == state.applied_color && radius == state.applied_radius && bubble_padding(&style) == state.applied_padding))
        && (!active || style.surface == state.surface)
    {
        return;
    }
    state.applied_padding = if active { bubble_padding(&style) } else { BUBBLE_PADDING };
    state.surface = if active { style.surface } else { BubbleSurface::default() };
    if style.grouping != state.grouping || (bubble && !state.bubble) {
        state.grouping = style.grouping;
        state.corners = grouped_corners(state);
    }
    match original {
        Some(original) => put_original_once(out, original, changed),
        None => *changed = 1,
    }
    let merged = mergeable(state, bubble, state.header == 0 || name);
    if bubble || state.bubble {
        write_bubble_update(out, state, bubble, merged, color, radius);
    }
    if reply != state.reply_shown {
        write_reply_style(out, state, inside, reply, color, radius);
    }
    if name != state.name_shown || time != state.time_shown {
        let text = if name {
            text_block(state)
        } else {
            find_block(state, state.quoted_in)
        };
        write_header_layout(out, state, inside, text.as_ref(), name, time);
        match text {
            Some(text) if name => state.quoted_in = text.id,
            _ if state.reply_shown != ReplyPlacement::Inside => state.quoted_in = 0,
            _ => {}
        }
        track_inside(inside, state, shows_inside(state));
    }
    if bubble || style.bubble != 0 {
        write_background_update(out, state.id, state.original_color, state.original_radius);
    } else {
        write_background_update(out, state.id, color, radius);
    }
    state.bubble = bubble;
    write_inner_padding(out, state);
    state.shown_blocks = if bubble { state.blocks.len() } else { 0 };
    if active {
        state.applied_color = color;
        state.applied_radius = radius;
    }
    state.active = active;
    remove_media_host(out, stale_host);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_refresh_message_backgrounds(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    let mut out = Out::batch();
    let channel = current_channel();
    let mut any: c_int = 0;
    with_backgrounds(|backgrounds| {
        let Backgrounds { rows, inside } = &mut *backgrounds;
        for state in rows.values_mut() {
            if state.id <= 0 || !state.has_original || (channel != 0 && state.channel != 0 && state.channel != channel) {
                continue;
            }
            apply_background_style(&mut out, state, inside, None, &mut any);
        }
        let fresh = publish_times(backgrounds);
        let mut update = Out::default();
        if super::message_text::reapply_message_texts(&mut update, &fresh) && update.failed == 0 {
            out.put(unsafe { core::slice::from_raw_parts(update.bytes, update.length) });
            any = 1;
        }
        update.discard();
    });
    if any == 0 {
        out.discard();
        return 0;
    }
    c_int::from(out.finish(buffer))
}

fn span_sets(bytes: &[u8], span: &Span, wanted: u16) -> bool {
    let (mut cursor, count) = property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            return false;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted {
            return true;
        }
        cursor.skip_value(tag, 0);
    }
    false
}

fn release_reused_blocks(batch: &Batch, backgrounds: &mut Backgrounds, out: &mut Out, changed: &mut c_int) {
    let properties = properties::current();
    for span in batch.spans.iter().filter(|span| span.op == Op::Update) {
        if !span_sets(batch.bytes, span, properties.accessibility_id) {
            continue;
        }
        if find_string(batch.bytes, span, properties.accessibility_id).is_some_and(|identifier| identifier.starts_with(CONTENT_PREFIX)) {
            continue;
        }
        for state in backgrounds.rows.values_mut() {
            let Some(index) = state.blocks.iter().position(|block| block.id == span.id) else {
                continue;
            };
            state.blocks.remove(index);
            state.shown_blocks = state.shown_blocks.min(state.blocks.len());
            let reset: Vec<u16> = [properties.background, properties.radius, properties.padding]
                .into_iter()
                .filter(|property| !span_sets(batch.bytes, span, *property))
                .collect();
            if reset.is_empty() {
                continue;
            }
            put_original_once(out, batch.bytes, changed);
            out.update(span.id, reset.len() as u16);
            for property in reset {
                out.prop_unset(property);
            }
        }
    }
}

fn clear_bubble_style(out: &mut Out, state: &mut Row, inside: &mut Vec<i32>, changed: &mut c_int) {
    if state.bubble || state.merged {
        write_bubble_update(out, state, false, false, 0, 0.0);
        write_inner_padding(out, state);
    }
    if state.avatar_shifted {
        write_avatar_shift(out, state, false);
    }
    write_background_update(out, state.id, state.original_color, state.original_radius);
    track_inside(inside, state, false);
    *changed = 1;
}

const BUBBLE_PROPERTIES: usize = 9;

fn bubble_properties() -> [u16; BUBBLE_PROPERTIES] {
    let properties = properties::current();
    [
        properties.background,
        properties.radius,
        properties.padding,
        properties.margin,
        properties.width,
        properties.radius_top_left,
        properties.radius_top_right,
        properties.radius_bottom_left,
        properties.radius_bottom_right,
    ]
}

fn forget_block(batch: &Batch, backgrounds: &mut Backgrounds, id: i32, kept: &[u16], out: &mut Out, changed: &mut c_int) {
    for state in backgrounds.rows.values_mut() {
        let Some(index) = state.blocks.iter().position(|block| block.id == id) else {
            continue;
        };
        state.blocks.remove(index);
        state.shown_blocks = state.shown_blocks.min(state.blocks.len());
        if state.quoted_in == id {
            state.quoted_in = 0;
        }
        let cleared: Vec<u16> = bubble_properties()
            .into_iter()
            .filter(|property| !kept.contains(property))
            .collect();
        if cleared.is_empty() {
            continue;
        }
        put_original_once(out, batch.bytes, changed);
        let width = properties::current().width;
        out.update(id, cleared.len() as u16);
        for property in cleared {
            if property == width {
                out.prop_string(width, b"fill");
            } else {
                out.prop_unset(property);
            }
        }
        *changed = 1;
    }
}

fn forget_removed_rows(batch: &Batch, backgrounds: &mut Backgrounds, out: &mut Out, changed: &mut c_int) {
    for removed in super::children::removed_descendants() {
        if backgrounds.rows.remove(&removed).is_some() {
            untrack_inside(&mut backgrounds.inside, removed);
        }
    }
    for span in batch.spans.iter().filter(|span| span.op == Op::Remove) {
        for position in 0..span.child_count {
            let id = batch.child(span, position);
            if batch.creation(id).is_some() {
                continue;
            }
            if let Some(mut state) = backgrounds.rows.remove(&id) {
                put_original_once(out, batch.bytes, changed);
                clear_bubble_style(out, &mut state, &mut backgrounds.inside, changed);
                untrack_inside(&mut backgrounds.inside, id);
            }
            forget_block(batch, backgrounds, id, &[], out, changed);
        }
    }
}

fn loses_content_identifier(batch: &Batch, span: &Span) -> bool {
    let identifier = properties::current().accessibility_id;
    span.op == Op::Update
        && has_property(batch.bytes, span, identifier)
        && !find_string(batch.bytes, span, identifier).is_some_and(|text| text.starts_with(CONTENT_PREFIX))
}

fn clear_column_paint(out: &mut Out, column: i32) {
    let properties = properties::current();
    out.update(column, 7);
    out.prop_bool(properties.clip, false);
    out.prop_long(properties.background, 0);
    out.prop_number(properties.radius, 0.0);
    out.prop_unset(properties.radius_top_left);
    out.prop_unset(properties.radius_top_right);
    out.prop_unset(properties.radius_bottom_left);
    out.prop_unset(properties.radius_bottom_right);
}

fn prune_detached_blocks(batch: &Batch, backgrounds: &mut Backgrounds, out: &mut Out, changed: &mut c_int) {
    for state in backgrounds.rows.values_mut().filter(|state| state.column != 0) {
        let Some(list) = batch.list(state.column) else { continue };
        let children = batch.children(list, usize::MAX);
        let (column, host) = (state.column, state.media_host);
        let known: Vec<i32> = state
            .column_children
            .iter()
            .copied()
            .chain(state.blocks.iter().filter(|block| block.parent == column).map(|block| block.id))
            .filter(|node| *node != host)
            .collect();
        if !known.is_empty() && !known.iter().any(|node| children.contains(node)) {
            if state.merged {
                put_original_once(out, batch.bytes, changed);
                clear_column_paint(out, column);
            }
            state.blocks.retain(|block| block.parent != column || block.id == host);
            forget_column(state);
            state.quoted_in = 0;
            state.shown_blocks = state.shown_blocks.min(state.blocks.len());
            continue;
        }
        let detached = |block: &Block| block.parent == column && block.id != host && !children.contains(&block.id);
        if !state.blocks.iter().any(detached) {
            continue;
        }
        if state.blocks.iter().any(|block| detached(block) && !block.media) {
            state.name_shown = false;
            state.time_shown = TimePlacement::Header;
        }
        state.blocks.retain(|block| !detached(block));
        if !state.blocks.iter().any(|block| block.id == state.quoted_in) {
            state.quoted_in = 0;
        }
        state.shown_blocks = state.shown_blocks.min(state.blocks.len());
    }
}

fn forget_column(state: &mut Row) {
    state.column = 0;
    state.column_children.clear();
    state.column_flex = None;
    state.column_fill = None;
    state.merged = false;
    state.name_shown = false;
    state.time_shown = TimePlacement::Header;
    state.media_host = 0;
    state.header = 0;
}

fn forget_untagged_blocks(batch: &Batch, backgrounds: &mut Backgrounds, out: &mut Out, changed: &mut c_int) {
    for span in batch.spans.iter().filter(|span| loses_content_identifier(batch, span)) {
        let text_block = backgrounds
            .rows
            .values()
            .any(|state| state.blocks.iter().any(|block| block.id == span.id && !block.media));
        if !text_block {
            continue;
        }
        let kept: Vec<u16> = bubble_properties()
            .into_iter()
            .filter(|property| has_property(batch.bytes, span, *property))
            .collect();
        forget_block(batch, backgrounds, span.id, &kept, out, changed);
    }
}

fn listed_header(rows: &HashMap<i32, Row>, id: i32) -> Option<i32> {
    rows.get(&id).filter(|state| state.has_original).map(|state| state.header)
}

fn remember_inner_views(batch: &Batch, rows: &mut HashMap<i32, Row>) {
    let padding = properties::current().padding;
    for span in batch.spans.iter().filter(|span| span.op == Op::SetChildren && span.child_count > 0) {
        let Some(state) = rows.get_mut(&span.id).filter(|state| state.has_original) else {
            continue;
        };
        let inner = batch.child(span, 0);
        if inner == state.inner {
            continue;
        }
        let Some(creation) = batch.creation(inner) else { continue };
        state.inner = inner;
        state.inner_padding = quad_property(batch.bytes, creation, padding).unwrap_or(NO_PADDING);
        state.inner_applied = None;
    }
}

fn follow_inner_padding(batch: &Batch, rows: &mut HashMap<i32, Row>) {
    let padding = properties::current().padding;
    for span in batch.spans.iter().filter(|span| span.op == Op::Update) {
        let Some(quad) = quad_property(batch.bytes, span, padding) else {
            continue;
        };
        for state in rows.values_mut().filter(|state| state.inner == span.id) {
            state.inner_padding = quad;
            state.inner_applied = None;
        }
    }
}

fn group_rows(batch: &Batch, rows: &mut HashMap<i32, Row>, out: &mut Out, changed: &mut c_int) {
    remember_inner_views(batch, rows);
    for span in batch
        .spans
        .iter()
        .filter(|span| span.op == Op::SetChildren && span.child_count >= 2)
    {
        let mut previous = false;
        for position in 0..span.child_count {
            let id = batch.child(span, position);
            let Some(header) = listed_header(rows, id) else {
                previous = false;
                continue;
            };
            let next = if position + 1 < span.child_count {
                listed_header(rows, batch.child(span, position + 1))
            } else {
                None
            };
            let start = !previous || header != 0;
            let end = next.is_none_or(|header| header != 0);
            previous = true;
            let Some(state) = rows.get_mut(&id) else { continue };
            state.group_start = start;
            state.group_end = end;
            let corners = grouped_corners(state);
            if !state.bubble {
                state.corners = corners;
                continue;
            }
            if corners == state.corners && wanted_inner_padding(state) == state.inner_applied {
                continue;
            }
            put_original_once(out, batch.bytes, changed);
            if corners != state.corners {
                state.corners = corners;
                write_corners(out, state, true, state.applied_radius);
            }
            write_inner_padding(out, state);
        }
    }
}

fn row_state(rows: &mut HashMap<i32, Row>, id: i32) -> Option<&mut Row> {
    if id == 0 {
        return None;
    }
    if !rows.contains_key(&id) && rows.len() >= MAX_DECORATED {
        let evicted = rows.iter().find(|(_, state)| !state.has_original).map(|(key, _)| *key)?;
        rows.remove(&evicted);
    }
    Some(rows.entry(id).or_insert_with(|| Row {
        id,
        corners: -1,
        group_end: true,
        group_start: true,
        ..Row::default()
    }))
}

fn finish_backgrounds(
    batch: &Batch,
    backgrounds: &mut Backgrounds,
    links: &HashMap<i32, i32>,
    blocks: &LateBlocks<'_>,
    out: &mut Out,
    changed: &mut c_int,
) {
    release_reused_blocks(batch, backgrounds, out, changed);
    bubble_late_blocks(batch, links, backgrounds, blocks.contents, LateBlockKind::Content, out, changed);
    bubble_late_blocks(batch, links, backgrounds, blocks.media, LateBlockKind::Media, out, changed);
    bubble_late_blocks(batch, links, backgrounds, blocks.stickers, LateBlockKind::Sticker, out, changed);
    keep_quotes_inside(batch, backgrounds, out, changed);
    group_rows(batch, &mut backgrounds.rows, out, changed);
    forget_removed_rows(batch, backgrounds, out, changed);
    let mut retimed = refresh_time_texts(batch, backgrounds);
    for message in publish_times(backgrounds) {
        if !retimed.contains(&message) {
            retimed.push(message);
        }
    }
    reapply_times(&retimed, batch.bytes, out, changed);
}

fn refresh_time_texts(batch: &Batch, backgrounds: &mut Backgrounds) -> Vec<u64> {
    let mut retimed = Vec::new();
    for span in batch.spans.iter().filter(|span| span.op == Op::Update) {
        let text = read_time_text(batch.bytes, span);
        if text.is_empty() {
            continue;
        }
        let Some(state) = backgrounds.rows.values_mut().find(|state| state.timestamp == span.id) else {
            continue;
        };
        if text == state.time_text {
            continue;
        }
        state.time_text = text;
        if state.time_shown == TimePlacement::Inline && state.message != 0 {
            retimed.push(state.message);
        }
    }
    retimed
}

fn message_backgrounds(batch: &Batch, out: &mut Out, changed: &mut c_int) {
    let properties = properties::current();
    let mut links: HashMap<i32, i32> = HashMap::default();
    let mut row_ids: HashSet<i32> = HashSet::default();
    let mut listed: Vec<ListedRow> = Vec::new();
    let mut contents: Vec<i32> = Vec::new();
    let mut media: Vec<i32> = Vec::new();
    let mut sticker_nodes: Vec<i32> = Vec::new();
    let mut authors: Vec<i32> = Vec::new();
    for span in batch.spans {
        if span.op == Op::SetChildren {
            for position in 0..span.child_count {
                let node = batch.child(span, position);
                if node != 0 {
                    links.insert(node, span.id);
                }
            }
        } else if contents.len() < ROW_CAPACITY && is_content_block(batch, span) {
            contents.push(span.id);
        } else if span.op == Op::Create
            && listed.len() < ROW_CAPACITY
            && string_is(batch.bytes, span, properties.accessibility_id, b"message-row")
        {
            listed.push(ListedRow {
                id: span.id,
                ..ListedRow::default()
            });
            row_ids.insert(span.id);
        } else if media.len() < MEDIA_CAPACITY && is_media_block(batch, span) {
            media.push(span.id);
        } else if sticker_nodes.len() < MEDIA_CAPACITY && is_sticker_node(batch, span) {
            sticker_nodes.push(span.id);
        }
    }
    media.extend(embedded_media_blocks(batch, &links));
    let mut stickers = Vec::new();
    for id in sticker_nodes {
        if let Some(block) = sticker_bubble_block(batch, &links, id)
            && !stickers.contains(&block)
        {
            stickers.push(block);
        }
    }
    drop_forwarded_parts(batch, &links, &mut contents);
    drop_forwarded_parts(batch, &links, &mut media);
    drop_forwarded_parts(batch, &links, &mut stickers);
    lift_forwarded_blocks(batch, &links, &mut contents);
    with_backgrounds(|backgrounds| {
        follow_inner_padding(batch, &mut backgrounds.rows);
        prune_detached_blocks(batch, backgrounds, out, changed);
        forget_untagged_blocks(batch, backgrounds, out, changed);
        for span in batch.spans {
            if listed.len() >= ROW_CAPACITY {
                break;
            }
            if !matches!(span.op, 1..=3) {
                continue;
            }
            let Some(state) = backgrounds.rows.get(&span.id).filter(|state| state.has_original) else {
                continue;
            };
            if batch.was_removed(span.id) || listed.iter().any(|row| row.id == span.id) {
                continue;
            }
            listed.push(ListedRow {
                id: state.id,
                message: state.message,
                user: state.user,
                content: 0,
            });
            row_ids.insert(state.id);
        }
        for span in batch.spans.iter().filter(|span| span.op == Op::Create || span.op == Op::Update) {
            if listed.len() >= ROW_CAPACITY || tracked_value(span.id, TRACK_AUTHOR).is_none() {
                continue;
            }
            let Some(row) = ancestor_row(&backgrounds.rows, &links, span.id) else {
                continue;
            };
            let Some(state) = backgrounds.rows.get(&row).filter(|state| state.has_original) else {
                continue;
            };
            if batch.was_removed(row) || listed.iter().any(|listed| listed.id == row) {
                continue;
            }
            listed.push(ListedRow {
                id: state.id,
                message: state.message,
                user: state.user,
                content: 0,
            });
            row_ids.insert(state.id);
        }
        if listed.is_empty() {
            let blocks = LateBlocks {
                contents: &contents,
                media: &media,
                stickers: &stickers,
            };
            finish_backgrounds(batch, backgrounds, &links, &blocks, out, changed);
            return;
        }
        for span in batch.spans.iter().filter(|span| span.op == Op::Create || span.op == Op::Update) {
            let Some(message) = tracked_value(span.id, TRACK_AUTHOR) else {
                continue;
            };
            if authors.len() < ROW_CAPACITY {
                authors.push(span.id);
            }
            let id = row_for_node(&links, &row_ids, span.id);
            let Some(row) = listed.iter_mut().find(|row| row.id == id) else {
                continue;
            };
            if row.message != 0 && batch.creation(id).is_none() && batch.creation(span.id).is_none() {
                continue;
            }
            row.message = message;
            row.user = author_of(message);
        }
        for content in contents.iter_mut() {
            let id = row_for_node(&links, &row_ids, *content);
            let Some(row) = listed.iter_mut().find(|row| row.id == id) else {
                continue;
            };
            row.content = *content;
            let shown = content_message(batch, *content);
            if shown != 0 {
                row.message = shown;
            }
            *content = 0;
        }
        let decorating = BACKGROUND_DECORATOR.get::<AstralMessageBackgroundDecorator>().is_some();
        for row in &listed {
            let creation = batch.creation(row.id);
            let Backgrounds { rows, inside } = &mut *backgrounds;
            if row.message == 0 && !rows.contains_key(&row.id) && !decorating && !TRACKING.load(Ordering::Acquire) {
                continue;
            }
            let Some(state) = row_state(rows, row.id) else { continue };
            if let Some(creation) = creation {
                if state.has_original {
                    put_original_once(out, batch.bytes, changed);
                    clear_bubble_style(out, state, inside, changed);
                }
                capture_original(batch, Some(creation), state);
                reset_bubble_nodes(state, inside);
                remember_reply(batch, state, row.id);
                state.active = false;
                state.message = row.message;
                state.user = row.user;
                state.channel = current_channel();
            } else if row.message != 0 {
                if state.message != 0 && state.message != row.message && state.has_original {
                    restore_recycled_row(batch, out, state, inside, changed);
                }
                if state.message != row.message {
                    state.time_text.clear();
                    remember_timestamp(batch, &links, state);
                }
                if state.reply == 0 {
                    remember_recycled_reply(batch, state, row.id);
                }
                state.message = row.message;
                state.user = row.user;
                state.channel = current_channel();
            }
            if !state.has_original {
                capture_original(batch, creation, state);
            }
            if row.content != 0 {
                replace_text_block(state, row.content);
                remember_block(batch, &links, state, row.content, false);
            }
            for block in media.iter_mut() {
                if *block == 0 || row_for_node(&links, &row_ids, *block) != row.id {
                    continue;
                }
                remember_block(batch, &links, state, *block, true);
                *block = 0;
            }
            for block in stickers.iter_mut() {
                if *block == 0 || row_for_node(&links, &row_ids, *block) != row.id {
                    continue;
                }
                remember_block(batch, &links, state, *block, false);
                mark_sticker_block(batch, state, *block);
                *block = 0;
            }
            if !header_is_current(state) {
                let header = state.header;
                state.header = 0;
                remember_header(batch, &links, &authors, state);
                if state.header != header && state.name_shown {
                    put_original_once(out, batch.bytes, changed);
                    release_moved_header(out, state, inside, header);
                }
            }
            if state.avatar == 0 {
                remember_avatar(batch, &links, &row_ids, state);
            }
            apply_background_style(out, state, inside, Some(batch.bytes), changed);
        }
        let blocks = LateBlocks {
            contents: &contents,
            media: &media,
            stickers: &stickers,
        };
        finish_backgrounds(batch, backgrounds, &links, &blocks, out, changed);
    });
}

fn encode_base64(bytes: &[u8], into: &mut Vec<u8>) {
    for chunk in bytes.chunks(3) {
        let value = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        into.push(BASE64[(value >> 18) as usize & 63]);
        into.push(BASE64[(value >> 12) as usize & 63]);
        into.push(if chunk.len() > 1 {
            BASE64[(value >> 6) as usize & 63]
        } else {
            b'='
        });
        into.push(if chunk.len() > 2 { BASE64[value as usize & 63] } else { b'=' });
    }
}

fn encoded_icon(path: &[u8]) -> Option<Vec<u8>> {
    let data = std::fs::read(std::ffi::OsStr::from_bytes(path)).ok()?;
    if data.is_empty() || data.len() > MAX_ICON_FILE_BYTES {
        return None;
    }
    let webp = crate::support::bytes::contains(path, b".webp");
    let mut uri = if webp {
        b"data:image/webp;base64,".to_vec()
    } else {
        b"data:image/png;base64,".to_vec()
    };
    encode_base64(&data, &mut uri);
    Some(uri)
}

pub(crate) fn icon_uri(icon: &[u8]) -> Option<Vec<u8>> {
    let Some(path) = icon.strip_prefix(b"file://") else {
        return Some(icon.to_vec());
    };
    if let Some((_, uri)) = lock(&ICONS).0.iter().find(|(cached, _)| cached == path) {
        return Some(uri.clone());
    }
    let uri = encoded_icon(path)?;
    let mut icons = lock(&ICONS);
    let slot = icons.1 % ICON_CACHE_SIZE;
    icons.1 = icons.1.wrapping_add(1);
    let entry = (path.to_vec(), uri.clone());
    if slot < icons.0.len() {
        icons.0[slot] = entry;
    } else {
        icons.0.push(entry);
    }
    Some(uri)
}

fn build_icon_tag(out: &mut Out, tag: &AstralTag, nodes: &mut Vec<i32>) -> i32 {
    let Some(uri) = icon_uri(field(&tag.icon)) else { return 0 };
    let properties = properties::current();
    let icon = tag_id();
    let action = field(&tag.action_id);
    let count = 6 + u16::from(tag.tint != 0) + if action.is_empty() { 0 } else { 2 };
    out.create(icon, b"image", count);
    out.prop_string(properties.uri, &uri);
    out.prop_number(properties.width, ICON_TAG_SIZE);
    out.prop_number(properties.height, ICON_TAG_SIZE);
    out.prop_string(properties.scale, b"fit");
    out.prop_number(properties.shrink, 0.0);
    if action.is_empty() {
        out.prop_bool(properties.accessibility_hidden, true);
    } else {
        out.prop_string(properties.accessibility_label, field(&tag.text));
        out.prop_string(properties.accessibility_id, action);
        out.prop_events(properties.on, b"press");
    }
    if tag.tint != 0 {
        out.prop_long(properties.tint, i64::from(tag.tint));
    }
    nodes.push(icon);
    icon
}

fn build_bars_tag(out: &mut Out, tag: &AstralTag, nodes: &mut Vec<i32>) -> i32 {
    let properties = properties::current();
    let action = field(&tag.action_id);
    let label = field(&tag.text);
    let root = tag_id();
    out.create(root, b"view", if action.is_empty() { 8 } else { 11 });
    out.prop_string(properties.direction, b"row");
    out.prop_string(properties.align, b"end");
    out.prop_string(properties.justify, b"start");
    out.prop_number(properties.width, 16.0);
    out.prop_number(properties.height, 20.0);
    out.prop_number(properties.gap, 1.2);
    out.prop_quad(properties.padding, [0.0, 5.2, 5.2, 1.2]);
    if action.is_empty() {
        out.prop_bool(properties.accessibility_hidden, true);
    } else {
        out.prop_string(properties.role, b"button");
        out.prop_string(properties.accessibility_id, action);
        out.prop_string(properties.accessibility_label, label);
        out.prop_events(properties.on, b"press");
    }
    let frames = [(2.4, 2.4), (2.4, 6.0), (2.4, 9.6)];
    let colors = if tag.gradient_count >= 3 {
        tag.gradient
    } else {
        [tag.foreground, tag.foreground, tag.foreground]
    };
    let mut children = [0; 3];
    for index in 0..3 {
        let bar = tag_id();
        children[index] = bar;
        out.create(bar, b"view", 4);
        out.prop_number(properties.width, frames[index].0);
        out.prop_number(properties.height, frames[index].1);
        out.prop_long(properties.background, i64::from(colors[index]));
        out.prop_number(properties.radius, 0.5);
        nodes.push(bar);
    }
    out.put_children(root, &children);
    nodes.push(root);
    root
}

fn build_tag(out: &mut Out, tag: &AstralTag, nodes: &mut Vec<i32>) -> i32 {
    if tag.shape == TAG_ICON {
        return build_icon_tag(out, tag, nodes);
    }
    if tag.shape == TAG_BARS {
        return build_bars_tag(out, tag, nodes);
    }
    let properties = properties::current();
    let original_poster = tag.shape == TAG_ORIGINAL_POSTER;
    let plain = tag.shape == TAG_TEXT;
    let action = field(&tag.action_id);
    let text = field(&tag.text);
    let sheen = tag.sheen != 0 && tag.gradient_count >= 2 && !plain;
    let pill = tag_id();
    let pill_properties = if action.is_empty() { 6 } else { 9 } + u16::from(sheen);
    out.create(pill, b"view", pill_properties);
    out.prop_string(properties.align, b"center");
    if tag.gradient_count >= 2 && !plain {
        let count = tag.gradient_count.min(3) as usize;
        out.prop_gradient(properties.background_gradient, 90.0, &tag.gradient[..count]);
    } else {
        out.prop_long(properties.background, if plain { 0 } else { i64::from(tag.background) });
    }
    out.prop_string(properties.direction, b"row");
    out.prop_number(properties.height, if original_poster { 16.0 } else { 18.0 });
    let inset = if plain {
        0.0
    } else if original_poster {
        5.0
    } else {
        4.0
    };
    out.prop_quad(properties.padding, [inset, 0.0, inset, 0.0]);
    out.prop_number(properties.radius, if original_poster { 8.0 } else { 4.0 });
    if sheen {
        out.prop_bool(properties.clip, true);
    }
    if !action.is_empty() {
        out.prop_string(properties.accessibility_id, action);
        out.prop_string(properties.accessibility_label, text);
        out.prop_events(properties.on, b"press");
    }
    let label = tag_id();
    out.create(label, b"text", if original_poster { 8 } else { 7 });
    out.prop_long(properties.color, i64::from(tag.foreground));
    out.prop_number(properties.font_size, if original_poster { 10.0 } else { 12.0 });
    out.prop_int(
        properties.font_weight,
        if original_poster {
            700
        } else if plain {
            500
        } else {
            600
        },
    );
    out.prop_number(properties.line_height, if original_poster { 13.0 } else { 16.0 });
    out.prop_int(properties.max_lines, 1);
    out.prop_string(properties.text, text);
    out.prop_bool(properties.noto_fallback, true);
    if original_poster {
        out.prop_string(properties.text_transform, b"uppercase");
    }
    nodes.push(pill);
    nodes.push(label);
    if sheen {
        let font_size = if original_poster { 10.0 } else { 12.0 };
        let band = build_sheen(out, nodes);
        out.put_children(pill, &[label, band]);
        super::tween::wire_tween_sweep(band, estimated_width(text, font_size, f64::from(inset)), SHEEN_WIDTH);
    } else {
        out.put_children(pill, &[label]);
    }
    pill
}

const SHEEN_WIDTH: f64 = 18.0;
const SHEEN_STOPS: [u32; 3] = [0x00FF_FFFF, 0x66FF_FFFF, 0x00FF_FFFF];
const GLYPH_WIDTH_RATIO: f64 = 0.62;

fn estimated_width(text: &[u8], font_size: f64, inset: f64) -> f64 {
    let glyphs = String::from_utf8_lossy(text).chars().count() as f64;
    glyphs * font_size * GLYPH_WIDTH_RATIO + inset * 2.0
}

fn build_sheen(out: &mut Out, nodes: &mut Vec<i32>) -> i32 {
    let properties = properties::current();
    let band = tag_id();
    out.create(band, b"view", 5);
    out.prop_bool(properties.absolute, true);
    out.prop_number(properties.width, SHEEN_WIDTH);
    out.prop_string(properties.height, b"fill");
    out.prop_gradient(properties.background_gradient, 90.0, &SHEEN_STOPS);
    out.prop_number(properties.translate_x, -SHEEN_WIDTH);
    nodes.push(band);
    band
}

#[unsafe(export_name = "wireBuildTag")]
pub unsafe extern "C" fn wire_build_tag(out: *mut Out, tag: *const AstralTag, slot: *mut Decorated) -> i32 {
    let (Some(out), Some(tag), Some(slot)) = (unsafe { out.as_mut() }, unsafe { tag.as_ref() }, unsafe { slot.as_mut() }) else {
        return 0;
    };
    let mut nodes = Vec::new();
    let root = build_tag(out, tag, &mut nodes);
    for node in nodes {
        let index = slot.count as usize;
        if index < slot.tags.len() {
            slot.tags[index] = node;
            slot.count += 1;
        }
    }
    root
}

fn tag_signature(tags: &[AstralTag]) -> u64 {
    let bytes = unsafe { core::slice::from_raw_parts(tags.as_ptr().cast::<u8>(), core::mem::size_of_val(tags)) };
    let hash = bytes.iter().fold(1_469_598_103_934_665_603u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
    });
    hash ^ tags.len() as u64
}

fn decorate_author(decorator: AstralDecorator, message: u64) -> Option<([AstralTag; MAX_TAGS], usize)> {
    let fallbacks = crate::lua::host::hooks::busy_fallbacks();
    let context = AstralDecorationContext {
        prefix: c"message.author:".as_ptr(),
        message_id: message,
        user_id: author_of(message),
        channel_id: current_channel(),
    };
    let mut tags = [AstralTag::zeroed(); MAX_TAGS];
    let count = unsafe { decorator(&context, tags.as_mut_ptr(), MAX_TAGS) };
    STAT_AUTHORS.fetch_add(1, Ordering::Relaxed);
    if context.user_id == 0 {
        note_unauthored(message);
    } else {
        STAT_WITH_USER.fetch_add(1, Ordering::Relaxed);
    }
    if context.channel_id != 0 {
        STAT_WITH_CHANNEL.fetch_add(1, Ordering::Relaxed);
    }
    if count != 0 {
        STAT_TAGGED.fetch_add(1, Ordering::Relaxed);
    }
    if crate::lua::host::hooks::busy_fallbacks() != fallbacks {
        return None;
    }
    Some((tags, count.min(MAX_TAGS)))
}

fn put_tagged_children(out: &mut Out, parent: i32, children: &[i32], slot: &Tags) {
    let children: Vec<i32> = children
        .iter()
        .copied()
        .filter(|child| slot.absorbed == 0 || *child != slot.absorbed)
        .collect();
    let children = children.as_slice();
    let timestamp = with_tracked(|tracked| children.iter().position(|node| kind_of(tracked, *node) == TRACK_TIMESTAMP));
    let insert_at = timestamp.unwrap_or(children.len());
    let trailing_at = timestamp.map_or(children.len(), |position| position + 1);
    let mut merged = Vec::with_capacity(children.len() + slot.roots.len() + slot.trailing.len());
    for position in 0..=children.len() {
        if merged.len() >= MERGED_CHILDREN {
            break;
        }
        if position == insert_at {
            merged.extend_from_slice(&slot.roots);
        }
        if position == trailing_at {
            merged.extend_from_slice(&slot.trailing);
        }
        if let Some(node) = children.get(position) {
            merged.push(*node);
        }
    }
    out.put_children(parent, &merged);
}

fn write_tags(out: &mut Out, parent: i32, children: &[i32], tags: &[AstralTag], absorbed: i32, slot: &mut Tags) {
    remove_tags(out, slot);
    slot.signature = tag_signature(tags);
    slot.absorbed = absorbed;
    for tag in tags {
        let root = build_tag(out, tag, &mut slot.nodes);
        if root == 0 {
            continue;
        }
        if tag.shape == TAG_TEXT || tag.trailing != 0 {
            slot.trailing.push(root);
        } else {
            slot.roots.push(root);
        }
    }
    put_tagged_children(out, parent, children, slot);
}

fn decorated_slot(decorated: &mut HashMap<i32, Tags>, parent: i32) -> Option<&mut Tags> {
    if !decorated.contains_key(&parent) && decorated.len() >= MAX_DECORATED {
        return None;
    }
    Some(decorated.entry(parent).or_default())
}

fn author_in(children: &[i32]) -> Option<u64> {
    with_tracked(|tracked| {
        children
            .iter()
            .find_map(|node| tracked.get(node).filter(|slot| slot.kind == TRACK_AUTHOR).map(|slot| slot.value))
    })
}

fn defer_author_tags(batch: &Batch, out: &mut Out, changed: &mut c_int, parent: i32, children: &[i32], message: u64) {
    with_decorated(|decorated| {
        let Some(slot) = decorated_slot(decorated, parent) else { return };
        if slot.message == message {
            if !(slot.roots.is_empty() && slot.trailing.is_empty()) {
                put_original_once(out, batch.bytes, changed);
                put_tagged_children(out, parent, children, slot);
            }
            return;
        }
        slot.message = message;
        slot.signature = tag_signature(&[]);
        if !slot.nodes.is_empty() {
            put_original_once(out, batch.bytes, changed);
            remove_tags(out, slot);
            out.put_children(parent, children);
        }
    });
}

fn decorate_tags(batch: &Batch, decorator: AstralDecorator, out: &mut Out, changed: &mut c_int) {
    let mut handled = Vec::new();
    for span in batch.spans {
        if span.op != Op::SetChildren || span.child_count == 0 || span.child_count as usize > MAX_TAGGED_CHILDREN {
            continue;
        }
        let children = batch.children(span, MAX_TAGGED_CHILDREN);
        let Some(message) = author_in(&children) else { continue };
        handled.push(span.id);
        apply_author_tags(batch, decorator, out, changed, span.id, &children, message);
    }
    for (parent, message) in recycled_authors(batch, &handled) {
        let children = discord_children(parent);
        if children.is_empty() || children.len() > MAX_TAGGED_CHILDREN {
            continue;
        }
        apply_author_tags(batch, decorator, out, changed, parent, &children, message);
    }
}

fn recycled_authors(batch: &Batch, handled: &[i32]) -> Vec<(i32, u64)> {
    let accessibility = properties::current().accessibility_id;
    let mut recycled = Vec::new();
    for span in batch.spans.iter().filter(|span| span.op == Op::Update) {
        let Some(message) = find_string(batch.bytes, span, accessibility).and_then(|text| prefixed(text, b"message.author:")) else {
            continue;
        };
        let parent = super::children::wire_discord_parent(span.id);
        if parent == 0 || handled.contains(&parent) {
            continue;
        }
        let stale = with_decorated(|decorated| decorated.get(&parent).is_some_and(|slot| slot.message != message));
        if stale {
            recycled.push((parent, message));
        }
    }
    recycled
}

fn without_moved_times(parent: i32, children: &[i32]) -> Vec<i32> {
    let moved: Vec<i32> = with_backgrounds(|backgrounds| {
        backgrounds
            .rows
            .values()
            .filter(|state| state.time_parent == parent && state.timestamp != 0 && state.time_shown != TimePlacement::Header)
            .map(|state| state.timestamp)
            .collect()
    });
    children.iter().copied().filter(|child| !moved.contains(child)).collect()
}

fn apply_author_tags(
    batch: &Batch,
    decorator: AstralDecorator,
    out: &mut Out,
    changed: &mut c_int,
    parent: i32,
    children: &[i32],
    message: u64,
) {
    let children = &without_moved_times(parent, children);
    let Some((tags, count)) = decorate_author(decorator, message) else {
        defer_author_tags(batch, out, changed, parent, children, message);
        return;
    };
    let mut tags = tags;
    let absorbed = absorb_badge(children, &mut tags[..count]);
    let tags = &tags[..count];
    with_decorated(|decorated| {
        let Some(slot) = decorated_slot(decorated, parent) else { return };
        slot.message = message;
        if tags.is_empty() && slot.nodes.is_empty() {
            slot.signature = tag_signature(&[]);
            return;
        }
        put_original_once(out, batch.bytes, changed);
        if tags.is_empty() {
            remove_tags(out, slot);
            slot.signature = tag_signature(&[]);
            out.put_children(parent, children);
            return;
        }
        if !(slot.roots.is_empty() && slot.trailing.is_empty()) && tag_signature(tags) == slot.signature {
            put_tagged_children(out, parent, children, slot);
            return;
        }
        write_tags(out, parent, children, tags, absorbed, slot);
    });
}

fn batch_of_length<'a>(bytes: *const u8, pointer: *const Span, count: usize, length: usize) -> Batch<'a> {
    let bytes = if bytes.is_null() || length == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(bytes, length) }
    };
    Batch {
        bytes,
        spans: spans_of(pointer, count),
    }
}

fn name_sticker_buttons(batch: &Batch, out: &mut Out, changed: &mut c_int) {
    let accessibility = properties::current().accessibility_id;
    for span in batch
        .spans
        .iter()
        .filter(|span| span.op == Op::SetChildren && span.child_count == 1)
    {
        let only = batch.child(span, 0);
        let Some(sticker) = batch
            .creation(only)
            .and_then(|creation| super::identifiers::sticker_media(batch.bytes, creation))
        else {
            continue;
        };
        let Some(button) = batch.creation(span.id) else { continue };
        if super::identifiers::accessibility_id(batch.bytes, button).is_some() {
            continue;
        }
        put_original_once(out, batch.bytes, changed);
        out.update(span.id, 1);
        let name = format!("{}{sticker}", super::identifiers::STICKER_BUTTON_PREFIX);
        out.prop_string(accessibility, name.as_bytes());
    }
}

#[unsafe(export_name = "wireDecorate")]
pub unsafe extern "C" fn wire_decorate(
    bytes: *const u8,
    pointer: *const Span,
    count: usize,
    out: *mut Out,
    changed: *mut c_int,
    length: usize,
) {
    let (Some(out), Some(changed)) = (unsafe { out.as_mut() }, unsafe { changed.as_mut() }) else {
        return;
    };
    let decorator = DECORATOR.get::<AstralDecorator>();
    if decorator.is_none()
        && BACKGROUND_DECORATOR.get::<AstralMessageBackgroundDecorator>().is_none()
        && wire_patching_active() == 0
        && !TRACKING.load(Ordering::Acquire)
    {
        return;
    }
    let batch = batch_of_length(bytes, pointer, count, length);
    name_sticker_buttons(&batch, out, changed);
    propagate_avatars(&batch);
    message_backgrounds(&batch, out, changed);
    if let Some(decorator) = decorator {
        decorate_tags(&batch, decorator, out, changed);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_refresh_author_tags(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    let Some(decorator) = DECORATOR.get::<AstralDecorator>() else {
        return 0;
    };
    let mut out = Out::batch();
    let mut any = false;
    let slots: Vec<(i32, u64)> = with_decorated(|decorated| {
        decorated
            .iter()
            .filter(|(parent, slot)| **parent != 0 && slot.message != 0)
            .map(|(parent, slot)| (*parent, slot.message))
            .collect()
    });
    for (parent, message) in slots {
        let children = without_moved_times(parent, &discord_children(parent));
        if children.is_empty() || children.len() > MAX_TAGGED_CHILDREN {
            continue;
        }
        let Some((tags, count)) = decorate_author(decorator, message) else {
            continue;
        };
        let mut tags = tags;
        let absorbed = absorb_badge(&children, &mut tags[..count]);
        let tags = &tags[..count];
        with_decorated(|decorated| {
            let Some(slot) = decorated.get_mut(&parent) else { return };
            if tag_signature(tags) == slot.signature {
                return;
            }
            any = true;
            if tags.is_empty() {
                remove_tags(&mut out, slot);
                slot.signature = tag_signature(&[]);
                out.put_children(parent, &children);
                return;
            }
            write_tags(&mut out, parent, &children, tags, absorbed, slot);
        });
    }
    if !any {
        out.discard();
        return 0;
    }
    c_int::from(out.finish(buffer))
}

#[unsafe(export_name = "wireObserveRemovals")]
pub unsafe extern "C" fn wire_observe_removals(
    bytes: *const u8,
    pointer: *const Span,
    count: usize,
    out: *mut Out,
    changed: *mut c_int,
    length: usize,
) {
    let (Some(out), Some(changed)) = (unsafe { out.as_mut() }, unsafe { changed.as_mut() }) else {
        return;
    };
    let batch = batch_of_length(bytes, pointer, count, length);
    for span in batch.spans.iter().filter(|span| span.op == Op::Remove) {
        for position in 0..span.child_count {
            let id = batch.child(span, position);
            with_tracked(|tracked| tracked.remove(&id));
            with_backgrounds(|backgrounds| {
                if let Some(state) = backgrounds.rows.get_mut(&id) {
                    state.active = false;
                    state.has_original = false;
                }
            });
            with_decorated(|decorated| {
                let Some(slot) = decorated.get_mut(&id) else { return };
                if !slot.nodes.is_empty() {
                    put_original_once(out, batch.bytes, changed);
                    remove_tags(out, slot);
                }
                slot.message = 0;
            });
        }
    }
}

#[unsafe(export_name = "wireObserve")]
pub unsafe extern "C" fn wire_observe(bytes: *const u8, pointer: *const Span, count: usize) {
    for span in spans_of(pointer, count) {
        if span.op == Op::Create || span.op == Op::Update {
            observe_properties(super::format::batch_of(bytes, span), span);
        }
        if span.op == Op::Create {
            observe_badge(super::format::batch_of(bytes, span), span);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Batch, Block, FORWARDED_MESSAGE, MEDIA_BLOCK_PADDING, MEDIA_INSET, Row, block_column, create_media_host, detach_media_host,
        drop_forwarded_parts, embedded_media_blocks, forwarded_ancestor, full_width_media, has_block_content, has_media_wrapper_ancestor,
        inset_size, is_content_block, is_embedded_media_block, is_media_block, is_sticker_node, lift_forwarded_blocks, mergeable,
        merged_media_margin, remember_block, remember_block_children, remember_reply, reply_body, span_sets, sticker_bubble_block,
        string_is, wants_media_host, write_column_bubble, write_preview_style,
    };

    #[test]
    fn learning_an_unauthored_rows_author_asks_for_a_refresh() {
        super::take_authors_learned();
        super::remember_author(9_100_000_000_000_001, 42);
        assert!(!super::take_authors_learned());
        super::note_unauthored(9_100_000_000_000_002);
        super::remember_author(9_100_000_000_000_002, 42);
        assert!(super::take_authors_learned());
        super::remember_author(9_100_000_000_000_002, 42);
        assert!(!super::take_authors_learned());
    }

    #[test]
    fn badges_join_the_first_tag_that_asks() {
        let mut tag = super::AstralTag::zeroed();
        for (slot, byte) in tag.text.iter_mut().zip(b"Mod") {
            *slot = *byte as core::ffi::c_char;
        }
        tag.joins_badge = 1;
        let mut tags = [super::AstralTag::zeroed(), tag];
        super::with_badges(|badges| badges.insert(4242, b"OP".to_vec()));
        assert_eq!(super::absorb_badge(&[4241, 4242], &mut tags), 4242);
        assert_eq!(super::field(&tags[1].text), " OP · Mod".trim_start().as_bytes());
        assert_eq!(super::absorb_badge(&[4241], &mut tags), 0);
        let long = [b'x' as core::ffi::c_char; 32];
        assert!(super::joined_text("OPé".as_bytes(), &long).len() <= 31);
    }
    use crate::lua::enums::ReplyPlacement;
    use crate::wire::fast_map::HashMap;
    use crate::wire::format::{MAX_SPANS, Span, wire_scan};
    use crate::wire::out::Out;
    use crate::wire::properties;

    fn sticker_batch(media_container: bool) -> (Vec<u8>, Vec<Span>) {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message-row");
        out.create(2, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message.content:500000000000000001");
        out.create(3, b"view", if media_container { 2 } else { 0 });
        if media_container {
            out.prop_string(properties.width, b"fill");
            out.prop_quad(properties.padding, [0.0, 8.0, 0.0, 0.0]);
        }
        out.create(4, b"image", 1);
        out.prop_string(properties.uri, b"https://media.discordapp.net/stickers/77.webp");
        out.put_children(1, &[2]);
        out.put_children(2, &[3]);
        out.put_children(3, &[4]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        (bytes, spans)
    }

    fn embedded_batch(invite: bool, wrapped: bool) -> (Vec<u8>, Vec<Span>, HashMap<i32, i32>) {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message-row");
        out.create(2, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message.content:500000000000000001");
        out.create(3, b"view", if wrapped { 2 } else { 1 });
        out.prop_string(properties.width, b"fill");
        if wrapped {
            out.prop_quad(properties.padding, [0.0, 8.0, 0.0, 0.0]);
        }
        let mut links = HashMap::from_iter([(2, 1), (3, 1)]);
        if invite {
            out.create(4, b"view", 1);
            out.prop_string(properties.width, b"fill");
            out.create(5, b"image", 1);
            out.prop_string(properties.uri, b"https://cdn.discordapp.com/icons/1/2.png");
            out.create(6, b"view", 2);
            out.prop_string(properties.role, b"button");
            out.prop_events(properties.on, b"press");
            out.put_children(3, &[4]);
            out.put_children(4, &[5, 6]);
            links.extend([(4, 3), (5, 4), (6, 4)]);
        } else if wrapped {
            out.create(4, b"view", 1);
            out.prop_string(properties.width, b"fill");
            out.create(5, b"player", 1);
            out.prop_string(properties.uri, b"https://cdn.discordapp.com/attachments/1/2/video.mp4");
            out.put_children(3, &[4]);
            out.put_children(4, &[5]);
            links.extend([(4, 3), (5, 4)]);
        } else {
            out.create(4, b"player", 1);
            out.prop_string(properties.uri, b"https://cdn.discordapp.com/attachments/1/2/video.mp4");
            out.put_children(3, &[4]);
            links.insert(4, 3);
        }
        out.put_children(1, &[2, 3]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        (bytes, spans, links)
    }

    fn nested_column_batch() -> (Vec<u8>, Vec<Span>, HashMap<i32, i32>) {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 2);
        out.prop_string(properties.accessibility_id, b"message-row");
        out.prop_string(properties.direction, b"row");
        out.create(2, b"view", 0);
        out.create(3, b"view", 3);
        out.prop_string(properties.direction, b"column");
        out.prop_string(properties.width, b"fill");
        out.prop_number(properties.flex, 1.0);
        out.create(4, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message.content:500000000000000001");
        out.create(5, b"view", 2);
        out.prop_string(properties.width, b"fill");
        out.prop_quad(properties.padding, [0.0, 8.0, 0.0, 0.0]);
        out.create(6, b"player", 0);
        out.put_children(1, &[2, 3]);
        out.put_children(3, &[4, 5]);
        out.put_children(5, &[6]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        (bytes, spans, HashMap::from_iter([(2, 1), (3, 1), (4, 3), (5, 3), (6, 5)]))
    }

    #[test]
    fn reply_preview_without_fill_leaves_the_following_bubble_update_valid() {
        for reply_width_fill in [false, true] {
            let state = Row {
                reply: 93,
                reply_width_fill,
                ..Row::default()
            };
            let mut out = Out::batch();
            super::write_preview_style(&mut out, &state, super::ReplyPlacement::Inside, 0xFF00_0000);
            super::write_background_update(&mut out, 84, 0xFF00_0000, 16.0);
            let mut spans = vec![Span::default(); MAX_SPANS];
            let mut count = 0;
            assert_eq!(unsafe { wire_scan(out.bytes, out.length, spans.as_mut_ptr(), &mut count) }, 0);
            assert_eq!(count, 2);
            assert_eq!((spans[0].id, spans[1].id), (93, 84));
            out.discard();
        }
    }

    #[test]
    fn full_width_media_shrinks_by_both_insets() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 0);
        out.create(2, b"view", 2);
        out.prop_number(properties.width, 309.0);
        out.prop_number(properties.height, 206.0);
        out.create(3, b"image", 2);
        out.prop_number(properties.width, 309.0);
        out.prop_number(properties.height, 206.0);
        out.create(4, b"view", 2);
        out.prop_number(properties.width, 64.0);
        out.prop_number(properties.height, 64.0);
        out.put_children(1, &[2]);
        out.put_children(2, &[3, 4]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let sized = full_width_media(&batch, 1);
        assert_eq!(sized.iter().map(|node| node.id).collect::<Vec<_>>(), vec![2, 3]);
        let (width, height) = inset_size(&sized[0]);
        assert_eq!(width, 309.0 - f64::from(MEDIA_INSET) * 2.0);
        assert!((height - 206.0 * width / 309.0).abs() < 1e-9);
    }

    #[test]
    fn round_outer_keeps_the_side_away_from_the_avatar_round() {
        let mut row = Row {
            corners: super::CORNER_TOP_LEFT,
            ..Row::default()
        };
        assert_eq!(super::shown_corners(&row), super::CORNER_TOP_LEFT);
        row.surface.round_outer = 1;
        assert_eq!(
            super::shown_corners(&row),
            super::CORNER_TOP_LEFT | super::CORNER_TOP_RIGHT | super::CORNER_BOTTOM_RIGHT
        );
    }

    #[test]
    fn media_corner_modes_pick_the_bubble_radius() {
        let block = Block {
            media: true,
            sized: vec![super::SizedNode {
                id: 1,
                width: 100.0,
                height: 100.0,
                radius: Some(6.0),
            }],
            ..Block::default()
        };
        let mut surface = super::BubbleSurface::default();
        assert_eq!(super::media_block_radius(&block, 16.0, &surface), 16.0);
        surface.media_corners = super::MEDIA_CORNERS_CONCENTRIC;
        assert_eq!(super::media_block_radius(&block, 16.0, &surface), 6.0 + f64::from(MEDIA_INSET));
        surface.media_corners = super::MEDIA_CORNERS_FLUSH;
        assert_eq!(super::media_block_radius(&block, 16.0, &surface), 6.0);
    }

    #[test]
    fn spacing_settings_set_the_gaps_inside_and_after_a_group() {
        let mut row = Row {
            bubble: true,
            applied_padding: [14.0, 10.0, 14.0, 10.0],
            ..Row::default()
        };
        assert_eq!(super::wanted_group_gap(&row), Some(super::GROUP_GAP));
        row.surface.group_spacing = 2.0;
        assert_eq!(super::wanted_group_gap(&row), Some(2.0));
        row.group_end = true;
        assert_eq!(super::wanted_group_gap(&row), None);
        row.surface.group_gap = 12.0;
        assert_eq!(super::wanted_group_gap(&row), Some(12.0));
        row.surface.roomy = 1;
        assert_eq!(super::wanted_inner_padding(&row), Some([0.0, 5.0, 0.0, 17.0]));
    }

    #[test]
    fn merged_media_margins_leave_space_inside_the_bubble() {
        let block = Block {
            padding: MEDIA_BLOCK_PADDING,
            margin: [1.0, 2.0, 3.0, 4.0],
            ..Block::default()
        };

        assert_eq!(
            merged_media_margin(&block),
            [1.0 + MEDIA_INSET, 10.0, 3.0 + MEDIA_INSET, 4.0 + MEDIA_INSET]
        );
    }

    #[test]
    fn sticker_media_finds_its_own_bubble_block() {
        let (bytes, spans) = sticker_batch(false);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let links = HashMap::from_iter([(2, 1), (3, 2), (4, 3)]);
        assert!(is_sticker_node(&batch, spans.iter().find(|span| span.id == 4).unwrap()));
        assert_eq!(sticker_bubble_block(&batch, &links, 4), Some(2));
    }

    #[test]
    fn lottie_stickers_are_found_by_their_source() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"lottie", 1);
        out.prop_string(properties.src, b"https://media.discordapp.net/stickers/749054660769218631.json");
        out.create(2, b"lottie", 1);
        out.prop_string(properties.src, b"https://example.com/animation.json");
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        assert!(is_sticker_node(&batch, spans.iter().find(|span| span.id == 1).unwrap()));
        assert!(!is_sticker_node(&batch, spans.iter().find(|span| span.id == 2).unwrap()));
    }

    #[test]
    fn unwrapped_stickers_keep_their_bubble_on_the_media_node() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message-row");
        out.create(2, b"view", 0);
        out.create(3, b"image", 1);
        out.prop_string(properties.uri, b"https://media.discordapp.net/stickers/77.webp");
        out.put_children(1, &[2]);
        out.put_children(2, &[3]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let links = HashMap::from_iter([(2, 1), (3, 2)]);

        assert_eq!(sticker_bubble_block(&batch, &links, 3), Some(3));
    }

    #[test]
    fn restructured_columns_drop_blocks_discord_detached() {
        let mut batch = Out::batch();
        batch.put_children(3, &[4, 5]);
        let bytes = unsafe { core::slice::from_raw_parts(batch.bytes, batch.length) }.to_vec();
        batch.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let row = Row {
            id: 1,
            column: 3,
            name_shown: true,
            shown_blocks: 2,
            blocks: vec![
                Block {
                    id: 2,
                    parent: 3,
                    ..Block::default()
                },
                Block {
                    id: 4,
                    parent: 3,
                    media: true,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        let mut backgrounds = super::Backgrounds {
            rows: HashMap::from_iter([(1, row)]),
            ..super::Backgrounds::default()
        };

        let mut out = Out::default();
        let mut changed = 0;
        super::prune_detached_blocks(&batch, &mut backgrounds, &mut out, &mut changed);
        out.discard();

        let state = &backgrounds.rows[&1];
        assert_eq!(state.blocks.iter().map(|block| block.id).collect::<Vec<_>>(), vec![4]);
        assert!(!state.name_shown);
        assert_eq!(state.shown_blocks, 1);
    }

    #[test]
    fn recycled_content_views_drop_their_bubble_but_keep_discords_layout() {
        let properties = properties::current();
        let mut update = Out::batch();
        update.update(2, 2);
        update.prop_unset(properties.accessibility_id);
        update.prop_quad(properties.padding, [0.0, 0.0, 0.0, 4.0]);
        let bytes = unsafe { core::slice::from_raw_parts(update.bytes, update.length) }.to_vec();
        update.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let row = Row {
            id: 1,
            bubble: true,
            blocks: vec![
                Block { id: 2, ..Block::default() },
                Block {
                    id: 4,
                    media: true,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        let mut backgrounds = super::Backgrounds {
            rows: HashMap::from_iter([(1, row)]),
            ..super::Backgrounds::default()
        };
        let mut out = Out::default();
        let mut changed = 0;

        super::forget_untagged_blocks(&batch, &mut backgrounds, &mut out, &mut changed);

        assert_eq!(changed, 1);
        let blocks: Vec<i32> = backgrounds.rows[&1].blocks.iter().map(|block| block.id).collect();
        assert_eq!(blocks, vec![4]);
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut output_spans = vec![Span::default(); MAX_SPANS];
        let mut output_count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), output_spans.as_mut_ptr(), &mut output_count) },
            0
        );
        let cleared = output_spans[..output_count]
            .iter()
            .rev()
            .find(|span| span.op == crate::wire::tag::Op::Update && span.id == 2)
            .expect("block update");
        assert!(super::has_property(&output, cleared, properties.background));
        assert!(!super::has_property(&output, cleared, properties.padding));
    }

    #[test]
    fn removed_rows_reset_their_bubble_column_before_reuse() {
        let mut removal = Out::batch();
        removal.remove(&[1]);
        let bytes = unsafe { core::slice::from_raw_parts(removal.bytes, removal.length) }.to_vec();
        removal.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let row = Row {
            id: 1,
            original_color: 0xFF11_2233,
            original_radius: 16.0,
            bubble: true,
            merged: true,
            column: 3,
            column_flex: Some(1.0),
            column_fill: Some(false),
            blocks: vec![
                Block { id: 2, ..Block::default() },
                Block {
                    id: 4,
                    media: true,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        let mut backgrounds = super::Backgrounds {
            rows: HashMap::from_iter([(1, row)]),
            ..super::Backgrounds::default()
        };
        let mut out = Out::default();
        let mut changed = 0;

        super::forget_removed_rows(&batch, &mut backgrounds, &mut out, &mut changed);

        assert_eq!(changed, 1);
        assert!(!backgrounds.rows.contains_key(&1));
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) };
        let mut output_spans = vec![Span::default(); MAX_SPANS];
        let mut output_count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), output_spans.as_mut_ptr(), &mut output_count) },
            0
        );
        assert!(output_spans[..output_count].iter().any(|span| span.op == 2 && span.id == 3));
        out.discard();
    }

    #[test]
    fn sticker_media_uses_the_existing_media_bubble_block() {
        let (bytes, spans) = sticker_batch(true);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let links = HashMap::from_iter([(2, 1), (3, 2), (4, 3)]);
        assert_eq!(sticker_bubble_block(&batch, &links, 4), None);
    }

    #[test]
    fn forwarded_messages_bubble_as_one_block() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(1, b"view", 1);
        out.prop_string(properties.accessibility_id, b"message-row");
        out.create(2, b"view", 1);
        out.prop_string(properties.accessibility_id, FORWARDED_MESSAGE);
        out.create(3, b"view", 0);
        out.create(4, b"image", 1);
        out.prop_string(properties.uri, b"https://media.discordapp.net/stickers/77.webp");
        out.put_children(1, &[2]);
        out.put_children(2, &[3]);
        out.put_children(3, &[4]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        spans.truncate(count);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let links = HashMap::from_iter([(2, 1), (3, 2), (4, 3)]);
        let forward = spans.iter().find(|span| span.id == 2).unwrap();
        assert!(is_content_block(&batch, forward));
        assert_eq!(forwarded_ancestor(&batch, &links, 4), Some(2));
        let mut stickers = vec![4];
        drop_forwarded_parts(&batch, &links, &mut stickers);
        assert!(stickers.is_empty());
        let mut contents = vec![2];
        drop_forwarded_parts(&batch, &links, &mut contents);
        assert_eq!(contents, [2]);
        lift_forwarded_blocks(&batch, &links, &mut contents);
        assert_eq!(contents, [2]);
    }

    #[test]
    fn video_players_are_bubbled_when_the_usual_media_wrapper_is_missing() {
        let (bytes, spans, links) = embedded_batch(false, false);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let video = spans.iter().find(|span| span.id == 3).unwrap();
        assert!(is_embedded_media_block(&batch, video));
        assert_eq!(embedded_media_blocks(&batch, &links), [3]);
    }

    #[test]
    fn intrinsic_media_children_still_count_as_bubble_content() {
        let (bytes, spans, _) = embedded_batch(false, false);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let mut video = Block {
            id: 3,
            media: true,
            ..Block::default()
        };
        remember_block_children(&batch, &mut video);
        assert!(video.children.is_empty());
        assert!(has_block_content(&Row {
            blocks: vec![video],
            ..Row::default()
        }));
    }

    #[test]
    fn invite_cards_with_a_thumbnail_and_button_are_bubbled() {
        let (bytes, spans, links) = embedded_batch(true, false);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let invite = spans.iter().find(|span| span.id == 3).unwrap();
        assert!(is_embedded_media_block(&batch, invite));
        assert_eq!(embedded_media_blocks(&batch, &links), [4]);
    }

    #[test]
    fn embedded_video_keeps_its_discord_media_wrapper() {
        let (bytes, spans, links) = embedded_batch(false, true);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let wrapper = spans.iter().find(|span| span.id == 3).unwrap();
        let embedded = spans.iter().find(|span| span.id == 4).unwrap();
        assert!(is_media_block(&batch, wrapper));
        assert!(is_embedded_media_block(&batch, embedded));
        assert!(has_media_wrapper_ancestor(&batch, &links, 4));
        assert!(embedded_media_blocks(&batch, &links).is_empty());
    }

    #[test]
    fn merges_media_and_text_only_when_they_share_a_parent() {
        let shared_parent = Row {
            column: 3,
            column_fill: Some(false),
            blocks: vec![
                Block {
                    id: 1,
                    parent: 3,
                    media: true,
                    ..Block::default()
                },
                Block {
                    id: 2,
                    parent: 3,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        assert!(mergeable(&shared_parent, true, shared_parent.header == 0));

        let split_parents = Row {
            column: 3,
            column_fill: Some(false),
            blocks: vec![
                Block {
                    id: 1,
                    parent: 4,
                    media: true,
                    ..Block::default()
                },
                Block {
                    id: 2,
                    parent: 3,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        assert!(!mergeable(&split_parents, true, split_parents.header == 0));

        let full_width_parent = Row {
            column_fill: Some(true),
            ..shared_parent
        };
        assert!(mergeable(&full_width_parent, true, full_width_parent.header == 0));
    }

    #[test]
    fn merges_body_blocks_when_the_author_header_moves_inside() {
        let state = Row {
            header: 10,
            column: 3,
            name_shown: true,
            blocks: vec![
                Block {
                    id: 1,
                    parent: 3,
                    media: true,
                    ..Block::default()
                },
                Block {
                    id: 2,
                    parent: 3,
                    ..Block::default()
                },
            ],
            ..Row::default()
        };
        assert!(mergeable(&state, true, state.header == 0 || state.name_shown));
        assert!(!mergeable(
            &Row {
                name_shown: false,
                ..state
            },
            true,
            false
        ));
    }

    #[test]
    fn reply_quote_and_avatar_do_not_replace_the_message_column() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(101, b"view", 0);
        out.create(102, b"view", 1);
        out.prop_string(properties.direction, b"column");
        out.create(103, b"view", 0);
        out.create(104, b"view", 0);
        out.create(105, b"view", 0);
        out.create(106, b"view", 0);
        out.create(107, b"view", 0);
        out.create(108, b"view", 0);
        out.create(109, b"player", 0);
        out.put_children(101, &[102]);
        out.put_children(102, &[103, 104]);
        out.put_children(104, &[105, 106]);
        out.put_children(106, &[107, 108]);
        out.put_children(108, &[109]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans[..count],
        };
        let links = HashMap::from_iter([
            (102, 101),
            (103, 102),
            (104, 102),
            (105, 104),
            (106, 104),
            (107, 106),
            (108, 106),
            (109, 108),
        ]);
        let mut row = Row { id: 101, ..Row::default() };

        remember_block(&batch, &links, &mut row, 107, false);
        remember_block(&batch, &links, &mut row, 104, true);
        remember_block(&batch, &links, &mut row, 108, true);
        assert_eq!(row.column, 106);
        assert_eq!(
            row.blocks.iter().map(|block| (block.id, block.parent)).collect::<Vec<_>>(),
            [(107, 106), (108, 106)]
        );
    }

    #[test]
    fn media_only_rows_host_the_name_inside_the_column() {
        let mut row = Row {
            id: 1,
            column: 3,
            header: 4,
            column_children: vec![4, 5],
            blocks: vec![Block {
                id: 5,
                media: true,
                parent: 3,
                ..Block::default()
            }],
            ..Row::default()
        };
        assert!(wants_media_host(&row, true, true));
        assert!(!wants_media_host(&row, false, true));
        let mut out = Out::batch();
        create_media_host(&mut out, &mut row);
        out.discard();
        let host = row.media_host;
        assert!(host != 0 && row.blocks.iter().any(|block| block.id == host && !block.media && block.parent == 3));
        assert!(wants_media_host(&row, true, true));
        assert_eq!(detach_media_host(&mut row), host);
        assert_eq!((row.media_host, row.blocks.len()), (0, 1));
    }

    #[test]
    fn highlighted_rows_find_the_reply_under_their_highlight_bar() {
        let properties = properties::current();
        let mut out = Out::batch();
        out.create(201, b"view", 0);
        out.create(202, b"stack", 0);
        out.create(203, b"view", 1);
        out.prop_string(properties.direction, b"column");
        out.create(204, b"view", 1);
        out.prop_string(properties.direction, b"row");
        out.create(205, b"view", 0);
        out.create(206, b"view", 1);
        out.prop_string(properties.direction, b"column");
        out.create(207, b"view", 1);
        out.prop_string(properties.direction, b"column");
        out.create(208, b"view", 0);
        out.create(209, b"stack", 0);
        out.create(210, b"stack", 0);
        out.create(211, b"view", 1);
        out.prop_string(properties.direction, b"row");
        out.put_children(201, &[202]);
        out.put_children(202, &[203]);
        out.put_children(203, &[204]);
        out.put_children(204, &[205, 206]);
        out.put_children(206, &[207, 211]);
        out.put_children(207, &[208]);
        out.put_children(208, &[209, 210]);
        let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(unsafe { wire_scan(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count) }, 0);
        let batch = Batch {
            bytes: &bytes,
            spans: &spans[..count],
        };
        assert_eq!(reply_body(&batch, 201), 206);
        let mut row = Row { id: 201, ..Row::default() };
        remember_reply(&batch, &mut row, 201);
        assert_eq!((row.reply, row.reply_bar), (210, 208));
    }

    #[test]
    fn nested_media_merges_into_the_wrapping_message_column() {
        let (bytes, spans, links) = nested_column_batch();
        let batch = Batch {
            bytes: &bytes,
            spans: &spans,
        };
        let mut row = Row { id: 1, ..Row::default() };
        assert_eq!(block_column(&links, &row, 4), 3);
        remember_block(&batch, &links, &mut row, 4, false);
        remember_block(&batch, &links, &mut row, 5, true);
        assert_eq!(row.column, 3);
        assert!(row.column_fill.unwrap());
        assert!(mergeable(&row, true, row.header == 0));

        let mut out = Out::batch();
        write_column_bubble(&mut out, &row, true, 0xFF11_2233, 16.0);
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut output_spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), output_spans.as_mut_ptr(), &mut count) },
            0
        );
        let column = output_spans[..count].iter().find(|span| span.id == 3).unwrap();
        assert!(span_sets(&output, column, properties::current().width));
        assert!(!string_is(&output, column, properties::current().width, b"fill"));

        let mut out = Out::batch();
        write_column_bubble(&mut out, &row, false, 0xFF11_2233, 16.0);
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut output_spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), output_spans.as_mut_ptr(), &mut count) },
            0
        );
        let column = output_spans[..count].iter().find(|span| span.id == 3).unwrap();
        assert!(string_is(&output, column, properties::current().width, b"fill"));
    }

    #[test]
    fn reply_bubble_preview_wraps_and_restores_its_original_width() {
        let state = Row {
            reply: 77,
            reply_width_fill: true,
            ..Row::default()
        };
        let mut out = Out::batch();
        write_preview_style(&mut out, &state, ReplyPlacement::Bubble, 0xFF11_2233);
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), spans.as_mut_ptr(), &mut count) },
            0
        );
        let preview = spans[..count].iter().find(|span| span.id == 77).unwrap();
        assert!(span_sets(&output, preview, properties::current().width));
        assert!(!string_is(&output, preview, properties::current().width, b"fill"));

        let mut out = Out::batch();
        write_preview_style(&mut out, &state, ReplyPlacement::Above, 0xFF11_2233);
        let output = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
        out.discard();
        let mut spans = vec![Span::default(); MAX_SPANS];
        let mut count = 0;
        assert_eq!(
            unsafe { wire_scan(output.as_ptr(), output.len(), spans.as_mut_ptr(), &mut count) },
            0
        );
        let preview = spans[..count].iter().find(|span| span.id == 77).unwrap();
        assert!(string_is(&output, preview, properties::current().width, b"fill"));
    }
}
