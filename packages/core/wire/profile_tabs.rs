use core::ffi::c_int;
use std::sync::Mutex;

use super::decorate::wire_allocate_node;
use super::format::{
    Span, batch_of, child, find_flag, find_string, property_cursor, type_is, wire_child_list, wire_creation, wire_parent_of,
};
use super::out::{AstralWireBuffer, Out};
use super::properties::{self, AstralWireProperties};
use super::tag::{Op, Tag};

pub const TAB_PREFIX: &str = "astral.profile-tab.";
pub const PAGE_PREFIX: &str = "astral.profile-page.";
const PAGES_IDENTIFIER: &[u8] = b"profile-tab-pages";
const TAB_ROLE: &[u8] = b"tab";
const PROFILE_CAPACITY: usize = 4;
const SEARCH_DEPTH: u32 = 4;
const FALLBACK_SELECTED: i64 = 0xFFFB_FBFB;
const UNSELECTED_ALPHA: i64 = 0xC3;
const UNDERLINE_HEIGHT: f64 = 2.0;

#[derive(Clone)]
pub struct Registered {
    pub identifier: u64,
    pub label: String,
}

#[derive(Clone, Copy)]
struct TextStyle {
    font_size: f64,
    font_weight: f64,
    line_height: f64,
    padding_bottom: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font_size: 14.0,
            font_weight: 600.0,
            line_height: 18.0,
            padding_bottom: 14.0,
        }
    }
}

struct NativeTab {
    tab: i32,
    text: i32,
    label: Vec<u8>,
    color: i64,
    selected: bool,
}

struct OwnTab {
    identifier: u64,
    tab: i32,
    text: i32,
    underline: i32,
    page: i32,
}

struct Profile {
    row: i32,
    indicator: i32,
    pages: i32,
    pages_parent: i32,
    row_children: Vec<i32>,
    parent_children: Vec<i32>,
    natives: Vec<NativeTab>,
    own: Vec<OwnTab>,
    style: TextStyle,
    selected_color: i64,
    unselected_color: i64,
    selected: Option<u64>,
    user: u64,
}

#[derive(Default)]
struct State {
    registered: Vec<Registered>,
    profiles: Vec<Profile>,
    rebuild: bool,
    dirty: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    work(guard.get_or_insert_with(State::default))
}

pub fn set_registered(registered: Vec<Registered>) {
    with_state(|state| {
        let same = state.registered.len() == registered.len()
            && state
                .registered
                .iter()
                .zip(&registered)
                .all(|(old, new)| old.identifier == new.identifier && old.label == new.label);
        if same {
            return;
        }
        state.registered = registered;
        state.rebuild = true;
        state.dirty = true;
    });
}

pub fn tab_identifier(identifier: u64) -> String {
    format!("{TAB_PREFIX}{identifier}")
}

pub fn page_identifier(identifier: u64) -> String {
    format!("{PAGE_PREFIX}{identifier}")
}

struct Batch<'a> {
    bytes: *const u8,
    spans: &'a [Span],
}

impl Batch<'_> {
    fn creation(&self, id: i32) -> Option<(&Span, &[u8])> {
        let creation = unsafe { wire_creation(self.spans.as_ptr(), self.spans.len(), id).as_ref() }?;
        Some((creation, batch_of(self.bytes, creation)))
    }

    fn children(&self, id: i32) -> Option<Vec<i32>> {
        let list = unsafe { wire_child_list(self.bytes, self.spans.as_ptr(), self.spans.len(), id).as_ref() }?;
        let data = batch_of(self.bytes, list);
        Some((0..list.child_count).map(|position| child(data, list, position)).collect())
    }

    fn parent(&self, id: i32) -> i32 {
        unsafe { wire_parent_of(self.bytes, self.spans.as_ptr(), self.spans.len(), id) }
    }

    fn string(&self, id: i32, property: u16) -> Option<&[u8]> {
        let (creation, data) = self.creation(id)?;
        find_string(data, creation, property)
    }

    fn flag(&self, id: i32, property: u16) -> Option<bool> {
        let (creation, data) = self.creation(id)?;
        find_flag(data, creation, property)
    }

    fn number(&self, id: i32, property: u16) -> Option<f64> {
        let (creation, data) = self.creation(id)?;
        number_at(data, creation, property)
    }

    fn quad(&self, id: i32, property: u16) -> Option<[f32; 4]> {
        let (creation, data) = self.creation(id)?;
        quad_at(data, creation, property)
    }

    fn is_text(&self, id: i32) -> bool {
        self.creation(id).is_some_and(|(creation, data)| type_is(data, creation, b"text"))
    }

    fn first_text(&self, id: i32, depth: u32) -> i32 {
        if self.is_text(id) {
            return id;
        }
        if depth >= SEARCH_DEPTH {
            return 0;
        }
        self.children(id)
            .unwrap_or_default()
            .into_iter()
            .map(|child| self.first_text(child, depth + 1))
            .find(|found| *found != 0)
            .unwrap_or(0)
    }
}

