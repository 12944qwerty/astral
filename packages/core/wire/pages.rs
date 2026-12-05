use super::tag::{Op, Tag};
use core::ffi::{CStr, c_char, c_int};
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::clone::{Change, Edit, clone_creation};
use super::format::{
    Span, batch_of, child, find_string, spans_of, type_is, wire_child_list, wire_creation, wire_first_of_type, wire_parent_of,
};
use super::out::{AstralWireBuffer, Out};
use super::properties::{self, AstralWireProperties};

const LOGO_ICON: &[u8] = b"res://astral_logo";
const TITLE_DEPTH: c_int = 4;
const SETTINGS_ANCESTOR_LIMIT: usize = 8;
const ANCHOR: &[u8] = b"settings.row.account";
const SETTINGS_ROW_PREFIX: &[u8] = b"settings.row.";
const ASTRAL_ROW_PREFIX: &[u8] = b"settings.row.astral";
const MAX_CATEGORY_NODES: usize = 128;
const MAX_CATEGORY_ROWS: usize = 8;
const CATEGORY_TEXT: usize = 96;
const FIRST_ASTRAL_ID: i32 = 0x7a00_0000;
const FIRST_PAGE_ID: i32 = 0x7a00_0100;
const PAGE_ID_STRIDE: i32 = 0x40000;
const MAX_NAVIGATOR_CHILDREN: usize = 64;
const MAX_PAGE_NODES: usize = 8192;
const MAX_NAVIGATORS: usize = 32;
const MAX_PAGES: usize = 4;
const MAX_CHILDREN: usize = 4096;
static ANIMATED_SWITCH: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);
const SWITCH_ON: u32 = 0xFF58_65F2;
const SWITCH_OFF: i32 = 0x1F00_0000;
const THUMB: u32 = 0xFFFF_FFFF;
const LOCKED_OPACITY: f64 = 0.5;
const SWITCH_BORDER: i32 = 530_028_447;

pub fn animate_switch(key: &[u8]) {
    *ANIMATED_SWITCH.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(key.to_vec());
}

fn take_animated_switch(key: &[u8]) -> bool {
    let mut animated = ANIMATED_SWITCH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if animated.as_deref() != Some(key) {
        return false;
    }
    *animated = None;
    true
}

const PACK_ICON_PREFIX: &[u8] = b"res://ic_";

fn generational(uri: &[u8]) -> Vec<u8> {
    let generation = crate::app::state::IMAGE_GENERATION.load(core::sync::atomic::Ordering::Acquire);
    let pack_shown = crate::app::state::PACK_ICONS_SHOWN.load(core::sync::atomic::Ordering::Acquire);
    if !pack_shown || generation == 0 || !uri.starts_with(PACK_ICON_PREFIX) || uri.contains(&b'#') {
        return uri.to_vec();
    }
    [uri, format!("#{generation}").as_bytes()].concat()
}

fn switch_offset(on: bool) -> f64 {
    if on { 28.0 } else { 0.0 }
}

fn switch_look(on: bool) -> (f64, u32) {
    (switch_offset(on), if on { SWITCH_ON } else { SWITCH_OFF as u32 })
}
const SLIDER_ACTIVE: u32 = 0xFF58_65F2;
const SLIDER_INACTIVE: u32 = 0xFF4E_5058;
const CHIP_GAP: f64 = 8.0;
const TRANSLUCENT_FILL: u32 = 0x1FFF_FFFF;
const DESTRUCTIVE_FILL: u32 = 0xFFDA_373C;
const SUBTLE_BORDER: u32 = 0x1F97_979F;
const CRITICAL_TEXT: u32 = 0xFFF2_3F43;

const ROW_LINK: c_int = 0;
const ROW_SWITCH: c_int = 1;
const ROW_INFO: c_int = 2;
const ROW_SWITCH_LINK: c_int = 3;
const ROW_SELECTED: c_int = 4;
const ROW_NUMBER: c_int = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Root,
    Phone,
    Column,
    Container,
    Spacer,
    Hairline,
    Scroll,
    List,
    HeaderBar,
    HeaderLeft,
    HeaderLeftInner,
    HeaderLeftPad,
    Back,
    BackStack,
    BackStackInner,
    BackIcon,
    TitleWrap,
    TitleInner,
    Title,
    Group,
    GroupHeader,
    Card,
    Row,
    RowContent,
    RowIcon,
    RowTitle,
    RowTrailing,
    RowChevron,
    Separator,
    SeparatorLine,
}

const ROLE_COUNT: usize = Role::SeparatorLine as usize + 1;

#[repr(C)]
pub struct AstralRowSpec {
    pub key: *const c_char,
    pub title: *const c_char,
    pub subtitle: *const c_char,
    pub detail: *const c_char,
    pub icon: *const c_char,
    pub kind: c_int,
    pub on: c_int,
    pub steps: i32,
    pub position: i32,
    pub button_key: *const c_char,
    pub button_title: *const c_char,
    pub button_destructive: c_int,
}

#[repr(C)]
pub struct AstralSectionSpec {
    pub title: *const c_char,
    pub rows: *const AstralRowSpec,
    pub count: usize,
}

#[repr(C)]
pub struct AstralChipSpec {
    pub key: *const c_char,
    pub title: *const c_char,
    pub selected: c_int,
}

#[repr(C)]
pub struct AstralToolbarSpec {
    pub chips: *const AstralChipSpec,
    pub chip_count: usize,
    pub button_key: *const c_char,
    pub button_icon: *const c_char,
}

#[repr(C)]
pub struct AstralCardSpec {
    pub key: *const c_char,
    pub title: *const c_char,
    pub authors: *const c_char,
    pub description: *const c_char,
    pub version: *const c_char,
    pub icon: *const c_char,
    pub error: *const c_char,
    pub avatars: [*const c_char; 3],
    pub avatar_count: usize,
    pub has_settings: c_int,
    pub on: c_int,
    pub failed: c_int,
    pub action: *const c_char,
    pub action_primary: c_int,
    pub locked: c_int,
    pub group: *const c_char,
}

#[repr(C)]
pub struct AstralPageSpec {
    pub title: *const c_char,
    pub sections: *const AstralSectionSpec,
    pub count: usize,
    pub toolbar: *const AstralToolbarSpec,
    pub cards: *const AstralCardSpec,
    pub card_count: usize,
}

fn text(pointer: *const c_char) -> Option<Vec<u8>> {
    (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec())
}

fn text_or_empty(pointer: *const c_char) -> Vec<u8> {
    text(pointer).unwrap_or_default()
}

fn list<'a, T>(pointer: *const T, count: usize) -> &'a [T] {
    if pointer.is_null() || count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(pointer, count) }
    }
}

#[derive(Debug)]
struct Row {
    key: Vec<u8>,
    title: Vec<u8>,
    subtitle: Vec<u8>,
    detail: Vec<u8>,
    icon: Option<Vec<u8>>,
    kind: c_int,
    on: bool,
    steps: i32,
    position: i32,
    button: Option<RowButton>,
}

#[derive(Debug)]
struct RowButton {
    key: Vec<u8>,
    title: Vec<u8>,
    destructive: bool,
}

#[derive(Debug)]
struct Section {
    title: Vec<u8>,
    rows: Vec<Row>,
}

#[derive(Debug)]
struct Chip {
    key: Vec<u8>,
    title: Vec<u8>,
    selected: bool,
}

#[derive(Debug)]
struct Toolbar {
    chips: Vec<Chip>,
    button: Option<(Vec<u8>, Vec<u8>)>,
}

#[derive(Debug)]
struct Card {
    key: Vec<u8>,
    title: Vec<u8>,
    authors: Vec<u8>,
    description: Vec<u8>,
    version: Vec<u8>,
    icon: Option<Vec<u8>>,
    error: Vec<u8>,
    avatars: Vec<Vec<u8>>,
    has_settings: bool,
    action: Option<Vec<u8>>,
    action_primary: bool,
    on: bool,
    failed: bool,
    locked: bool,
    group: Vec<u8>,
}

struct PageSpec {
    title: Vec<u8>,
    sections: Vec<Section>,
    toolbar: Option<Toolbar>,
    cards: Vec<Card>,
}

fn row_of(spec: &AstralRowSpec) -> Row {
    Row {
        key: text_or_empty(spec.key),
        title: text_or_empty(spec.title),
        subtitle: text_or_empty(spec.subtitle),
        detail: text_or_empty(spec.detail),
        icon: text(spec.icon),
        kind: spec.kind,
        on: spec.on != 0,
        steps: spec.steps,
        position: spec.position,
        button: text(spec.button_key).zip(text(spec.button_title)).map(|(key, title)| RowButton {
            key,
            title,
            destructive: spec.button_destructive != 0,
        }),
    }
}

fn page_of(spec: &AstralPageSpec) -> PageSpec {
    let toolbar = unsafe { spec.toolbar.as_ref() }.map(|toolbar| Toolbar {
        chips: list(toolbar.chips, toolbar.chip_count)
            .iter()
            .map(|chip| Chip {
                key: text_or_empty(chip.key),
                title: text_or_empty(chip.title),
                selected: chip.selected != 0,
            })
            .collect(),
        button: text(toolbar.button_key).map(|key| (key, text_or_empty(toolbar.button_icon))),
    });
    PageSpec {
        title: text_or_empty(spec.title),
        sections: list(spec.sections, spec.count)
            .iter()
            .map(|section| Section {
                title: text_or_empty(section.title),
                rows: list(section.rows, section.count).iter().map(row_of).collect(),
            })
            .collect(),
        toolbar,
        cards: list(spec.cards, spec.card_count)
            .iter()
            .map(|card| Card {
                key: text_or_empty(card.key),
                title: text_or_empty(card.title),
                authors: text_or_empty(card.authors),
                description: text_or_empty(card.description),
                version: text_or_empty(card.version),
                icon: text(card.icon),
                error: text_or_empty(card.error),
                avatars: card.avatars[..card.avatar_count.min(3)]
                    .iter()
                    .map(|avatar| text_or_empty(*avatar))
                    .collect(),
                has_settings: card.has_settings != 0,
                action: text(card.action),
                action_primary: card.action_primary != 0,
                on: card.on != 0,
                failed: card.failed != 0,
                locked: card.locked != 0,
                group: text_or_empty(card.group),
            })
            .collect(),
    }
}

#[derive(Clone, Default)]
struct Navigator {
    id: i32,
    children: Vec<i32>,
    index: i32,
}

#[derive(Default)]
struct Page {
    ids: Vec<i32>,
    first_id: i32,
    next_id: i32,
    list: i32,
    content_start: usize,
    content_end: usize,
    previous_children: Vec<i32>,
    previous_index: i32,
    built: Vec<BuiltSection>,
    reusable: Vec<BuiltSection>,
}

struct BuiltSection {
    signature: String,
    root: i32,
    ids: Vec<i32>,
}

struct CategoryRow {
    key: Vec<u8>,
    title: Vec<u8>,
    icon: Vec<u8>,
}

struct State {
    category_list: i32,
    category_ids: Vec<i32>,
    category_active: bool,
    category_title: Vec<u8>,
    category_rows: Vec<CategoryRow>,
    templates: Vec<Option<Vec<u8>>>,
    templates_ready: bool,
    header_has_pad: bool,
    title_has_inner: bool,
    template_failure: String,
    navigators: Vec<Navigator>,
    settings_navigator: i32,
    pages: Vec<Page>,
}

impl State {
    fn new() -> Self {
        State {
            category_list: 0,
            category_ids: Vec::new(),
            category_active: false,
            category_title: b"astral".to_vec(),
            category_rows: Vec::new(),
            templates: vec![None; ROLE_COUNT],
            templates_ready: false,
            header_has_pad: false,
            title_has_inner: false,
            template_failure: "no settings batch seen".into(),
            navigators: Vec::new(),
            settings_navigator: 0,
            pages: Vec::new(),
        }
    }