fn number_at(bytes: &[u8], span: &Span, wanted: u16) -> Option<f64> {
    let (mut cursor, count) = property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property != wanted {
            cursor.skip_value(tag, 0);
            continue;
        }
        return match Tag::parse(tag) {
            Some(Tag::Int) => Some(f64::from(cursor.read32() as i32)),
            Some(Tag::Long) => Some(i64::from_le_bytes(cursor.take(8)?.try_into().ok()?) as f64),
            Some(Tag::Double) => Some(f64::from_le_bytes(cursor.take(8)?.try_into().ok()?)),
            _ => None,
        };
    }
    None
}

const QUAD_LENGTH: u32 = 4;

fn quad_at(bytes: &[u8], span: &Span, wanted: u16) -> Option<[f32; 4]> {
    let (mut cursor, count) = property_cursor(bytes, span);
    for _ in 0..count {
        if cursor.failed() {
            break;
        }
        let property = cursor.read16();
        let tag = cursor.read8();
        if property != wanted || Tag::parse(tag) != Some(Tag::Array) || cursor.read32() != QUAD_LENGTH {
            cursor.skip_value(tag, 0);
            continue;
        }
        let mut quad = [0.0f32; 4];
        for value in &mut quad {
            let tag = cursor.read8();
            *value = match Tag::parse(tag) {
                Some(Tag::Int) => cursor.read32() as i32 as f32,
                Some(Tag::Double) => f64::from_le_bytes(cursor.take(8)?.try_into().ok()?) as f32,
                _ => return None,
            };
        }
        return Some(quad);
    }
    None
}

fn is_tab(batch: &Batch, id: i32, properties: &AstralWireProperties) -> bool {
    batch.string(id, properties.role) == Some(TAB_ROLE)
}

fn unselected_from(selected: i64) -> i64 {
    (selected & 0x00FF_FFFF) | (UNSELECTED_ALPHA << 24)
}

fn detect(batch: &Batch, pages: i32, user: u64) -> Option<Profile> {
    let properties = properties::current();
    let pages_parent = batch.parent(pages);
    let tab = batch
        .spans
        .iter()
        .filter(|span| span.op == Op::Create)
        .map(|span| span.id)
        .find(|id| is_tab(batch, *id, &properties))?;
    let row = batch.parent(tab);
    if row <= 0 || pages_parent <= 0 {
        return None;
    }
    let row_children = batch.children(row)?;
    let parent_children = batch.children(pages_parent)?;
    let mut natives = Vec::new();
    let mut indicator = 0;
    for id in &row_children {
        if !is_tab(batch, *id, &properties) {
            indicator = *id;
            continue;
        }
        let text = batch.first_text(*id, 0);
        let color = batch.number(text, properties.color).map_or(0, |color| color as i64);
        let selected = batch.flag(*id, properties.accessibility_selected).unwrap_or(false);
        natives.push(NativeTab {
            tab: *id,
            text,
            label: batch.string(*id, properties.accessibility_label).unwrap_or_default().to_vec(),
            color,
            selected,
        });
    }
    let first_text = natives.first().map_or(0, |native| native.text);
    let defaults = TextStyle::default();
    let style = TextStyle {
        font_size: batch.number(first_text, properties.font_size).unwrap_or(defaults.font_size),
        font_weight: batch.number(first_text, properties.font_weight).unwrap_or(defaults.font_weight),
        line_height: batch.number(first_text, properties.line_height).unwrap_or(defaults.line_height),
        padding_bottom: natives
            .first()
            .and_then(|native| batch.quad(native.tab, properties.padding))
            .map_or(defaults.padding_bottom, |padding| padding[3]),
    };
    let selected_color = natives
        .iter()
        .find(|native| native.selected && native.color != 0)
        .map_or(FALLBACK_SELECTED, |native| native.color);
    let unselected_color = natives
        .iter()
        .find(|native| !native.selected && native.color != 0)
        .map_or_else(|| unselected_from(selected_color), |native| native.color);
    Some(Profile {
        row,
        indicator,
        pages,
        pages_parent,
        row_children,
        parent_children,
        natives,
        own: Vec::new(),
        style,
        selected_color,
        unselected_color,
        selected: None,
        user,
    })
}

fn put_tab(out: &mut Out, own: &OwnTab, label: &str, profile: &Profile, properties: &AstralWireProperties) {
    let identifier = tab_identifier(own.identifier);
    out.create(own.tab, b"view", 10);
    out.prop_string(properties.direction, b"column");
    out.prop_quad(properties.padding, [0.0; 4]);
    out.prop_number(properties.flex, 1.0);
    out.prop_string(properties.align, b"center");
    out.prop_string(properties.justify, b"center");
    out.prop_string(properties.press_feedback, b"none");
    out.prop_string(properties.role, TAB_ROLE);
    out.prop_string(properties.accessibility_label, label.as_bytes());
    out.prop_string(properties.accessibility_id, identifier.as_bytes());
    out.prop_events(properties.on, b"press");
    out.create(own.text, b"text", 6);
    out.prop_string(properties.text, label.as_bytes());
    out.prop_long(properties.color, profile.unselected_color);
    out.prop_number(properties.font_size, profile.style.font_size);
    out.prop_number(properties.font_weight, profile.style.font_weight);
    out.prop_number(properties.line_height, profile.style.line_height);
    out.prop_int(properties.max_lines, 1);
    out.create(own.underline, b"view", 6);
    out.prop_string(properties.width, b"fill");
    out.prop_number(properties.height, UNDERLINE_HEIGHT);
    out.prop_quad(
        properties.margin,
        [
            0.0,
            (f64::from(profile.style.padding_bottom) - UNDERLINE_HEIGHT).max(0.0) as f32,
            0.0,
            0.0,
        ],
    );
    out.prop_long(properties.background, 0);
    out.prop_number(properties.radius_top_left, 4.0);
    out.prop_number(properties.radius_top_right, 4.0);
    out.put_children(own.tab, &[own.text, own.underline]);
}

fn put_page(out: &mut Out, page: i32, properties: &AstralWireProperties) {
    out.create(page, b"view", 5);
    out.prop_string(properties.direction, b"column");
    out.prop_string(properties.width, b"fill");
    out.prop_string(properties.align, b"stretch");
    out.prop_quad(properties.padding, [16.0, 16.0, 16.0, 16.0]);
    out.prop_bool(properties.hidden, true);
}

fn row_children(profile: &Profile) -> Vec<i32> {
    let mut children: Vec<i32> = profile.row_children.iter().copied().filter(|id| *id != profile.indicator).collect();
    children.extend(profile.own.iter().map(|own| own.tab));
    if profile.indicator != 0 {
        children.push(profile.indicator);
    }
    children
}

fn parent_children(profile: &Profile) -> Vec<i32> {
    let mut children = profile.parent_children.clone();
    children.extend(profile.own.iter().map(|own| own.page));
    children
}