    fn navigator(&mut self, id: i32) -> Option<&mut Navigator> {
        self.navigators.iter_mut().find(|navigator| navigator.id == id)
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static TEMPLATE_SOURCE: AtomicUsize = AtomicUsize::new(0);
static STATUS: Mutex<Option<CString>> = Mutex::new(None);

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> Option<T> {
    let mut state = STATE.lock().ok()?;
    Some(work(state.get_or_insert_with(State::new)))
}

fn clipped(value: Vec<u8>) -> Vec<u8> {
    value.into_iter().take(CATEGORY_TEXT - 1).collect()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_set_category(title: *const c_char, rows: *const AstralRowSpec, count: usize) {
    let title = clipped(text_or_empty(title));
    let rows: Vec<CategoryRow> = list(rows, count.min(MAX_CATEGORY_ROWS))
        .iter()
        .map(|row| CategoryRow {
            key: clipped(text_or_empty(row.key)),
            title: clipped(text_or_empty(row.title)),
            icon: clipped(text_or_empty(row.icon)),
        })
        .collect();
    with_state(|state| {
        state.category_title = title;
        state.category_rows = rows;
    });
}

#[unsafe(export_name = "wireSetTemplateSource")]
pub extern "C" fn wire_set_template_source(raw: *const u8) {
    TEMPLATE_SOURCE.store(raw as usize, Ordering::Relaxed);
}

struct Batch<'a> {
    bytes: *const u8,
    spans: &'a [Span],
}

impl Batch<'_> {
    fn parent(&self, id: i32) -> i32 {
        if id == 0 {
            0
        } else {
            unsafe { wire_parent_of(self.bytes, self.spans.as_ptr(), self.spans.len(), id) }
        }
    }

    fn children(&self, id: i32) -> Vec<i32> {
        let Some(list) = (id != 0)
            .then(|| unsafe { wire_child_list(self.bytes, self.spans.as_ptr(), self.spans.len(), id).as_ref() })
            .flatten()
        else {
            return Vec::new();
        };
        let data = batch_of(self.bytes, list);
        (0..list.child_count).map(|position| child(data, list, position)).collect()
    }

    fn child_at(&self, id: i32, position: usize) -> i32 {
        self.children(id).get(position).copied().unwrap_or(0)
    }

    fn creation(&self, id: i32) -> Option<&Span> {
        (id != 0)
            .then(|| unsafe { wire_creation(self.spans.as_ptr(), self.spans.len(), id).as_ref() })
            .flatten()
    }

    fn first_text(&self, id: i32) -> i32 {
        unsafe { wire_first_of_type(self.bytes, self.spans.as_ptr(), self.spans.len(), id, c"text".as_ptr(), TITLE_DEPTH) }
    }
}

fn put_children(out: &mut Out, parent: i32, children: &[i32]) {
    out.put_children(parent, children);
}

fn put_removal(out: &mut Out, ids: &[i32]) {
    out.put_op(Op::Remove);
    out.put32(ids.len() as u32);
    for id in ids {
        out.put(&id.to_le_bytes());
    }
}

fn put_list_with_astral(out: &mut Out, state: &State, batch: &Batch, list: i32) {
    let first = state.category_ids.first().copied().unwrap_or(0);
    let mut children = Vec::new();
    for id in batch.children(list) {
        if children.len() >= MAX_CHILDREN - 1 {
            break;
        }
        if id == first {
            continue;
        }
        children.push(id);
        if children.len() == 1 {
            children.push(first);
        }
    }
    put_children(out, list, &children);
}

fn corner(property: u16, rounded: bool) -> Change {
    if rounded {
        Change::number(property, 12.0)
    } else {
        Change::drop(property)
    }
}

fn category_node(out: &mut Out, state: &mut State, batch: &Batch, source: i32, changes: &[Change]) -> i32 {
    let Some(span) = batch.creation(source).filter(|_| state.category_ids.len() < MAX_CATEGORY_NODES) else {
        out.failed = 1;
        return 0;
    };
    let id = FIRST_ASTRAL_ID + state.category_ids.len() as i32;
    state.category_ids.push(id);
    clone_creation(out, batch_of(batch.bytes, span), span, id, changes);
    id
}

fn category_row(
    out: &mut Out,
    state: &mut State,
    batch: &Batch,
    source: &[i32; 6],
    index: usize,
    properties: &AstralWireProperties,
) -> i32 {
    let row = &state.category_rows[index];
    let identifier = if row.key.is_empty() {
        b"settings.row.astral".to_vec()
    } else {
        [b"settings.row.astral.".as_slice(), &row.key].concat()
    };
    let (title, icon) = (row.title.clone(), row.icon.clone());
    let (first, last) = (index == 0, index + 1 == state.category_rows.len());
    let row_changes = [
        Change::text(properties.accessibility_id, &identifier),
        Change::text(properties.accessibility_label, &title),
        corner(properties.radius_bottom_left, last),
        corner(properties.radius_bottom_right, last),
        corner(properties.radius_top_left, first),
        corner(properties.radius_top_right, first),
    ];
    let row_id = category_node(out, state, batch, source[0], &row_changes);
    let content = category_node(out, state, batch, source[1], &[]);
    let mut icon_changes = vec![Change::text(properties.uri, &generational(&icon))];
    if icon == LOGO_ICON {
        icon_changes.push(Change::drop(properties.tint));
    }
    let icon_id = category_node(out, state, batch, source[2], &icon_changes);
    let title_id = category_node(
        out,
        state,
        batch,
        source[3],
        &[Change::text(properties.text, &title), Change::number(properties.flex, 1.0)],
    );
    let trailing = category_node(out, state, batch, source[4], &[]);
    let chevron = category_node(out, state, batch, source[5], &[]);
    put_children(out, row_id, &[content]);
    put_children(out, content, &[icon_id, title_id, trailing]);
    put_children(out, trailing, &[chevron]);
    row_id
}

fn create_category(out: &mut Out, state: &mut State, batch: &Batch, row: i32) -> bool {
    if state.category_rows.is_empty() {
        state.template_failure = "settings category has no configured rows".into();
        return false;
    }
    let properties = properties::current();
    let card = batch.parent(row);
    let group = batch.parent(card);
    let list = batch.parent(group);
    let group_children = batch.children(group);
    let card_children = batch.children(card);
    let row_children = batch.children(row);
    if list == 0 || group_children.len() < 2 || row_children.is_empty() || card_children.is_empty() {
        return false;
    }
    let header = group_children[0];
    let content = row_children[0];
    let content_children = batch.children(content);
    if content_children.len() < 3 {
        return false;
    }
    let trailing = content_children[2];
    let Some(chevron) = batch.children(trailing).first().copied() else {
        return false;
    };
    let source = [
        row,
        content,
        content_children[0],
        batch.first_text(content_children[1]),
        trailing,
        chevron,
    ];
    let separator = card_children.get(1).copied().unwrap_or(0);
    let separator_line = batch.child_at(separator, 0);
    if state.category_rows.len() > 1 && (separator == 0 || separator_line == 0) {
        return false;
    }
    state.category_ids.clear();
    let title = state.category_title.clone();
    let new_group = category_node(out, state, batch, group, &[]);
    let new_header = category_node(out, state, batch, header, &[Change::text(properties.text, &title)]);
    let new_card = category_node(out, state, batch, card, &[]);
    let mut children = Vec::new();
    for index in 0..state.category_rows.len() {
        if index > 0 {
            let new_separator = category_node(out, state, batch, separator, &[]);
            let new_line = category_node(out, state, batch, separator_line, &[]);
            put_children(out, new_separator, &[new_line]);
            children.push(new_separator);
        }
        children.push(category_row(out, state, batch, &source, index, &properties));
    }
    if out.failed != 0 {
        return false;
    }
    put_children(out, new_group, &[new_header, new_card]);
    put_children(out, new_card, &children);
    state.category_list = list;
    state.category_active = true;
    put_list_with_astral(out, state, batch, list);
    true
}

fn is_settings_row_identifier(identifier: &[u8]) -> bool {
    let Some(suffix) = identifier.strip_prefix(SETTINGS_ROW_PREFIX) else {
        return false;
    };
    !suffix.is_empty() && !identifier.starts_with(ASTRAL_ROW_PREFIX)
}

fn settings_category_anchors(batch: &Batch<'_>, accessibility: u16) -> Vec<i32> {
    let candidate = |span: &&Span| {
        span.op == Op::Create && find_string(batch_of(batch.bytes, span), span, accessibility).is_some_and(is_settings_row_identifier)
    };
    let mut anchors: Vec<_> = batch.spans.iter().filter(candidate).collect();
    anchors.sort_by_key(|span| find_string(batch_of(batch.bytes, span), span, accessibility) != Some(ANCHOR));
    anchors.into_iter().map(|span| span.id).collect()
}

fn store_template(state: &mut State, batch: &Batch, role: Role, id: i32) -> bool {
    let Some(span) = batch.creation(id) else { return false };
    let source = TEMPLATE_SOURCE.load(Ordering::Relaxed) as *const u8;
    let bytes = if source.is_null() { batch.bytes } else { source };
    let data = batch_of(bytes, span);
    state.templates[role as usize] = Some(data[span.start..span.end].to_vec());
    true
}

fn capture_templates(state: &mut State, batch: &Batch, row: i32) {
    let mut ids = [0i32; ROLE_COUNT];
    let set = |ids: &mut [i32; ROLE_COUNT], role: Role, id: i32| ids[role as usize] = id;
    let get = |ids: &[i32; ROLE_COUNT], role: Role| ids[role as usize];
    set(&mut ids, Role::Row, row);
    for (role, from) in [
        (Role::Card, Role::Row),
        (Role::Group, Role::Card),
        (Role::List, Role::Group),
        (Role::Scroll, Role::List),
        (Role::Container, Role::Scroll),
        (Role::Column, Role::Container),
        (Role::Phone, Role::Column),
        (Role::Root, Role::Phone),
    ] {
        let parent = batch.parent(get(&ids, from));
        set(&mut ids, role, parent);
    }
    let container = get(&ids, Role::Container);
    set(&mut ids, Role::Spacer, batch.child_at(container, 0));
    set(&mut ids, Role::Hairline, batch.child_at(container, 1));
    if batch.child_at(container, 2) != get(&ids, Role::Scroll) || get(&ids, Role::Scroll) == 0 {
        state.template_failure = if get(&ids, Role::Scroll) != 0 {
            "the scroll view is not the container's third child"
        } else {
            "the row's ancestors do not reach a scroll view"
        }
        .into();
        return;
    }
    let first = |ids: &[i32; ROLE_COUNT], role: Role| batch.child_at(ids[role as usize], 0);
    set(&mut ids, Role::HeaderBar, batch.child_at(container, 3));
    let value = first(&ids, Role::HeaderBar);
    set(&mut ids, Role::HeaderLeft, value);
    let value = first(&ids, Role::HeaderLeft);
    set(&mut ids, Role::HeaderLeftInner, value);
    let value = first(&ids, Role::HeaderLeftInner);
    set(&mut ids, Role::HeaderLeftPad, value);
    let value = first(&ids, Role::HeaderLeftPad);
    set(&mut ids, Role::Back, value);
    let value = first(&ids, Role::Back);
    set(&mut ids, Role::BackStack, value);
    let value = first(&ids, Role::BackStack);
    set(&mut ids, Role::BackStackInner, value);
    let value = first(&ids, Role::BackStackInner);
    set(&mut ids, Role::BackIcon, value);
    let has_pad = get(&ids, Role::BackIcon) != 0;
    if !has_pad {
        let value = get(&ids, Role::HeaderLeftPad);
        set(&mut ids, Role::Back, value);
        set(&mut ids, Role::HeaderLeftPad, 0);
        let value = first(&ids, Role::Back);
        set(&mut ids, Role::BackStack, value);
        let value = first(&ids, Role::BackStack);
        set(&mut ids, Role::BackStackInner, value);
        let value = first(&ids, Role::BackStackInner);
        set(&mut ids, Role::BackIcon, value);
    }
    let value = batch.child_at(get(&ids, Role::HeaderBar), 1);
    set(&mut ids, Role::TitleWrap, value);
    let value = first(&ids, Role::TitleWrap);
    set(&mut ids, Role::TitleInner, value);
    let value = first(&ids, Role::TitleInner);
    set(&mut ids, Role::Title, value);
    let has_inner = get(&ids, Role::Title) != 0;
    if !has_inner {
        let value = get(&ids, Role::TitleInner);
        set(&mut ids, Role::Title, value);
        set(&mut ids, Role::TitleInner, 0);
    }
    let value = first(&ids, Role::Group);
    set(&mut ids, Role::GroupHeader, value);
    let value = batch.child_at(get(&ids, Role::Card), 1);
    set(&mut ids, Role::Separator, value);
    let value = first(&ids, Role::Separator);
    set(&mut ids, Role::SeparatorLine, value);
    set(&mut ids, Role::RowContent, batch.child_at(row, 0));
    let value = first(&ids, Role::RowContent);
    set(&mut ids, Role::RowIcon, value);
    let value = batch.first_text(batch.child_at(get(&ids, Role::RowContent), 1));
    set(&mut ids, Role::RowTitle, value);
    let value = batch.child_at(get(&ids, Role::RowContent), 2);
    set(&mut ids, Role::RowTrailing, value);
    let value = first(&ids, Role::RowTrailing);
    set(&mut ids, Role::RowChevron, value);
    let mut ancestor = get(&ids, Role::Root);
    let mut navigator = None;
    for _ in 0..SETTINGS_ANCESTOR_LIMIT {
        let parent = batch.parent(ancestor);
        ancestor = if parent == 0 {
            super::children::wire_discord_parent(ancestor)
        } else {
            parent
        };
        if ancestor == 0 {
            break;
        }
        if state.navigators.iter().any(|navigator| navigator.id == ancestor) {
            navigator = Some(ancestor);
            break;
        }
    }
    let Some(navigator) = navigator else {
        state.template_failure = "the settings root has no known navigator ancestor".into();
        return;
    };
    for (index, id) in ids.iter().enumerate() {
        if (index == Role::HeaderLeftPad as usize && !has_pad) || (index == Role::TitleInner as usize && !has_inner) {
            continue;
        }
        let role = ROLES[index];
        if !store_template(state, batch, role, *id) {
            state.template_failure = format!("settings template role {index} was missing");
            return;
        }
    }
    state.template_failure.clear();
    state.settings_navigator = navigator;
    state.header_has_pad = has_pad;
    state.title_has_inner = has_inner;
    state.templates_ready = true;
}

const ROLES: [Role; ROLE_COUNT] = [
    Role::Root,
    Role::Phone,
    Role::Column,
    Role::Container,
    Role::Spacer,
    Role::Hairline,
    Role::Scroll,
    Role::List,
    Role::HeaderBar,
    Role::HeaderLeft,
    Role::HeaderLeftInner,
    Role::HeaderLeftPad,
    Role::Back,
    Role::BackStack,
    Role::BackStackInner,
    Role::BackIcon,
    Role::TitleWrap,
    Role::TitleInner,
    Role::Title,
    Role::Group,
    Role::GroupHeader,
    Role::Card,
    Role::Row,
    Role::RowContent,
    Role::RowIcon,
    Role::RowTitle,
    Role::RowTrailing,
    Role::RowChevron,
    Role::Separator,
    Role::SeparatorLine,
];

fn integer_property(bytes: &[u8], span: &Span, wanted: u16) -> Option<i32> {
    let mut cursor = super::cursor::Cursor::new(bytes, span.start + 5);
    let count = cursor.read16();
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property == wanted && tag == Tag::Int {
            return Some(cursor.read32() as i32);
        }
        cursor.skip_value(tag, 0);
    }
    None
}

fn remove_all_pages(out: &mut Out, state: &mut State) {
    while let Some(page) = state.pages.pop() {
        put_removal(out, &page.ids);
    }
}

fn removed_in(batch: &Batch) -> std::collections::HashSet<i32> {
    let mut removed: std::collections::HashSet<i32> = super::children::removed_descendants().into_iter().collect();
    for span in batch.spans.iter().filter(|span| span.op == Op::Remove) {
        let data = batch_of(batch.bytes, span);
        removed.extend((0..span.child_count).map(|position| child(data, span, position)));
    }
    removed
}

fn forget_removed_navigators(state: &mut State, batch: &Batch) {
    let removed = removed_in(batch);
    if removed.is_empty() {
        return;
    }
    state.navigators.retain(|navigator| !removed.contains(&navigator.id));
    if removed.contains(&state.settings_navigator) {
        state.settings_navigator = 0;
        state.templates_ready = false;
        state.pages.clear();
    }
}

fn track_navigators(state: &mut State, batch: &Batch, out: &mut Out, changed: &mut c_int, original: &[u8]) {
    let index_key = properties::current().index;
    let mut restored_settings_stack = false;
    forget_removed_navigators(state, batch);
    for span in batch.spans {
        let data = batch_of(batch.bytes, span);
        if span.op == Op::Create
            && type_is(data, span, b"navigator")
            && state.navigator(span.id).is_none()
            && state.navigators.len() < MAX_NAVIGATORS
        {
            state.navigators.push(Navigator {
                id: span.id,
                ..Navigator::default()
            });
        }
        if span.op != Op::Update && span.op != Op::SetChildren {
            continue;
        }
        let settings = state.settings_navigator;
        if span.op == Op::SetChildren && span.child_count as usize <= MAX_NAVIGATOR_CHILDREN {
            let children: Vec<_> = (0..span.child_count).map(|position| child(data, span, position)).collect();
            if span.id == settings
                && let Some(base) = state.pages.first()
            {
                let unchanged = children == base.previous_children
                    && batch
                        .spans
                        .iter()
                        .filter(|update| update.id == settings && update.op == Op::Update)
                        .all(|update| {
                            integer_property(batch_of(batch.bytes, update), update, index_key)
                                .is_none_or(|index| index == base.previous_index)
                        });
                if *changed == 0 {
                    out.put(original);
                }
                *changed = 1;
                if unchanged && let Some(navigator) = state.navigator(settings) {
                    put_children(out, settings, &navigator.children);
                    put_index(out, settings, navigator.children.len() as i32 - 1);
                    restored_settings_stack = true;
                    continue;
                }
                restored_settings_stack = false;
                remove_all_pages(out, state);
            }
            if let Some(navigator) = state.navigator(span.id) {
                navigator.children = children;
            }
        }
        if span.op == Op::Update
            && !(restored_settings_stack && span.id == settings)
            && let Some(value) = integer_property(data, span, index_key)
            && let Some(navigator) = state.navigator(span.id)
        {
            navigator.index = value;
        }
    }
}

#[derive(Clone, Copy)]
struct Style {
    size: f64,
    weight: i32,
    opacity: f64,
    lines: i32,
    grow: bool,
}

const fn style(size: f64, weight: i32, opacity: f64, lines: i32, grow: bool) -> Style {
    Style {
        size,
        weight,
        opacity,
        lines,
        grow,
    }
}

struct Builder<'a> {
    out: Out,
    page: &'a mut Page,
    templates: &'a [Option<Vec<u8>>],
    properties: AstralWireProperties,
}