fn build_own(out: &mut Out, profile: &mut Profile, registered: &[Registered]) {
    let properties = properties::current();
    let old: Vec<i32> = profile.own.iter().flat_map(|own| [own.tab, own.page]).collect();
    if !old.is_empty() {
        out.remove(&old);
    }
    profile.own.clear();
    if !registered.iter().any(|tab| Some(tab.identifier) == profile.selected) {
        profile.selected = None;
    }
    for tab in registered {
        let own = OwnTab {
            identifier: tab.identifier,
            tab: wire_allocate_node(),
            text: wire_allocate_node(),
            underline: wire_allocate_node(),
            page: wire_allocate_node(),
        };
        put_tab(out, &own, &tab.label, profile, &properties);
        put_page(out, own.page, &properties);
        super::insert::adopt_page(out, own.page, page_identifier(tab.identifier).as_bytes(), profile.user);
        profile.own.push(own);
    }
    out.put_children(profile.row, &row_children(profile));
    out.put_children(profile.pages_parent, &parent_children(profile));
}

fn put_selection(out: &mut Out, profile: &Profile) {
    let properties = properties::current();
    let ours = profile.selected.is_some();
    for native in &profile.natives {
        out.update(native.tab, 1);
        out.prop_bool(properties.accessibility_selected, !ours && native.selected);
        if native.text != 0 {
            out.update(native.text, 1);
            out.prop_long(properties.color, if ours { profile.unselected_color } else { native.color });
        }
    }
    if profile.indicator != 0 {
        out.update(profile.indicator, 1);
        out.prop_number(properties.opacity, if ours { 0.0 } else { 1.0 });
    }
    out.update(profile.pages, 1);
    out.prop_bool(properties.hidden, ours);
    for own in &profile.own {
        let selected = profile.selected == Some(own.identifier);
        out.update(own.tab, 1);
        out.prop_bool(properties.accessibility_selected, selected);
        out.update(own.text, 1);
        out.prop_long(
            properties.color,
            if selected {
                profile.selected_color
            } else {
                profile.unselected_color
            },
        );
        out.update(own.underline, 1);
        out.prop_long(properties.background, if selected { profile.selected_color } else { 0 });
        out.update(own.page, 1);
        out.prop_bool(properties.hidden, !selected);
    }
}

fn note_update(profile: &mut Profile, data: &[u8], span: &Span, properties: &AstralWireProperties) -> bool {
    let mut touched = false;
    for native in &mut profile.natives {
        if span.id == native.tab
            && let Some(selected) = find_flag(data, span, properties.accessibility_selected)
        {
            if selected && !native.selected {
                profile.selected = None;
            }
            native.selected = selected;
            touched = true;
        }
        if span.id == native.tab
            && let Some(label) = find_string(data, span, properties.accessibility_label)
        {
            native.label = label.to_vec();
        }
        if span.id == native.text
            && let Some(color) = number_at(data, span, properties.color)
        {
            native.color = color as i64;
            touched = true;
        }
    }
    touched || span.id == profile.indicator || span.id == profile.pages
}

struct Writer<'a> {
    out: &'a mut Out,
    changed: &'a mut c_int,
    original: &'a [u8],
}

impl Writer<'_> {
    fn begin(&mut self) -> &mut Out {
        if *self.changed == 0 {
            self.out.put(self.original);
        }
        *self.changed = 1;
        self.out
    }
}

fn removed(batch: &Batch, profile: &Profile) -> bool {
    batch.spans.iter().filter(|span| span.op == Op::Remove).any(|span| {
        let data = batch_of(batch.bytes, span);
        (0..span.child_count).any(|position| {
            let id = child(data, span, position);
            id == profile.row || id == profile.pages || id == profile.pages_parent
        })
    })
}