impl Builder<'_> {
    fn allocate(&mut self) -> i32 {
        if self.page.ids.is_empty() {
            self.page.next_id = self.page.first_id;
        }
        let id = self.page.next_id;
        self.page.next_id += 1;
        if self.page.ids.len() < MAX_PAGE_NODES {
            self.page.ids.push(id);
        }
        id
    }

    fn clone_role(&mut self, role: Role, changes: &[Change]) -> i32 {
        let id = self.allocate();
        match &self.templates[role as usize] {
            Some(template) => {
                let span = Span {
                    op: 1,
                    id: 0,
                    start: 0,
                    end: template.len(),
                    children: 0,
                    child_count: 0,
                };
                clone_creation(&mut self.out, template, &span, id, changes);
            }
            None => self.out.failed = 1,
        }
        id
    }

    fn node(&mut self, kind: &[u8], properties: u16) -> i32 {
        let id = self.allocate();
        self.out.put_op(Op::Create);
        self.out.put(&id.to_le_bytes());
        self.out.put16(kind.len() as u16);
        self.out.put(kind);
        self.out.prop_count(properties);
        id
    }

    fn children(&mut self, parent: i32, children: &[i32]) {
        put_children(&mut self.out, parent, children);
    }

    fn long(&mut self, property: u16, value: u32) {
        self.out.put16(property);
        self.out.put_tag(Tag::Long);
        self.out.put(&i64::from(value).to_le_bytes());
    }

    fn flag(&mut self, property: u16, value: bool) {
        self.out.put16(property);
        self.out.put8(if value { 2 } else { 1 });
    }

    fn events(&mut self, property: u16, event: &[u8]) {
        self.out.put16(property);
        self.out.put_tag(Tag::Array);
        self.out.put32(1);
        self.out.put_tag(Tag::String);
        self.out.put_string(event);
    }

    fn template_color(&self, role: Role, wanted: u16, fallback: u32) -> u32 {
        let Some(template) = &self.templates[role as usize] else {
            return fallback;
        };
        let span = Span {
            op: 1,
            id: 0,
            start: 0,
            end: template.len(),
            children: 0,
            child_count: 0,
        };
        let (mut cursor, count) = super::format::property_cursor(template, &span);
        for _ in 0..count {
            if cursor.failed() {
                break;
            }
            let property = cursor.read16();
            let tag = cursor.read8();
            if property == wanted && (tag == Tag::Int || tag == Tag::Long) {
                return cursor.read32();
            }
            cursor.skip_value(tag, 0);
        }
        fallback
    }

    fn switch(&mut self, key: &[u8], on: bool) -> i32 {
        self.switch_with(key, on, true)
    }

    fn switch_with(&mut self, key: &[u8], on: bool, interactive: bool) -> i32 {
        let properties = self.properties;
        let animated = take_animated_switch(key);
        let shown = on != animated;
        let identifier = [b"astral.switch.".as_slice(), key].concat();
        let track = self.node(b"view", 14);
        self.flag(properties.accessibility_hidden, true);
        self.out.prop_string(properties.accessibility_id, &identifier);
        self.out.prop_string(properties.align, b"stretch");
        if shown {
            self.long(properties.background, SWITCH_ON);
        } else {
            self.out.prop_int(properties.background, SWITCH_OFF);
        }
        self.out.prop_int(properties.border_color, SWITCH_BORDER);
        self.out.prop_number(properties.border_width, 1.0);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_number(properties.height, 28.0);
        if interactive {
            self.events(properties.on, b"press");
        } else {
            self.out.prop_number(properties.opacity, LOCKED_OPACITY);
        }
        self.out.prop_quad(properties.padding, [4.0; 4]);
        self.out.prop_string(properties.press_feedback, b"none");
        self.out.prop_number(properties.radius, 16.0);
        self.out.prop_number(properties.width, 56.0);
        self.flag(properties.exact_hit_area, true);
        let thumb = self.node(b"view", 8);
        self.out.prop_string(properties.align, b"center");
        self.long(properties.background, THUMB);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_number(properties.height, 20.0);
        self.out.prop_string(properties.justify, b"center");
        self.out.prop_number(properties.radius, 9999.0);
        self.out.prop_number(properties.translate_x, switch_offset(shown));
        self.out.prop_number(properties.width, 20.0);
        self.children(track, &[thumb]);
        if animated {
            super::tween::wire_tween_slide(thumb, track, switch_look(shown), switch_look(on));
        }
        track
    }

    fn slider(&mut self, row: &Row) -> i32 {
        let properties = self.properties;
        let steps = if row.steps > 0 { row.steps } else { 1 };
        let identifier = [format!("astral.slider.{steps}.").as_bytes(), &row.key].concat();
        let wrap = self.node(b"view", 3);
        self.out.prop_string(properties.align, b"stretch");
        self.out.prop_quad(properties.padding, [16.0, 0.0, 16.0, 12.0]);
        self.out.prop_string(properties.width, b"fill");
        let slider = self.node(b"slider", 9);
        self.out.prop_string(properties.accessibility_id, &identifier);
        self.out.prop_string(properties.accessibility_label, &row.title);
        self.out.prop_number(properties.height, 40.0);
        self.out.prop_string(properties.width, b"fill");
        self.out.prop_int(properties.value, row.position);
        self.out.prop_int(properties.steps, steps);
        self.long(properties.min_track_tint, SLIDER_ACTIVE);
        self.long(properties.max_track_tint, SLIDER_INACTIVE);
        self.events(properties.on, b"change");
        self.children(wrap, &[slider]);
        wrap
    }

    fn spec_row(&mut self, row: &Row, first: bool, last: bool) -> i32 {
        let properties = self.properties;
        let identifier = [b"astral.row.".as_slice(), &row.key].concat();
        let mut row_changes = vec![
            Change::text(properties.accessibility_id, &identifier),
            Change::text(properties.accessibility_label, &row.title),
            corner(properties.radius_top_left, first),
            corner(properties.radius_top_right, first),
            corner(properties.radius_bottom_left, last),
            corner(properties.radius_bottom_right, last),
        ];
        if row.kind == ROW_INFO || row.kind == ROW_NUMBER {
            row_changes.push(Change::drop(properties.on));
        }
        if row.kind == ROW_SWITCH {
            row_changes.push(Change::drop(properties.on));
            row_changes.push(Change::text(properties.role, b"switch"));
        }
        let row_id = self.clone_role(Role::Row, &row_changes);
        let content = self.clone_role(Role::RowContent, &[]);
        let has_icon = row.icon.as_ref().is_none_or(|icon| !icon.is_empty());
        let icon_source = row.icon.clone().unwrap_or_else(|| b"res://ic_mana_sparkles".to_vec());
        let image_icon = icon_source.starts_with(b"data:") || icon_source == LOGO_ICON;
        let mut icon_changes = vec![Change::text(properties.uri, &generational(&icon_source))];
        if image_icon {
            icon_changes.push(Change::drop(properties.tint));
        }
        let icon = if has_icon {
            self.clone_role(Role::RowIcon, &icon_changes)
        } else {
            0
        };
        let has_subtitle = !row.subtitle.is_empty();
        let mut title = self.clone_role(
            Role::RowTitle,
            &[
                Change::text(properties.text, &row.title),
                if has_subtitle {
                    Change::drop(properties.flex)
                } else {
                    Change::number(properties.flex, 1.0)
                },
            ],
        );
        if has_subtitle {
            let column = self.node(b"view", 4);
            self.out.prop_string(properties.direction, b"column");
            self.out.prop_number(properties.flex, 1.0);
            self.out.prop_number(properties.gap, 2.0);
            self.out.prop_quad(properties.margin, [0.0, 0.0, 8.0, 0.0]);
            let subtitle = self.clone_role(
                Role::RowTitle,
                &[
                    Change::text(properties.text, &row.subtitle),
                    Change::number(properties.font_size, 12.0),
                    Change::number(properties.line_height, 16.0),
                    Change::number(properties.opacity, 0.62),
                    Change {
                        property: properties.max_lines,
                        edit: Edit::Integer(3),
                    },
                    Change::drop(properties.flex),
                ],
            );
            self.children(column, &[title, subtitle]);
            title = column;
        }
        let mut children = if has_icon { vec![icon, title] } else { vec![title] };
        if !row.detail.is_empty() {
            children.push(self.clone_role(
                Role::RowTitle,
                &[
                    Change::text(properties.text, &row.detail),
                    Change::number(properties.font_size, 14.0),
                    Change::number(properties.opacity, 0.62),
                    Change::drop(properties.flex),
                ],
            ));
        }
        if let Some(button) = &row.button {
            let fill = button.destructive.then_some(DESTRUCTIVE_FILL);
            let pill = self.filled_pill(&button.key, &button.title, fill);
            let spaced = self.node(b"view", 1);
            self.out.prop_quad(properties.margin, [8.0, 0.0, 0.0, 0.0]);
            self.children(spaced, &[pill]);
            children.push(spaced);
        }
        match row.kind {
            ROW_LINK => {
                let trailing = self.clone_role(Role::RowTrailing, &[]);
                let chevron = self.clone_role(Role::RowChevron, &[]);
                self.children(trailing, &[chevron]);
                children.push(trailing);
            }
            ROW_SELECTED => {
                let trailing = self.clone_role(Role::RowTrailing, &[]);
                let check = self.clone_role(
                    Role::RowChevron,
                    &[Change::text(properties.uri, &generational(b"res://ic_mana_checkmark_large_bold"))],
                );
                self.children(trailing, &[check]);
                children.push(trailing);
            }
            ROW_SWITCH | ROW_SWITCH_LINK => {
                let trailing = self.node(b"view", 2);
                self.out.prop_string(properties.align, b"stretch");
                self.out.prop_quad(properties.margin, [18.0, 0.0, 0.0, 0.0]);
                let switch = self.switch(&row.key, row.on);
                self.children(trailing, &[switch]);
                children.push(trailing);
            }
            _ => {}
        }
        self.children(content, &children);
        if row.kind == ROW_NUMBER {
            let column = self.node(b"view", 2);
            self.out.prop_string(properties.direction, b"column");
            self.out.prop_number(properties.flex, 1.0);
            let slider = self.slider(row);
            self.children(column, &[content, slider]);
            self.children(row_id, &[column]);
            return row_id;
        }
        self.children(row_id, &[content]);
        row_id
    }

    fn colored_text(&mut self, text: &[u8], style: Style, color: u32) -> i32 {
        let Style {
            size,
            weight,
            opacity,
            lines,
            grow,
        } = style;
        let properties = self.properties;
        let node = self.node(b"text", 6 + u16::from(lines > 0) + u16::from(grow));
        self.out.prop_string(properties.text, text);
        self.long(properties.color, color);
        self.out.prop_number(properties.font_size, size);
        self.out.prop_int(properties.font_weight, weight);
        self.out.prop_number(properties.line_height, size + 4.0);
        self.out.prop_number(properties.opacity, opacity);
        if lines > 0 {
            self.out.prop_int(properties.max_lines, lines);
        }
        if grow {
            self.out.prop_number(properties.flex, 1.0);
        }
        node
    }

    fn text(&mut self, text: &[u8], style: Style) -> i32 {
        let color = self.template_color(Role::RowTitle, self.properties.color, 0xFFFB_FBFB);
        self.colored_text(text, style, color)
    }

    fn icon(&mut self, source: &[u8], size: f64) -> i32 {
        let properties = self.properties;
        self.clone_role(
            Role::RowIcon,
            &[
                Change::text(properties.uri, &generational(source)),
                Change::number(properties.width, size),
                Change::number(properties.height, size),
                Change::drop(properties.margin),
            ],
        )
    }

    fn round_button(&mut self, key: &[u8], icon: &[u8], size: f64) -> i32 {
        let properties = self.properties;
        let identifier = [b"astral.row.".as_slice(), key].concat();
        let button = self.node(b"view", 10);
        self.out.prop_string(properties.accessibility_id, &identifier);
        self.out.prop_string(properties.align, b"center");
        self.out.prop_string(properties.justify, b"center");
        self.long(properties.background, TRANSLUCENT_FILL);
        self.out.prop_number(properties.width, size);
        self.out.prop_number(properties.height, size);
        self.out.prop_number(properties.radius, size / 2.0);
        self.events(properties.on, b"press");
        self.out.prop_string(properties.role, b"button");
        self.out.prop_number(properties.shrink, 0.0);
        let glyph = self.icon(icon, size * 0.55);
        self.children(button, &[glyph]);
        button
    }

    fn pill_button(&mut self, key: &[u8], label: &[u8], primary: bool) -> i32 {
        self.filled_pill(key, label, primary.then_some(SWITCH_ON))
    }

    fn filled_pill(&mut self, key: &[u8], label: &[u8], fill: Option<u32>) -> i32 {
        let properties = self.properties;
        let identifier = [b"astral.row.".as_slice(), key].concat();
        let button = self.node(b"view", 9);
        self.out.prop_string(properties.accessibility_id, &identifier);
        self.out.prop_string(properties.align, b"center");
        self.out.prop_string(properties.justify, b"center");
        self.long(properties.background, fill.unwrap_or(TRANSLUCENT_FILL));
        self.out.prop_quad(properties.padding, [14.0, 7.0, 14.0, 7.0]);
        self.out.prop_number(properties.radius, 16.0);
        self.events(properties.on, b"press");
        self.out.prop_string(properties.role, b"button");
        self.out.prop_number(properties.shrink, 0.0);
        let text = if fill.is_some() {
            self.colored_text(label, style(13.0, 600, 1.0, 1, false), 0xFFFF_FFFF)
        } else {
            self.text(label, style(13.0, 600, 1.0, 1, false))
        };
        self.children(button, &[text]);
        button
    }

    fn chip(&mut self, chip: &Chip) -> i32 {
        let properties = self.properties;
        let identifier = [b"astral.row.".as_slice(), &chip.key].concat();
        let node = self.node(b"view", 9);
        self.out.prop_string(properties.accessibility_id, &identifier);
        self.out.prop_string(properties.align, b"center");
        self.out.prop_string(properties.direction, b"row");
        self.long(properties.background, if chip.selected { SWITCH_ON } else { TRANSLUCENT_FILL });
        self.out.prop_quad(properties.padding, [14.0, 7.0, 14.0, 7.0]);
        self.out.prop_number(properties.radius, 16.0);
        self.events(properties.on, b"press");
        self.out.prop_string(properties.role, b"button");
        self.out.prop_number(properties.shrink, 0.0);
        let label = self.text(&chip.title, style(14.0, 600, 1.0, 1, false));
        self.children(node, &[label]);
        node
    }

    fn toolbar(&mut self, toolbar: &Toolbar) -> i32 {
        let properties = self.properties;
        let chips: Vec<i32> = toolbar.chips.iter().take(8).map(|chip| self.chip(chip)).collect();
        let flow = self.node(b"flow", 4);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_number(properties.flex, 1.0);
        self.out.prop_number(properties.gap, CHIP_GAP);
        self.out.prop_number(properties.shrink, 1.0);
        self.children(flow, &chips);
        let mut children = vec![flow];
        if let Some((key, icon)) = &toolbar.button {
            children.push(self.round_button(key, icon, 36.0));
        }
        let row = self.node(b"view", 5);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_string(properties.align, b"center");
        self.out.prop_number(properties.gap, 8.0);
        self.out.prop_string(properties.width, b"fill");
        self.out.prop_quad(properties.margin, [0.0, 0.0, 0.0, 4.0]);
        self.children(row, &children);
        row
    }

    fn version_tag(&mut self, text: &[u8]) -> i32 {
        let properties = self.properties;
        let tag = self.node(b"view", 4);
        self.long(properties.background, TRANSLUCENT_FILL);
        self.out.prop_quad(properties.padding, [6.0, 2.0, 6.0, 2.0]);
        self.out.prop_number(properties.radius, 6.0);
        self.out.prop_number(properties.shrink, 0.0);
        let label = self.text(text, style(11.0, 600, 0.62, 1, false));
        self.children(tag, &[label]);
        tag
    }

    fn avatar(&mut self, source: &[u8], first: bool) -> i32 {
        let properties = self.properties;
        let avatar = self.node(b"image", 7);
        self.out.prop_string(properties.uri, source);
        self.out.prop_number(properties.width, 24.0);
        self.out.prop_number(properties.height, 24.0);
        self.out.prop_number(properties.radius, 12.0);
        self.out.prop_string(properties.scale, b"fill");
        self.out
            .prop_quad(properties.margin, [if first { 0.0 } else { -6.0 }, 0.0, 0.0, 0.0]);
        self.out.prop_number(properties.shrink, 0.0);
        avatar
    }

    fn authors(&mut self, card: &Card) -> i32 {
        let properties = self.properties;
        let mut children = Vec::new();
        if !card.avatars.is_empty() {
            let avatars: Vec<i32> = card
                .avatars
                .iter()
                .enumerate()
                .map(|(index, avatar)| self.avatar(avatar, index == 0))
                .collect();
            let pile = self.node(b"view", 3);
            self.out.prop_string(properties.direction, b"row");
            self.out.prop_string(properties.align, b"center");
            self.out.prop_number(properties.shrink, 0.0);
            self.children(pile, &avatars);
            children.push(pile);
        }
        children.push(self.text(&card.authors, style(12.0, 500, 0.62, 1, false)));
        let row = self.node(b"view", 3);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_string(properties.align, b"center");
        self.out.prop_number(properties.gap, 6.0);
        self.children(row, &children);
        row
    }

    fn card(&mut self, card: &Card) -> i32 {
        let properties = self.properties;
        let settings_key = [b"settings.".as_slice(), &card.key].concat();
        let overflow_key = [b"more.".as_slice(), &card.key].concat();
        let tile = self.node(b"view", 7);
        self.out.prop_string(properties.align, b"center");
        self.out.prop_string(properties.justify, b"center");
        self.long(properties.background, TRANSLUCENT_FILL);
        self.out.prop_number(properties.width, 40.0);
        self.out.prop_number(properties.height, 40.0);
        self.out.prop_number(properties.radius, 12.0);
        self.out.prop_number(properties.shrink, 0.0);
        let glyph = self.icon(card.icon.as_deref().unwrap_or(b"res://astral_plug"), 22.0);
        self.children(tile, &[glyph]);
        let mut heading_children = vec![self.text(&card.title, style(16.0, 600, 1.0, 1, false))];
        if !card.authors.is_empty() {
            heading_children.push(self.authors(card));
        }
        let heading = self.node(b"view", 4);
        self.out.prop_string(properties.direction, b"column");
        self.out.prop_number(properties.flex, 1.0);
        self.out.prop_number(properties.gap, 2.0);
        self.out.prop_number(properties.min_width, 0.0);
        self.children(heading, &heading_children);
        let mut actions_children = Vec::new();
        if let Some(label) = &card.action {
            actions_children.push(self.pill_button(&card.key, label, card.action_primary));
        } else {
            if card.has_settings {
                actions_children.push(self.round_button(&settings_key, b"res://ic_mana_settings", 32.0));
            }
            actions_children.push(self.round_button(&overflow_key, b"res://ic_mana_more_horizontal", 32.0));
            actions_children.push(self.switch_with(&card.key, card.on, !card.locked));
        }
        let actions = self.node(b"view", 4);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_string(properties.align, b"center");
        self.out.prop_number(properties.gap, 8.0);
        self.out.prop_number(properties.shrink, 0.0);
        self.children(actions, &actions_children);
        let top = self.node(b"view", 4);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_string(properties.align, b"start");
        self.out.prop_number(properties.gap, 12.0);
        self.out.prop_string(properties.width, b"fill");
        self.children(top, &[tile, heading, actions]);
        let mut bottom_children = Vec::new();
        if card.description.is_empty() {
            let spacer = self.node(b"view", 1);
            self.out.prop_number(properties.flex, 1.0);
            bottom_children.push(spacer);
        } else {
            bottom_children.push(self.text(&card.description, style(14.0, 400, 1.0, 0, true)));
        }
        if !card.version.is_empty() {
            bottom_children.push(self.version_tag(&card.version));
        }
        let bottom = self.node(b"view", 3);
        self.out.prop_string(properties.direction, b"row");
        self.out.prop_string(properties.align, b"end");
        self.out.prop_number(properties.gap, 12.0);
        self.children(bottom, &bottom_children);
        let mut card_children = vec![top, bottom];
        if card.failed && !card.error.is_empty() {
            card_children.push(self.colored_text(&card.error, style(12.0, 500, 1.0, 3, false), CRITICAL_TEXT));
        }
        let background = self.template_color(Role::Row, properties.background, 0x1497_979F);
        let node = self.node(b"view", 9);
        self.out.prop_string(properties.direction, b"column");
        self.out.prop_number(properties.gap, 6.0);
        self.out.prop_quad(properties.padding, [16.0; 4]);
        self.long(properties.background, background);
        self.out.prop_number(properties.radius, 16.0);
        self.long(properties.border_color, SUBTLE_BORDER);
        self.out.prop_number(properties.border_width, 1.0);
        self.out.prop_number(properties.opacity, if card.failed { 0.5 } else { 1.0 });
        self.out.prop_string(properties.width, b"fill");
        self.children(node, &card_children);
        node
    }

    fn card_list(&mut self, page: &PageSpec) -> i32 {
        let properties = self.properties;
        let mut children = Vec::new();
        if let Some(toolbar) = &page.toolbar {
            children.push(self.reuse_or_build(format!("{toolbar:?}"), |builder| builder.toolbar(toolbar)));
        }
        let mut group: &[u8] = &[];
        for card in page.cards.iter().take(65 - children.len()) {
            if !card.group.is_empty() && card.group != group {
                group = &card.group;
                children.push(self.clone_role(
                    Role::SeparatorLine,
                    &[
                        Change::text(properties.width, b"fill"),
                        Change::drop(properties.margin),
                        Change::drop(properties.padding),
                    ],
                ));
                children.push(self.clone_role(Role::GroupHeader, &[Change::text(properties.text, group)]));
            }
            children.push(self.reuse_or_build(format!("{card:?}"), |builder| builder.card(card)));
        }
        let list = self.node(b"view", 4);
        self.out.prop_string(properties.direction, b"column");
        self.out.prop_number(properties.gap, 12.0);
        self.out.prop_string(properties.width, b"fill");
        self.out.prop_quad(properties.margin, [0.0, 4.0, 0.0, 8.0]);
        self.children(list, &children);
        list
    }

    fn reuse_or_build(&mut self, signature: String, build: impl FnOnce(&mut Self) -> i32) -> i32 {
        if let Some(index) = self.page.reusable.iter().position(|built| built.signature == signature) {
            let built = self.page.reusable.remove(index);
            let root = built.root;
            self.page.ids.extend_from_slice(&built.ids);
            self.page.built.push(built);
            return root;
        }
        let start = self.page.ids.len();
        let root = build(self);
        let ids = self.page.ids[start..].to_vec();
        self.page.built.push(BuiltSection { signature, root, ids });
        root
    }

    fn sections(&mut self, page: &PageSpec) -> Vec<i32> {
        let mut sections = Vec::new();
        if page.toolbar.is_some() || !page.cards.is_empty() {
            sections.push(self.card_list(page));
        }
        for section in &page.sections {
            if sections.len() >= 16 {
                break;
            }
            sections.push(self.reuse_or_build(format!("{section:?}"), |builder| builder.section(section)));
        }
        sections
    }

    fn section(&mut self, section: &Section) -> i32 {
        let properties = self.properties;
        {
            let group = self.clone_role(Role::Group, &[]);
            let header = self.clone_role(Role::GroupHeader, &[Change::text(properties.text, &section.title)]);
            let card = self.clone_role(Role::Card, &[]);
            let mut card_children = Vec::new();
            for (index, row) in section.rows.iter().enumerate() {
                if card_children.len() >= 62 {
                    break;
                }
                if index > 0 {
                    let separator = self.clone_role(Role::Separator, &[]);
                    let line = self.clone_role(Role::SeparatorLine, &[]);
                    self.children(separator, &[line]);
                    card_children.push(separator);
                }
                card_children.push(self.spec_row(row, index == 0, index + 1 == section.rows.len()));
            }
            self.children(group, &[header, card]);
            self.children(card, &card_children);
            group
        }
    }
}