fn rewrite(state: &mut State, batch: &Batch, writer: &mut Writer) {
    let properties = properties::current();
    state.profiles.retain(|profile| !removed(batch, profile));
    let fresh: Vec<i32> = batch
        .spans
        .iter()
        .filter(|span| span.op == Op::Create)
        .filter(|span| find_string(batch_of(batch.bytes, span), span, properties.accessibility_id) == Some(PAGES_IDENTIFIER))
        .map(|span| span.id)
        .collect();
    let user = super::insert::profile_user();
    for pages in fresh {
        let Some(mut profile) = detect(batch, pages, user) else { continue };
        build_own(writer.begin(), &mut profile, &state.registered);
        state.profiles.retain(|known| known.pages != pages);
        if state.profiles.len() >= PROFILE_CAPACITY {
            state.profiles.remove(0);
        }
        state.profiles.push(profile);
    }
    for profile in &mut state.profiles {
        let mut reassert = false;
        for span in batch.spans {
            let data = batch_of(batch.bytes, span);
            match Op::parse(span.op) {
                Some(Op::SetChildren) if span.id == profile.row && !profile.own.iter().any(|own| own.tab == child(data, span, 0)) => {
                    profile.row_children = (0..span.child_count).map(|position| child(data, span, position)).collect();
                    let children = row_children(profile);
                    writer.begin().put_children(profile.row, &children);
                }
                Some(Op::SetChildren) if span.id == profile.pages_parent => {
                    let children: Vec<i32> = (0..span.child_count).map(|position| child(data, span, position)).collect();
                    if children.iter().any(|id| profile.own.iter().any(|own| own.page == *id)) {
                        continue;
                    }
                    profile.parent_children = children;
                    let children = parent_children(profile);
                    writer.begin().put_children(profile.pages_parent, &children);
                }
                Some(Op::Update) => reassert |= note_update(profile, data, span, &properties),
                _ => {}
            }
        }
        if reassert {
            put_selection(writer.begin(), profile);
        }
    }
}

#[unsafe(export_name = "wireProfileTabs")]
pub unsafe extern "C" fn wire_profile_tabs(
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
    if bytes.is_null() || pointer.is_null() {
        return;
    }
    let spans = unsafe { core::slice::from_raw_parts(pointer, count) };
    let batch = Batch { bytes, spans };
    let mut writer = Writer {
        out,
        changed,
        original: unsafe { core::slice::from_raw_parts(bytes, length) },
    };
    with_state(|state| {
        if state.registered.is_empty() && state.profiles.is_empty() {
            return;
        }
        rewrite(state, &batch, &mut writer);
    });
}

pub fn press(identifier: &str) -> bool {
    let Some(wanted) = identifier.strip_prefix(TAB_PREFIX).and_then(|rest| rest.parse::<u64>().ok()) else {
        return false;
    };
    with_state(|state| {
        let Some(profile) = state
            .profiles
            .iter_mut()
            .rev()
            .find(|profile| profile.own.iter().any(|own| own.identifier == wanted))
        else {
            return false;
        };
        profile.selected = Some(wanted);
        state.dirty = true;
        true
    })
}

fn deselect_where(matches: impl Fn(&NativeTab) -> bool) -> bool {
    with_state(|state| {
        let mut any = false;
        for profile in &mut state.profiles {
            if profile.selected.is_some() && profile.natives.iter().any(&matches) {
                profile.selected = None;
                any = true;
            }
        }
        state.dirty |= any;
        any
    })
}

pub fn native_pressed(node: i32) -> bool {
    deselect_where(|native| native.tab == node)
}

pub fn native_label_pressed(label: &[u8]) -> bool {
    !label.is_empty() && deselect_where(|native| native.label == label)
}

pub fn dirty() -> bool {
    with_state(|state| state.dirty)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_wire_profile_tab_active() -> c_int {
    with_state(|state| c_int::from(state.profiles.iter().any(|profile| profile.selected.is_some())))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_note_pressed_label(text: *const u8, length: usize) -> c_int {
    if text.is_null() {
        return 0;
    }
    c_int::from(native_label_pressed(unsafe { core::slice::from_raw_parts(text, length) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_wire_refresh_profile_tabs(buffer: *mut AstralWireBuffer) -> c_int {
    let Some(buffer) = (unsafe { buffer.as_mut() }) else { return 0 };
    *buffer = AstralWireBuffer {
        bytes: core::ptr::null_mut(),
        length: 0,
    };
    let mut out = Out::batch();
    let any = with_state(|state| {
        if !state.dirty {
            return false;
        }
        state.dirty = false;
        let rebuild = core::mem::take(&mut state.rebuild);
        let registered = state.registered.clone();
        for profile in &mut state.profiles {
            if rebuild {
                build_own(&mut out, profile, &registered);
            }
            put_selection(&mut out, profile);
        }
        !state.profiles.is_empty()
    });
    if !any {
        out.discard();
        return 0;
    }
    c_int::from(out.finish(buffer))
}