fn empty_buffer(buffer: *mut AstralWireBuffer) -> Option<&'static mut AstralWireBuffer> {
    let buffer = unsafe { buffer.as_mut() }?;
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    Some(buffer)
}

fn put_index(out: &mut Out, navigator: i32, index: i32) {
    out.update(navigator, 1);
    out.prop_int(properties::current().index, index);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_page_push(spec: *const AstralPageSpec, buffer: *mut AstralWireBuffer) -> c_int {
    let (Some(buffer), Some(spec)) = (empty_buffer(buffer), unsafe { spec.as_ref() }) else {
        return 0;
    };
    let page = page_of(spec);
    with_state(|state| {
        let Some(navigator) = state
            .navigators
            .iter()
            .find(|navigator| navigator.id == state.settings_navigator)
            .cloned()
        else {
            return 0;
        };
        if !state.templates_ready
            || state.pages.len() >= MAX_PAGES
            || navigator.children.is_empty()
            || navigator.children.len() >= MAX_NAVIGATOR_CHILDREN
        {
            return 0;
        }
        let current = properties::current();
        let mut new_page = Page {
            first_id: FIRST_PAGE_ID + state.pages.len() as i32 * PAGE_ID_STRIDE,
            ..Page::default()
        };
        let mut builder = Builder {
            out: Out::batch(),
            page: &mut new_page,
            templates: &state.templates,
            properties: current,
        };
        let root = builder.clone_role(
            Role::Root,
            &[
                Change::drop(current.presentation),
                Change {
                    property: current.full_screen_back,
                    edit: Edit::Flag(true),
                },
                Change {
                    property: current.uikit_push,
                    edit: Edit::Flag(true),
                },
            ],
        );
        let phone = builder.clone_role(Role::Phone, &[]);
        let column = builder.clone_role(Role::Column, &[]);
        let container = builder.clone_role(Role::Container, &[]);
        let spacer = builder.clone_role(Role::Spacer, &[]);
        let hairline = builder.clone_role(Role::Hairline, &[]);
        let scroll = builder.clone_role(Role::Scroll, &[]);
        let list = builder.clone_role(Role::List, &[]);
        let content_start = builder.page.ids.len();
        let sections = builder.sections(&page);
        let content_end = builder.page.ids.len();
        let header_bar = builder.clone_role(Role::HeaderBar, &[]);
        let left = builder.clone_role(Role::HeaderLeft, &[]);
        let left_inner = builder.clone_role(Role::HeaderLeftInner, &[]);
        let left_pad = if state.header_has_pad {
            builder.clone_role(Role::HeaderLeftPad, &[])
        } else {
            0
        };
        let back = builder.clone_role(Role::Back, &[Change::text(current.accessibility_id, b"astral.back")]);
        let back_stack = builder.clone_role(Role::BackStack, &[]);
        let back_stack_inner = builder.clone_role(Role::BackStackInner, &[]);
        let back_icon = builder.clone_role(Role::BackIcon, &[Change::text(current.uri, b"res://ic_mana_arrow_large_left")]);
        let title_wrap = builder.clone_role(Role::TitleWrap, &[]);
        let title_inner = if state.title_has_inner {
            builder.clone_role(Role::TitleInner, &[])
        } else {
            0
        };
        let title = builder.clone_role(
            Role::Title,
            &[
                Change::text(current.accessibility_id, b"settings-astral-title"),
                Change::text(current.text, &page.title),
            ],
        );
        builder.children(root, &[phone]);
        builder.children(phone, &[column]);
        builder.children(column, &[container]);
        builder.children(container, &[spacer, hairline, scroll, header_bar]);
        builder.children(scroll, &[list]);
        builder.children(list, &sections);
        builder.children(header_bar, &[left, title_wrap]);
        builder.children(left, &[left_inner]);
        if left_pad != 0 {
            builder.children(left_inner, &[left_pad]);
            builder.children(left_pad, &[back]);
        } else {
            builder.children(left_inner, &[back]);
        }
        builder.children(back, &[back_stack]);
        builder.children(back_stack, &[back_stack_inner]);
        builder.children(back_stack_inner, &[back_icon]);
        if title_inner != 0 {
            builder.children(title_wrap, &[title_inner]);
            builder.children(title_inner, &[title]);
        } else {
            builder.children(title_wrap, &[title]);
        }
        let mut stack = navigator.children.clone();
        stack.push(root);
        builder.children(navigator.id, &stack);
        put_index(&mut builder.out, navigator.id, navigator.children.len() as i32);
        let out = builder.out;
        if out.failed != 0 || new_page.ids.len() >= MAX_PAGE_NODES {
            out.discard();
            return 0;
        }
        new_page.list = list;
        new_page.content_start = content_start;
        new_page.content_end = content_end;
        new_page.previous_children = navigator.children.clone();
        new_page.previous_index = navigator.index;
        if let Some(live) = state.navigator(navigator.id) {
            live.index = live.children.len() as i32;
            live.children.push(root);
        }
        state.pages.push(new_page);
        c_int::from(out.finish(buffer))
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_page_refresh(spec: *const AstralPageSpec, buffer: *mut AstralWireBuffer) -> c_int {
    let (Some(buffer), Some(spec)) = (empty_buffer(buffer), unsafe { spec.as_ref() }) else {
        return 0;
    };
    let page = page_of(spec);
    with_state(|state| {
        let templates = state.templates.clone();
        let Some(current) = state.pages.last_mut() else { return 0 };
        let previous: Vec<i32> = current.ids[current.content_start..current.content_end].to_vec();
        let saved = current.ids.clone();
        let saved_built = core::mem::take(&mut current.built);
        current.reusable = saved_built
            .iter()
            .map(|built| BuiltSection {
                signature: built.signature.clone(),
                root: built.root,
                ids: built.ids.clone(),
            })
            .collect();
        let highest = saved.iter().copied().max().unwrap_or(0);
        current.ids = saved
            .iter()
            .enumerate()
            .filter(|(index, _)| *index < current.content_start || *index >= current.content_end)
            .map(|(_, id)| *id)
            .collect();
        current.next_id = highest + 1;
        let content_start = current.ids.len();
        let list = current.list;
        let mut builder = Builder {
            out: Out::batch(),
            page: current,
            templates: &templates,
            properties: properties::current(),
        };
        let sections = builder.sections(&page);
        builder.children(list, &sections);
        let kept: super::fast_map::HashSet<i32> = builder.page.ids[content_start..].iter().copied().collect();
        let stale: Vec<i32> = previous.into_iter().filter(|id| !kept.contains(id)).collect();
        put_removal(&mut builder.out, &stale);
        let out = builder.out;
        current.reusable.clear();
        if out.failed != 0 || current.ids.len() >= MAX_PAGE_NODES {
            out.discard();
            current.ids = saved;
            current.built = saved_built;
            return 0;
        }
        current.content_start = content_start;
        current.content_end = current.ids.len();
        c_int::from(out.finish(buffer))
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_page_pop(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = empty_buffer(buffer) else { return 0 };
    with_state(|state| {
        let settings = state.settings_navigator;
        if state.pages.is_empty() || state.navigator(settings).is_none() {
            return 0;
        }
        let page = state.pages.pop().unwrap_or_default();
        let mut out = Out::batch();
        put_index(&mut out, settings, page.previous_index);
        put_children(&mut out, settings, &page.previous_children);
        put_removal(&mut out, &page.ids);
        if out.failed != 0 {
            out.discard();
            state.pages.push(page);
            return 0;
        }
        if let Some(navigator) = state.navigator(settings) {
            navigator.children = page.previous_children.clone();
            navigator.index = page.previous_index;
        }
        c_int::from(out.finish(buffer))
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_page_depth() -> c_int {
    with_state(|state| state.pages.len() as c_int).unwrap_or(0)
}

#[unsafe(export_name = "wireRewritePages")]
pub unsafe extern "C" fn wire_rewrite_pages(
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
    let batch = Batch {
        bytes,
        spans: spans_of(pointer, count),
    };
    let original = unsafe { core::slice::from_raw_parts(bytes, length) };
    let accessibility = properties::current().accessibility_id;
    with_state(|state| {
        track_navigators(state, &batch, out, changed, original);
        if state.category_active {
            let list = state.category_list;
            let removed = batch.spans.iter().any(|span| {
                span.op == Op::Remove && (0..span.child_count).any(|position| child(batch_of(bytes, span), span, position) == list)
            });
            if removed {
                if *changed == 0 {
                    out.put(original);
                }
                let ids = state.category_ids.clone();
                put_removal(out, &ids);
                remove_all_pages(out, state);
                state.category_active = false;
                *changed = 1;
            }
        }
        if state.category_active {
            let list = state.category_list;
            if !unsafe { wire_child_list(bytes, batch.spans.as_ptr(), batch.spans.len(), list) }.is_null() {
                if *changed == 0 {
                    out.put(original);
                }
                put_list_with_astral(out, state, &batch, list);
                *changed = 1;
            }
            return;
        }
        for anchor in settings_category_anchors(&batch, accessibility) {
            let mut category = Out::default();
            if create_category(&mut category, state, &batch, anchor) && category.failed == 0 {
                capture_templates(state, &batch, anchor);
                if *changed == 0 {
                    out.put(original);
                }
                out.put(unsafe { core::slice::from_raw_parts(category.bytes, category.length) });
                *changed = 1;
                category.discard();
                break;
            }
            category.discard();
            state.category_active = false;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_page_template_status() -> *const c_char {
    let status = with_state(|state| {
        if state.templates_ready {
            "ready".to_string()
        } else {
            state.template_failure.clone()
        }
    })
    .unwrap_or_default();
    let Ok(mut stored) = STATUS.lock() else { return core::ptr::null() };
    let text = CString::new(status).unwrap_or_default();
    stored.insert(text).as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_page_navigator_count() -> u32 {
    with_state(|state| state.navigators.len() as u32).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_category_does_not_create_an_unconfigured_fallback() {
        assert!(State::new().category_rows.is_empty());
    }

    #[test]
    fn settings_category_accepts_other_root_rows_but_skips_its_own_row() {
        assert!(is_settings_row_identifier(ANCHOR));
        assert!(is_settings_row_identifier(b"settings.row.profile"));
        assert!(!is_settings_row_identifier(b"settings.row.astral"));
        assert!(!is_settings_row_identifier(b"settings.row.astral.plugins"));
        assert!(!is_settings_row_identifier(b"settings.profile"));
    }
}
