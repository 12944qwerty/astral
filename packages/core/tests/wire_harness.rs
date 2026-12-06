use core::ffi::{CStr, c_char, c_int};
use core::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering::SeqCst};

use astral_core::wire::abi::{
    AstralLabelContext, AstralNodePatch, AstralPatchTarget, LABEL_CHANNEL, LABEL_PROFILE, LABEL_REPLY, PATCH_BACKGROUND, PATCH_HIDDEN,
    PATCH_RADIUS, PATCH_SELECTABLE, PATCH_SIZE_SCALE,
};
use astral_core::wire::children::wire_discord_children;
use astral_core::wire::commands::{astral_wire_scroll_to_message, astral_wire_take_commands};
use astral_core::wire::composer::{astral_wire_composer_event, astral_wire_set_send_transform};
use astral_core::wire::decorate::{
    AstralDecorationContext, AstralMessageBackgroundContext, AstralMessageBackgroundStyle, AstralTag, Decorated, astral_wire_set_decorator,
    astral_wire_set_message_background_decorator, wire_build_tag,
};
use astral_core::wire::ids::astral_wire_current_channel;
use astral_core::wire::insert::{
    AstralInsertNode, INSERT_PLAYER, INSERT_TEXT, INSERT_VIEW, astral_wire_refresh_node_inserts, astral_wire_set_insert_prefixes,
    astral_wire_set_node_inserter,
};
use astral_core::wire::labels::astral_wire_set_relabeler;
use astral_core::wire::message_menu::{astral_wire_message_for_node, astral_wire_message_for_row};
use astral_core::wire::out::{AstralWireBuffer, Out, wire_put8};
use astral_core::wire::pages::{
    AstralCardSpec, AstralChipSpec, AstralPageSpec, AstralRowSpec, AstralSectionSpec, AstralToolbarSpec, astral_page_depth,
    astral_page_pop, astral_page_push, astral_page_refresh, astral_wire_set_category,
};
use astral_core::wire::patch::{
    astral_wire_refresh_node_patches, astral_wire_request_node_patch_refresh, astral_wire_set_node_patcher, astral_wire_set_patch_prefixes,
};
use astral_core::wire::rewrite::{
    astral_settings_rewrite, astral_wire_buffer_free, astral_wire_rewrite_failures, astral_wire_unsupported_version,
};
use astral_core::wire::theme::{
    astral_wire_colors_dropped, astral_wire_forget_colors, astral_wire_recolor, astral_wire_set_background_gradient,
    astral_wire_set_palette, astral_wire_set_scales, astral_wire_set_surface_tint, astral_wire_set_tint, astral_wire_surface_of,
};

use crate::support::batch::Batch;
use astral_core::wire::summary::summarise;

const ROW_LINK: c_int = 0;
const ROW_SWITCH: c_int = 1;
const ROW_INFO: c_int = 2;
const SURFACE_BACKGROUNDS: c_int = 0;
const SURFACE_TEXT: c_int = 1;
const SURFACE_ACCENTS: c_int = 2;
const INSERT_COLOR: u32 = 1 << 0;
const INSERT_BACKGROUND: u32 = 1 << 1;
const INSERT_ROW: u32 = 1 << 8;
const OWNER: u64 = 100_000_000_000_000_001;
const CHANNEL: u64 = 100_000_000_000_000_002;
const MESSAGE: u64 = 100_000_000_000_000_003;

fn taken(call: impl FnOnce(*mut AstralWireBuffer) -> c_int) -> (c_int, Vec<u8>) {
    let mut buffer = AstralWireBuffer {
        bytes: null_mut(),
        length: 0,
    };
    let result = call(&mut buffer);
    if result == 0 || buffer.bytes.is_null() {
        return (result, Vec::new());
    }
    let bytes = unsafe { core::slice::from_raw_parts(buffer.bytes, buffer.length) }.to_vec();
    unsafe { astral_wire_buffer_free(&mut buffer) };
    (result, bytes)
}

fn rewrite(batch: &Batch) -> Option<Vec<u8>> {
    let (result, bytes) = taken(|buffer| unsafe { astral_settings_rewrite(batch.0.as_ptr(), batch.0.len(), buffer) });
    (result != 0).then_some(bytes)
}

fn rewritten(batch: &Batch) -> Vec<u8> {
    rewrite(batch).expect("the batch was rewritten")
}

fn summary_of(bytes: &[u8]) -> String {
    let (count, line) = summarise(bytes);
    assert!(count > 0, "{line}");
    line
}

fn rewritten_line(batch: &Batch) -> String {
    summary_of(&rewritten(batch))
}

fn recolored() -> (c_int, Vec<u8>) {
    taken(|buffer| unsafe { astral_wire_recolor(buffer) })
}

fn refreshed_patches() -> Option<Vec<u8>> {
    let (result, bytes) = taken(|buffer| unsafe { astral_wire_refresh_node_patches(buffer) });
    (result != 0).then_some(bytes)
}

fn pushed(page: &AstralPageSpec) -> String {
    let (result, bytes) = taken(|buffer| unsafe { astral_page_push(page, buffer) });
    assert_ne!(result, 0);
    summary_of(&bytes)
}

fn popped() -> String {
    let (result, bytes) = taken(|buffer| unsafe { astral_page_pop(buffer) });
    assert_ne!(result, 0);
    summary_of(&bytes)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

fn has_color(bytes: &[u8], color: u32) -> bool {
    contains(bytes, &color.to_le_bytes())
}

fn has_double(bytes: &[u8], value: f64) -> bool {
    contains(bytes, &value.to_le_bytes())
}

fn put_text(field: &mut [c_char], text: &str) {
    for (slot, byte) in field.iter_mut().zip(text.bytes()) {
        *slot = byte as c_char;
    }
    field[text.len()] = 0;
}

fn text_of<'a>(pointer: *const c_char) -> &'a [u8] {
    unsafe { CStr::from_ptr(pointer) }.to_bytes()
}

fn write_reply(out: *mut c_char, capacity: usize, text: &str) -> c_int {
    let length = text.len().min(capacity.saturating_sub(1));
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), out.cast::<u8>(), length);
        *out.add(length) = 0;
    }
    c_int::try_from(text.len()).unwrap_or(c_int::MAX)
}

fn zeroed<T>() -> T {
    unsafe { core::mem::zeroed() }
}

fn row(key: &CStr, title: &CStr, icon: Option<&CStr>, kind: c_int) -> AstralRowSpec {
    AstralRowSpec {
        key: key.as_ptr(),
        title: title.as_ptr(),
        icon: icon.map_or(null(), CStr::as_ptr),
        kind,
        ..zeroed()
    }
}

fn set_prefixes(prefixes: &[&CStr], setter: unsafe extern "C" fn(*const *const c_char, usize)) {
    let pointers: Vec<*const c_char> = prefixes.iter().map(|prefix| prefix.as_ptr()).collect();
    unsafe { setter(pointers.as_ptr(), pointers.len()) };
}

fn clear_patcher() {
    astral_wire_set_node_patcher(None);
    unsafe { astral_wire_set_patch_prefixes(null(), 0) };
}

fn clear_palette() {
    unsafe { astral_wire_set_palette(null(), null(), 0) };
}

fn set_palette(from: u32, to: u32) {
    unsafe { astral_wire_set_palette(&from, &to, 1) };
}

fn set_gradient(stops: &[u32]) {
    unsafe { astral_wire_set_background_gradient(stops.as_ptr(), stops.len()) };
}

fn clear_gradient() {
    unsafe { astral_wire_set_background_gradient(null(), 0) };
}

fn batch() -> Batch {
    let mut batch = Batch::default();
    batch.byte(1);
    batch
}

fn update(view: i32, properties: u16) -> Batch {
    let mut batch = batch();
    batch.byte(2);
    batch.int(view);
    batch.short(properties);
    batch
}

fn removal(ids: &[i32]) -> Batch {
    let mut batch = batch();
    batch.byte(4);
    batch.int(i32::try_from(ids.len()).expect("count"));
    for id in ids {
        batch.int(*id);
    }
    batch
}

fn color(batch: &mut Batch, property: u16, value: u32) {
    batch.short(property);
    batch.byte(4);
    batch.int(value as i32);
    batch.int(0);
}

fn colored_view(batch: &mut Batch, id: i32, value: u32) {
    batch.create(id, "view", 1);
    color(batch, 90, value);
}

fn gradient(batch: &mut Batch, stops: &[u32]) {
    batch.short(91);
    batch.byte(8);
    batch.int(2);
    batch.number(70, 90.0);
    batch.short(577);
    batch.byte(7);
    batch.int(i32::try_from(stops.len()).expect("count"));
    for stop in stops {
        batch.byte(3);
        batch.int(*stop as i32);
    }
}

fn gradient_batch(id: i32) -> Batch {
    let mut batch = batch();
    batch.create(id, "view", 1);
    gradient(&mut batch, &[0xFF11_1111, 0xFF22_2222]);
    batch
}

unsafe extern "C" fn tag_owner(context: *const AstralDecorationContext, tags: *mut AstralTag, capacity: usize) -> usize {
    let context = unsafe { &*context };
    if capacity < 1 || context.user_id != OWNER || context.channel_id != CHANNEL {
        return 0;
    }
    let tag = unsafe { &mut *tags };
    put_text(&mut tag.text, "OWNER");
    put_text(&mut tag.action_id, "astral.action.42.2.3");
    tag.background = 0xFFED_4245;
    tag.foreground = 0xFFFF_FFFF;
    1
}

static BACKGROUND_ENABLED: AtomicBool = AtomicBool::new(true);
static BACKGROUND_CALLS: AtomicUsize = AtomicUsize::new(0);
static BACKGROUND_USER: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn message_background(context: *const AstralMessageBackgroundContext, style: *mut AstralMessageBackgroundStyle) -> c_int {
    let context = unsafe { &*context };
    BACKGROUND_CALLS.fetch_add(1, SeqCst);
    BACKGROUND_USER.store(context.user_id, SeqCst);
    if !BACKGROUND_ENABLED.load(SeqCst) || context.message_id != MESSAGE || context.channel_id != CHANNEL {
        return 0;
    }
    let style = unsafe { &mut *style };
    style.color = 0x806B_46E8;
    style.radius = 14.0;
    1
}

fn message_background_batch() -> Batch {
    let mut batch = batch();
    batch.create(799, "view", 2);
    batch.string(9, "navigation.channel:100000000000000002");
    batch.short(13);
    batch.byte(2);
    batch.create(800, "view", 3);
    batch.string(9, "message-row");
    batch.short(90);
    batch.byte(4);
    batch.long(0xFF11_2233);
    batch.number(388, 3.0);
    batch.create(801, "text", 1);
    batch.string(9, "message.author:100000000000000003");
    batch.create(810, "view", 1);
    batch.string(9, "message.avatar:100000000000000003");
    batch.create(811, "image", 1);
    batch.string(542, "https://cdn.discordapp.com/avatars/100000000000000001/abc.webp");
    batch.create(812, "view", 0);
    batch.children(812, &[811]);
    batch.children(810, &[812]);
    batch.children(800, &[810, 801]);
    batch
}

fn message_background_test() {
    astral_wire_set_decorator(None);
    astral_wire_set_message_background_decorator(Some(message_background));
    BACKGROUND_ENABLED.store(true, SeqCst);
    BACKGROUND_CALLS.store(0, SeqCst);
    BACKGROUND_USER.store(0, SeqCst);
    let line = rewritten_line(&message_background_batch());
    assert_eq!(BACKGROUND_CALLS.load(SeqCst), 1);
    assert_eq!(BACKGROUND_USER.load(SeqCst), OWNER);
    assert!(line.contains("[2,800,[[90,4,2154514152],[388,5,14]]]"), "{line}");

    BACKGROUND_ENABLED.store(false, SeqCst);
    let line = rewritten_line(&update(800, 0));
    assert_eq!(BACKGROUND_CALLS.load(SeqCst), 2);
    assert!(line.contains("[2,800,[[90,4,4279312947],[388,5,3]]]"), "{line}");
    astral_wire_set_message_background_decorator(None);
}

fn decoration_test() {
    astral_wire_set_decorator(Some(tag_owner));
    let mut first = batch();
    first.create(900, "view", 2);
    first.short(13);
    first.byte(2);
    first.string(9, "navigation.channel:100000000000000002");
    first.create(910, "view", 1);
    first.string(9, "message.avatar:100000000000000003");
    first.create(911, "image", 1);
    first.string(542, "https://cdn.discordapp.com/avatars/100000000000000001/abc.webp?size=80");
    first.create(912, "stack", 0);
    first.children(910, &[912]);
    first.children(912, &[911]);
    first.create(920, "view", 0);
    first.create(921, "text", 1);
    first.string(9, "message.author:100000000000000003");
    first.create(922, "view", 0);
    first.create(923, "text", 1);
    first.string(9, "message.timestamp:100000000000000003");
    first.children(920, &[921, 922, 923]);
    let line = rewritten_line(&first);
    assert_eq!(astral_wire_current_channel(), CHANNEL);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[3,920,[921,922,2063597568,923]]"), "{line}");
    assert!(line.contains("[499,6,{\"n\":5"), "{line}");
    assert!(line.contains("astral.action.42.2.3"), "{line}");
    assert!(line.contains("press"), "{line}");

    let mut again = batch();
    again.children(920, &[921, 922]);
    let line = rewritten_line(&again);
    assert!(!line.contains("[4,[2063597568,2063597569]]"), "{line}");
    assert!(line.contains("[3,920,[921,922,2063597568]]"), "{line}");

    let line = rewritten_line(&removal(&[920]));
    assert!(line.contains("[4,[2063597568,2063597569]]"), "{line}");
    astral_wire_set_decorator(None);
}

fn card_page_test() {
    let chips = [
        AstralChipSpec {
            key: c"filter.all".as_ptr(),
            title: c"All 2".as_ptr(),
            selected: 1,
        },
        AstralChipSpec {
            key: c"filter.enabled".as_ptr(),
            title: c"Enabled 1".as_ptr(),
            selected: 0,
        },
    ];
    let toolbar = AstralToolbarSpec {
        chips: chips.as_ptr(),
        chip_count: 2,
        button_key: c"browse".as_ptr(),
        button_icon: c"res://ic_mana_download".as_ptr(),
    };
    let cards = [
        AstralCardSpec {
            key: c"plugin.dev.astral.tags".as_ptr(),
            title: c"More User Tags".as_ptr(),
            authors: c"adrian".as_ptr(),
            description: c"Adds tags.".as_ptr(),
            version: c"v0.0.1".as_ptr(),
            avatars: [c"https://cdn.discordapp.com/embed/avatars/0.png".as_ptr(), null(), null()],
            avatar_count: 1,
            has_settings: 1,
            on: 1,
            ..zeroed()
        },
        AstralCardSpec {
            key: c"plugin.dev.astral.broken".as_ptr(),
            title: c"Broken".as_ptr(),
            error: c"start: boom".as_ptr(),
            failed: 1,
            ..zeroed()
        },
    ];
    let page = AstralPageSpec {
        title: c"Plugins".as_ptr(),
        toolbar: &toolbar,
        cards: cards.as_ptr(),
        card_count: 2,
        ..zeroed()
    };
    let line = pushed(&page);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[9,6,\"astral.row.filter.all\"]"), "{line}");
    assert!(line.contains("[9,6,\"astral.row.browse\"]"), "{line}");
    assert!(line.contains("[9,6,\"astral.row.settings.plugin.dev.astral.tags\"]"), "{line}");
    assert!(line.contains("[9,6,\"astral.switch.plugin.dev.astral.tags\"]"), "{line}");
    assert!(line.contains("[322,5,0.5]"), "{line}");
    assert!(line.contains("[9,6,\"astral.row.more.plugin.dev.astral.broken\"]"), "{line}");
    assert!(!line.contains("astral.row.settings.plugin.dev.astral.broken"), "{line}");
    let (result, bytes) = taken(|buffer| unsafe { astral_page_refresh(&page, buffer) });
    assert_ne!(result, 0);
    assert!(line_of(&bytes).contains("\"complete\":true"));
    popped();

    let market = [AstralCardSpec {
        key: c"plugin.dev.astral.tags".as_ptr(),
        title: c"More User Tags".as_ptr(),
        action: c"Get".as_ptr(),
        action_primary: 1,
        ..zeroed()
    }];
    let store = AstralPageSpec {
        title: c"Marketplace".as_ptr(),
        cards: market.as_ptr(),
        card_count: 1,
        ..zeroed()
    };
    let line = pushed(&store);
    assert!(line.contains("[9,6,\"astral.row.plugin.dev.astral.tags\"]"), "{line}");
    assert!(!line.contains("astral.switch.plugin.dev.astral.tags"), "{line}");
    popped();
}

fn line_of(bytes: &[u8]) -> String {
    summarise(bytes).1
}

fn category_rows_test() {
    rewritten(&removal(&[10]));
    let rows = [
        row(c"general", c"General", Some(c"res://ic_mana_settings"), ROW_LINK),
        row(c"plugins", c"Plugins", Some(c"res://ic_mana_puzzle_piece"), ROW_LINK),
        row(c"design", c"Design", Some(c"res://ic_mana_paintbrush_thick"), ROW_LINK),
    ];
    unsafe { astral_wire_set_category(c"astral".as_ptr(), rows.as_ptr(), rows.len()) };
    let line = line_of(&rewritten(&Batch::overview()));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[9,6,\"settings.row.astral.general\"]"), "{line}");
    assert!(line.contains("[9,6,\"settings.row.astral.plugins\"]"), "{line}");
    assert!(line.contains("[9,6,\"settings.row.astral.design\"]"), "{line}");
    assert!(line.contains("[3,10,[11,2046820352,20]]"), "{line}");
}

fn gradient_tag_test() {
    let mut tag: AstralTag = zeroed();
    put_text(&mut tag.text, "ADMIN");
    tag.foreground = 0xFF00_0000;
    tag.gradient = [0xFF4C_AD50, 0xFFB2_F8FF, 0];
    tag.gradient_count = 2;
    let mut slot: Decorated = zeroed();
    slot.parent = 1;
    let mut out = Out::default();
    unsafe {
        wire_put8(&mut out, 1);
        wire_build_tag(&mut out, &tag, &mut slot);
    }
    let bytes = unsafe { core::slice::from_raw_parts(out.bytes, out.length) }.to_vec();
    out.discard();
    let line = summary_of(&bytes);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[91,8,"), "{line}");
    assert!(!line.contains("[90,4,"), "{line}");
}

fn palette_test() {
    set_palette(0xFF58_65F2, 0xFF9B_6BFF);
    let mut batch = batch();
    batch.create(950, "view", 2);
    color(&mut batch, 90, 0xFF58_65F2);
    batch.short(129);
    batch.byte(3);
    batch.int(0xFF00_0000_u32 as i32);
    let line = line_of(&rewritten(&batch));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[90,4,4288375807]"), "{line}");
    assert!(line.contains("[129,3,-16777216]") || line.contains("[129,3,4278190080]"), "{line}");
    clear_palette();
}

unsafe extern "C" fn label_with_user(
    context: *const AstralLabelContext,
    text: *const c_char,
    _length: usize,
    out: *mut c_char,
    capacity: usize,
) -> c_int {
    let kind = unsafe { (*context).kind };
    let user = match kind {
        LABEL_REPLY => "@replied",
        LABEL_CHANNEL => "#chan",
        _ => "@author",
    };
    let text = String::from_utf8_lossy(text_of(text));
    write_reply(out, capacity, &format!("{text} ({user})"))
}

fn relabel_test() {
    astral_wire_set_relabeler(Some(label_with_user));
    let mut first = batch();
    first.create(970, "view", 1);
    first.string(9, "message-row");
    first.create(971, "text", 2);
    first.short(1);
    first.byte(7);
    first.int(1);
    first.byte(6);
    first.text("replyPreview");
    first.short(468);
    first.byte(7);
    first.int(1);
    first.byte(8);
    first.int(1);
    first.string(499, "Rae");
    first.create(972, "text", 2);
    first.string(9, "message.author:100000000000000009");
    first.string(499, "Kode");
    first.create(973, "view", 0);
    first.children(973, &[971]);
    first.children(970, &[973, 972]);
    let line = line_of(&rewritten(&first));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[499,6,{\"n\":14"), "{line}");
    assert!(line.contains("\"m\":[[499,[6,{\"n\":14"), "{line}");

    set_palette(0xFF00_0000, 0xFF11_1111);
    let mut renamed = update(972, 2);
    renamed.string(499, "Kode");
    renamed.short(129);
    renamed.byte(3);
    renamed.int(0xFF00_0000_u32 as i32);
    let line = line_of(&rewritten(&renamed));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[499,6,{\"n\":14"), "{line}");
    assert!(line.contains("[129,3,-15658735]") || line.contains("[129,3,4279308561]"), "{line}");
    clear_palette();

    let mut channels = batch();
    channels.create(990, "view", 1);
    channels.string(9, "navigation.channel:100000000000000002");
    channels.create(991, "view", 0);
    channels.create(992, "text", 1);
    channels.string(499, "dev");
    channels.children(991, &[992]);
    channels.children(990, &[991]);
    let line = line_of(&rewritten(&channels));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[499,6,{\"n\":11"), "{line}");
    astral_wire_set_relabeler(None);
}

unsafe extern "C" fn label_with_message(
    context: *const AstralLabelContext,
    text: *const c_char,
    _length: usize,
    out: *mut c_char,
    capacity: usize,
) -> c_int {
    let message = unsafe { (*context).message_id } % 1000;
    let text = String::from_utf8_lossy(text_of(text));
    write_reply(out, capacity, &format!("{text} #{message}"))
}

fn recycled_author_test() {
    astral_wire_set_relabeler(Some(label_with_message));
    let mut first = batch();
    first.create(980, "text", 2);
    first.string(9, "message.author:100000000000000011");
    first.string(499, "Kode");
    rewritten(&first);
    let mut recycled = update(980, 2);
    recycled.string(9, "message.author:100000000000000120");
    recycled.string(499, "Ana");
    let line = line_of(&rewritten(&recycled));
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[499,6,{\"n\":8"), "{line}");
    astral_wire_set_relabeler(None);
}

static PROFILE_USER: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn profile_relabeler(
    context: *const AstralLabelContext,
    text: *const c_char,
    length: usize,
    out: *mut c_char,
    capacity: usize,
) -> c_int {
    let context = unsafe { &*context };
    if context.kind != LABEL_PROFILE {
        return 0;
    }
    PROFILE_USER.store(context.target_id, SeqCst);
    let text = unsafe { core::slice::from_raw_parts(text.cast::<u8>(), length) };
    write_reply(out, capacity, &format!("{} (@renamed)", String::from_utf8_lossy(text)))
}

fn profile_relabel_test() {
    let mut profile = batch();
    profile.create(700, "scroll", 1);
    profile.string(9, "profile-scroll");
    profile.create(701, "image", 1);
    profile.string(542, "https://cdn.discordapp.com/avatars/123456789012345678/a.png?size=256");
    profile.create(702, "text", 2);
    profile.string(499, "Small");
    profile.number(207, 14.0);
    profile.create(703, "text", 2);
    profile.string(499, "Display Name");
    profile.number(207, 24.0);
    profile.children(700, &[701, 702, 703]);
    astral_wire_set_relabeler(Some(profile_relabeler));
    let bytes = rewritten(&profile);
    assert!(contains(&bytes, b"Display Name (@renamed)"));
    assert!(!contains(&bytes, b"Small (@renamed)"));
    assert_eq!(PROFILE_USER.load(SeqCst), 123_456_789_012_345_678);
    astral_wire_set_relabeler(None);
}

fn gradient_theme_test() {
    set_palette(0xFF11_1111, 0xFFAA_0000);
    let bytes = rewritten(&gradient_batch(800));
    assert!(has_color(&bytes, 0xFFAA_0000) && has_color(&bytes, 0xFF22_2222));
    clear_palette();

    set_gradient(&[0xFF00_00AA, 0xFF00_AA00, 0xFFAA_00AA]);
    let bytes = rewritten(&gradient_batch(801));
    assert!(has_color(&bytes, 0xFF00_0022) && has_color(&bytes, 0xFF44_0044) && !has_color(&bytes, 0xFF11_1111));
    if let Some(bytes) = rewrite(&gradient_batch(0x7b00_0010)) {
        assert!(has_color(&bytes, 0xFF11_1111));
    }
    clear_gradient();
}

fn recolor_test() {
    astral_wire_forget_colors();
    assert_eq!(recolored().0, 0);
    let mut batch = batch();
    colored_view(&mut batch, 960, 0xFF58_65F2);
    colored_view(&mut batch, 961, 0xFF12_3456);
    colored_view(&mut batch, 0x7a00_0500, 0xFF58_65F2);
    rewrite(&batch);
    set_palette(0xFF58_65F2, 0xFF9B_6BFF);
    let (result, bytes) = recolored();
    assert_ne!(result, 0);
    let line = line_of(&bytes);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[2,960,[[90,4,4288375807]]]"), "{line}");
    assert!(line.contains("[2,961,[[90,4,4279383126]]]"), "{line}");
    assert!(!line.contains("2046821632"), "{line}");
    clear_palette();
    let (result, bytes) = recolored();
    assert_ne!(result, 0);
    let line = line_of(&bytes);
    assert!(line.contains("[2,960,[[90,4,4283983346]]]"), "{line}");
    rewrite(&removal(&[960, 961]));
    assert_eq!(recolored().0, 0);
}

fn live_theme_test() {
    astral_wire_forget_colors();
    clear_palette();
    let mut batch = batch();
    batch.create(970, "text", 1);
    batch.number(207, 14.0);
    batch.create(971, "view", 1);
    gradient(&mut batch, &[0xFF11_1111, 0xFF22_2222]);
    rewrite(&batch);
    astral_wire_set_scales(1.0, 2.0);
    set_gradient(&[0xFF00_00AA, 0xFFAA_00AA]);
    let (result, bytes) = recolored();
    assert_eq!(result, 2);
    assert!(has_double(&bytes, 28.0) && has_color(&bytes, 0xFF00_0022) && !has_color(&bytes, 0xFF11_1111));
    astral_wire_set_scales(1.0, 1.0);
    clear_gradient();
    let (result, bytes) = recolored();
    assert_eq!(result, 2);
    assert!(has_double(&bytes, 14.0) && has_color(&bytes, 0xFF11_1111));
    assert_eq!(astral_wire_colors_dropped(), 0);
    astral_wire_forget_colors();
}

fn tracker_overflow_test() {
    astral_wire_forget_colors();
    let mut id = 1000;
    for _ in 0..12 {
        let mut batch = batch();
        for _ in 0..2500 {
            batch.create(id, "v", 1);
            batch.short(90);
            batch.byte(3);
            batch.int(0xFF10_1010_u32 as i32);
            id += 1;
        }
        rewrite(&batch);
    }
    assert!(astral_wire_colors_dropped() > 0);
    astral_wire_forget_colors();
    assert_eq!(astral_wire_colors_dropped(), 0);
}

fn list_row_test() {
    let mut batch = batch();
    batch.create(1500, "list", 1);
    batch.short(194);
    batch.byte(3);
    batch.int(2);
    batch.create(1501, "view", 1);
    batch.string(9, "message-row");
    batch.create(1502, "text", 1);
    batch.string(9, "message.content:100000000000000009");
    batch.create(1503, "view", 0);
    batch.children(1501, &[1502]);
    batch.children(1500, &[1503, 1501]);
    rewrite(&batch);
    let message = 100_000_000_000_000_009;
    assert_eq!(astral_wire_message_for_row(1500, 3), message);
    for index in [2, 1, 4] {
        assert_eq!(astral_wire_message_for_row(1500, index), 0);
    }
    assert_eq!(astral_wire_message_for_node(1502), message);

    let mut scrolled = update(1500, 2);
    scrolled.short(194);
    scrolled.byte(3);
    scrolled.int(9);
    scrolled.short(136);
    scrolled.byte(3);
    scrolled.int(6);
    rewrite(&scrolled);
    assert_eq!(astral_wire_message_for_row(1500, 5), message);
    assert_eq!(astral_wire_message_for_row(1500, 9), 0);

    assert_ne!(unsafe { astral_wire_scroll_to_message(message, 1, c"visible".as_ptr()) }, 0);
    assert_eq!(unsafe { astral_wire_scroll_to_message(message - 1, 1, c"visible".as_ptr()) }, 0);
    let (result, commands) = taken(|buffer| unsafe { astral_wire_take_commands(buffer) });
    assert_ne!(result, 0);
    let list = i32::from_le_bytes(commands[2..6].try_into().expect("list"));
    let index_at = 2 + 4 + 1 + 4 + 2 + 1;
    let index = i32::from_le_bytes(commands[index_at..index_at + 4].try_into().expect("index"));
    assert!(commands[0] == 1 && commands[1] == 7 && commands[6] == 8 && list == 1500 && index == 5);
    assert_eq!(taken(|buffer| unsafe { astral_wire_take_commands(buffer) }).0, 0);
}

unsafe extern "C" fn clean_links(_channel: u64, text: *const c_char, rewritten: *mut c_char, capacity: usize) -> c_int {
    let text = text_of(text);
    let Some(tracking) = text.windows(6).position(|window| window == b"?utm=1") else {
        return 0;
    };
    write_reply(rewritten, capacity, &String::from_utf8_lossy(&text[..tracking]));
    1
}

fn composer_batch(value: &str) -> Batch {
    let mut batch = batch();
    batch.create(1600, "input", 2);
    batch.string(9, "composer");
    batch.string(543, value);
    batch.create(1601, "view", 1);
    batch.string(9, "send");
    batch
}

fn composer_event(node: i32, kind: u16, text: Option<&str>, count: i32) -> Batch {
    let mut event = batch();
    event.byte(1);
    event.int(node);
    event.short(kind);
    event.byte(8);
    event.int(if text.is_some() { 2 } else { 0 });
    if let Some(text) = text {
        event.string(499, text);
        event.short(811);
        event.byte(3);
        event.int(count);
    }
    event
}

fn composer_result(event: &Batch) -> (c_int, Vec<u8>) {
    taken(|buffer| unsafe { astral_wire_composer_event(event.0.as_ptr(), event.0.len(), buffer) })
}

fn composer_send_test() {
    astral_wire_set_send_transform(Some(clean_links));
    rewrite(&composer_batch("see https://a.test/x?utm=1"));
    assert_eq!(
        composer_result(&composer_event(1600, 576, Some("see https://a.test/x?utm=1"), 4)).0,
        0
    );
    let (result, out) = composer_result(&composer_event(1601, 614, None, 0));
    assert_ne!(result, 0);
    assert!(out.len() > 8 && out[6] == (576 & 0xff) as u8);
    assert!(contains(&out, b"see https://a.test/x"));
    assert!(!contains(&out, b"utm"));
    let count = i32::from_le_bytes(out[out.len() - 4..].try_into().expect("count"));
    assert_eq!(count, 5);

    rewrite(&composer_batch(""));
    assert_eq!(composer_result(&composer_event(1601, 614, None, 0)).0, 0);
    astral_wire_set_send_transform(None);
}

fn fade_overlay_test() {
    let mut batch = batch();
    batch.create(980, "view", 1);
    batch.short(91);
    batch.byte(8);
    batch.int(1);
    batch.short(577);
    batch.byte(7);
    batch.int(2);
    batch.byte(3);
    batch.int(0x0004_1B2E);
    batch.byte(3);
    batch.int(0xFF04_1B2E_u32 as i32);
    set_gradient(&[0xFF3B_2380, 0xFF12_0B2E]);
    let line = line_of(&rewritten(&batch));
    let found = &line[line.find("[577,[7,[[3,").expect("stops") + "[577,[7,[[3,".len()..];
    let (first, rest) = found.split_once("],[3,").expect("second stop");
    let second = rest.split(']').next().expect("end");
    let transparent = first.parse::<i64>().expect("first") as u32;
    let opaque = second.parse::<i64>().expect("second") as u32;
    assert!(transparent >> 24 == 0 && opaque >> 24 == 0xFF);
    let (red, green, blue) = ((opaque >> 16) & 0xFF, (opaque >> 8) & 0xFF, opaque & 0xFF);
    assert!(red > green && blue > green && red + green + blue < 3 * 64);
    clear_gradient();
    astral_wire_forget_colors();
}

fn tint_test() {
    clear_palette();
    astral_wire_set_tint(0xFF8B_5CF6, 0.45, 0.3);
    let mut batch = batch();
    colored_view(&mut batch, 990, 0xFF2B_2D31);
    colored_view(&mut batch, 991, 0xFF23_A55A);
    let bytes = rewritten(&batch);
    assert!(!has_color(&bytes, 0xFF2B_2D31) && has_color(&bytes, 0xFF23_A55A));
    astral_wire_set_tint(0, 0.0, 0.0);
    astral_wire_forget_colors();
}

fn surface_tint_test() {
    clear_palette();
    astral_wire_set_tint(0, 0.0, 0.0);
    assert_eq!(astral_wire_surface_of(0xFF2B_2D31), SURFACE_BACKGROUNDS);
    assert_eq!(astral_wire_surface_of(0xFFDB_DEE1), SURFACE_TEXT);
    assert_eq!(astral_wire_surface_of(0xFF58_65F2), SURFACE_ACCENTS);
    astral_wire_set_surface_tint(SURFACE_ACCENTS, 0xFFF5_9E0B, 0.9);
    let mut batch = batch();
    colored_view(&mut batch, 992, 0xFF2B_2D31);
    colored_view(&mut batch, 993, 0xFF58_65F2);
    let bytes = rewritten(&batch);
    assert!(has_color(&bytes, 0xFF2B_2D31) && !has_color(&bytes, 0xFF58_65F2));
    astral_wire_set_tint(0, 0.0, 0.0);
    astral_wire_forget_colors();
}

fn unsupported_version_test() {
    let mut future = Batch::default();
    future.byte(2);
    future.children(5, &[6]);
    assert_eq!(astral_wire_unsupported_version(), 0);
    assert!(rewrite(&future).is_none());
    assert_eq!(astral_wire_unsupported_version(), 2);
    let mut current = batch();
    current.children(5, &[6]);
    assert!(rewrite(&current).is_none());
}

static PATCH_MODE: AtomicI32 = AtomicI32::new(0);

fn target_identifier<'a>(target: &AstralPatchTarget) -> &'a [u8] {
    text_of(target.identifier)
}

unsafe extern "C" fn patch_node(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    if target_identifier(target) != b"demo.card:42" || text_of(target.kind) != b"view" {
        return 0;
    }
    assert!(target.key == "demo.card:".len() && target.message_id == 0);
    let patch = unsafe { &mut *patch };
    match PATCH_MODE.load(SeqCst) {
        1 => {
            patch.fields = PATCH_BACKGROUND | PATCH_RADIUS;
            patch.background = 0xFF58_65F2;
            patch.radius = 6.0;
        }
        2 => patch.fields = PATCH_HIDDEN,
        _ => return 0,
    }
    1
}

fn node_patch_test() {
    set_prefixes(&[c"demo.card:"], astral_wire_set_patch_prefixes);
    astral_wire_set_node_patcher(Some(patch_node));
    PATCH_MODE.store(1, SeqCst);
    let mut batch = batch();
    batch.create(900, "view", 2);
    batch.string(9, "demo.card:42");
    batch.short(90);
    batch.byte(4);
    batch.long(0xFF10_1010);
    let line = rewritten_line(&batch);
    assert!(line.contains("[2,900,[[90,4,4283983346],[388,5,6]]]"), "{line}");

    PATCH_MODE.store(2, SeqCst);
    astral_wire_request_node_patch_refresh();
    let line = summary_of(&refreshed_patches().expect("hidden"));
    assert!(line.contains("[2,900,[[90,4,4279242768],[388,0,null],[322,5,0]"), "{line}");

    PATCH_MODE.store(0, SeqCst);
    astral_wire_request_node_patch_refresh();
    let line = summary_of(&refreshed_patches().expect("restored"));
    assert!(
        line.contains(
            "[2,900,[[322,5,1],[332,0,null],[287,0,null],[553,0,null],[235,0,null],[123,1,false],[198,0,null],[301,0,null],[236,1,false]]]"
        ),
        "{line}"
    );
    astral_wire_request_node_patch_refresh();
    assert!(refreshed_patches().is_none());
    clear_patcher();
}

unsafe extern "C" fn scale_sticker(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    let prefix = b"source:https://cdn.example/stickers/";
    if !target_identifier(target).starts_with(prefix) {
        return 0;
    }
    assert!(text_of(target.kind) == b"image" && target.key == prefix.len());
    let patch = unsafe { &mut *patch };
    patch.fields = PATCH_SIZE_SCALE;
    patch.size_scale = 1.5;
    1
}

fn source_size_patch_test() {
    set_prefixes(&[c"source:https://cdn.example/stickers/"], astral_wire_set_patch_prefixes);
    astral_wire_set_node_patcher(Some(scale_sticker));
    let mut batch = batch();
    batch.create(1300, "view", 2);
    batch.number(553, 160.0);
    batch.number(235, 160.0);
    batch.create(1301, "image", 3);
    batch.string(542, "https://cdn.example/stickers/9.png");
    batch.number(553, 160.0);
    batch.number(235, 160.0);
    batch.children(1300, &[1301]);
    let line = rewritten_line(&batch);
    assert!(line.contains("[2,1301,[[553,5,240],[235,5,240]]]"), "{line}");
    assert!(line.contains("[2,1300,[[553,5,240],[235,5,240]]]"), "{line}");
    clear_patcher();
}

static WITHIN_CALLS: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" fn hide_within_grid(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    let identifier = target_identifier(target);
    if !identifier.starts_with(b"within:xp.grid\x1dtext<:") || identifier.get(target.key..) != Some(b"ooF".as_slice()) {
        return 0;
    }
    WITHIN_CALLS.fetch_add(1, SeqCst);
    unsafe { (*patch).fields = PATCH_HIDDEN };
    1
}

fn within_patch_test() {
    set_prefixes(&[c"within:xp.grid\x1dtext<:"], astral_wire_set_patch_prefixes);
    astral_wire_set_node_patcher(Some(hide_within_grid));
    let mut grid = batch();
    grid.create(1400, "view", 1);
    grid.string(9, "xp.grid");
    grid.create(1401, "list", 0);
    grid.create(1402, "text", 1);
    grid.string(499, "Foo");
    grid.create(1403, "text", 1);
    grid.string(499, "Bar");
    grid.children(1401, &[1402]);
    grid.children(1400, &[1401]);
    let bytes = rewrite(&grid).unwrap_or_default();
    assert_eq!(WITHIN_CALLS.load(SeqCst), 1);
    let line = summary_of(&bytes);
    assert!(line.contains("[2,1402,"), "{line}");

    let mut created = batch();
    created.create(1404, "text", 1);
    created.string(499, "Foo");
    rewrite(&created);
    assert_eq!(WITHIN_CALLS.load(SeqCst), 1);
    let mut attached = batch();
    attached.children(1401, &[1402, 1404]);
    rewrite(&attached);
    let line = summary_of(&refreshed_patches().expect("attached"));
    assert!(line.contains("[2,1404,") && WITHIN_CALLS.load(SeqCst) >= 2, "{line}");

    let mut renamed = update(1404, 1);
    renamed.string(499, "Bar");
    rewrite(&renamed);
    let line = summary_of(&refreshed_patches().expect("renamed"));
    assert!(line.contains("[2,1404,") && line.contains("[322,5,1]"), "{line}");
    clear_patcher();
}

unsafe extern "C" fn hide_late_card(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    if target_identifier(target) != b"late.card:7" || PATCH_MODE.load(SeqCst) == 0 {
        return 0;
    }
    unsafe { (*patch).fields = PATCH_HIDDEN };
    1
}

unsafe extern "C" fn hide_voice_message(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    if target_identifier(target) != b"Record Voice Message" {
        return 0;
    }
    unsafe { (*patch).fields = PATCH_HIDDEN };
    1
}

fn composer_send_patch_test() {
    set_prefixes(&[c"Record Voice Message"], astral_wire_set_patch_prefixes);
    astral_wire_set_node_patcher(Some(hide_voice_message));
    let mut batch = batch();
    batch.create(730, "view", 0);
    batch.create(731, "view", 1);
    batch.string(9, "Record Voice Message");
    batch.children(730, &[731]);
    let line = rewritten_line(&batch);
    assert!(line.contains("[236,2,true]") && line.contains("[2,730,"), "{line}");

    let mut send = update(731, 1);
    send.string(9, "send");
    let line = rewritten_line(&send);
    assert!(
        line.contains("[236,1,false]") && line.contains("[2,730,") && !line.contains("[236,2,true]"),
        "{line}"
    );
    clear_patcher();
}

unsafe extern "C" fn select_bio(target: *const AstralPatchTarget, patch: *mut AstralNodePatch) -> c_int {
    let target = unsafe { &*target };
    if target_identifier(target) != b"bio.scroll" {
        return 0;
    }
    unsafe { (*patch).fields = PATCH_SELECTABLE };
    1
}

fn late_text_selectable_test() {
    set_prefixes(&[c"bio.scroll"], astral_wire_set_patch_prefixes);
    astral_wire_set_node_patcher(Some(select_bio));
    let mut owner = batch();
    owner.create(1201, "scroll", 1);
    owner.string(9, "bio.scroll");
    rewritten(&owner);
    let mut late = batch();
    late.create(1202, "view", 0);
    late.create(1203, "text", 1);
    late.string(499, "bio");
    late.children(1202, &[1203]);
    late.children(1201, &[1202]);
    let line = line_of(&rewritten(&late));
    assert!(
        line.contains("[2,1203,[[430,2,true]]]") || line.contains("[2,1203,[[430,2,1]]]"),
        "{line}"
    );
    clear_patcher();
}

fn late_prefix_patch_test() {
    astral_wire_set_node_patcher(Some(hide_late_card));
    PATCH_MODE.store(2, SeqCst);
    let mut card = batch();
    card.create(901, "view", 1);
    card.string(9, "late.card:7");
    rewrite(&card);
    astral_wire_request_node_patch_refresh();
    refreshed_patches();
    set_prefixes(&[c"late.card:"], astral_wire_set_patch_prefixes);
    astral_wire_request_node_patch_refresh();
    let line = summary_of(&refreshed_patches().expect("late prefix"));
    assert!(line.contains("[2,901,["), "{line}");
    assert!(line.contains("[322,5,0]"), "{line}");
    PATCH_MODE.store(0, SeqCst);
    astral_wire_request_node_patch_refresh();
    refreshed_patches();
    clear_patcher();
}

unsafe extern "C" fn insert_nodes(
    target: *const AstralPatchTarget,
    nodes: *mut AstralInsertNode,
    capacity: usize,
    at_start: *mut c_int,
) -> c_int {
    assert!(capacity >= 2);
    let target = unsafe { &*target };
    let identifier = target_identifier(target);
    if identifier == b"demo.late:1" {
        assert!(target.node == 953 && text_of(target.kind) == b"^");
    } else if identifier != b"demo.slot:1" {
        return 0;
    }
    unsafe { *at_start = 0 };
    let nodes = unsafe { core::slice::from_raw_parts_mut(nodes, 2) };
    nodes[0] = AstralInsertNode::empty();
    nodes[0].kind = INSERT_VIEW;
    nodes[0].parent = -1;
    nodes[0].fields = INSERT_ROW | INSERT_BACKGROUND;
    nodes[0].background = 0xFF20_2020;
    put_text(&mut nodes[0].tap, "astral.tap.1:open:1");
    nodes[1] = AstralInsertNode::empty();
    nodes[1].kind = INSERT_TEXT;
    nodes[1].parent = 0;
    nodes[1].fields = INSERT_COLOR;
    nodes[1].color = 0xFFFF_FFFF;
    put_text(&mut nodes[1].text, "Hi");
    2
}

fn inserted_after(line: &str, prefix: &str) -> i32 {
    let start = line.find(prefix).unwrap_or_else(|| panic!("{prefix} in {line}")) + prefix.len();
    let id: i32 = line[start..].split(']').next().and_then(|id| id.parse().ok()).expect("inserted id");
    assert!(id > 0);
    id
}

fn node_insert_test() {
    set_prefixes(&[c"demo.slot:"], astral_wire_set_insert_prefixes);
    astral_wire_set_node_inserter(Some(insert_nodes));
    let mut slot = batch();
    slot.create(950, "view", 1);
    slot.string(9, "demo.slot:1");
    slot.create(951, "text", 0);
    slot.children(950, &[951]);
    let line = rewritten_line(&slot);
    assert!(line.contains("astral.tap.1:open:1"), "{line}");
    assert!(line.contains("[499,6,{\"n\":2,"), "{line}");
    let inserted = inserted_after(&line, "[3,950,[951,");

    let mut grown = batch();
    grown.create(952, "text", 0);
    grown.children(950, &[951, 952]);
    let line = rewritten_line(&grown);
    assert!(line.contains(&format!("[3,950,[951,952,{inserted}]]")), "{line}");
    unsafe { astral_wire_set_insert_prefixes(null(), 0) };
    let mut late = batch();
    late.create(953, "view", 0);
    late.create(954, "view", 1);
    late.string(9, "demo.late:1");
    late.children(953, &[954]);
    rewrite(&late);

    set_prefixes(&[c"demo.late:\x1f^"], astral_wire_set_insert_prefixes);
    let (result, bytes) = taken(|buffer| unsafe { astral_wire_refresh_node_inserts(buffer) });
    assert_ne!(result, 0);
    let line = summary_of(&bytes);
    assert!(line.contains("[3,953,[954,"), "{line}");
    astral_wire_set_node_inserter(None);
    unsafe { astral_wire_set_insert_prefixes(null(), 0) };
}

unsafe extern "C" fn picker_preview_nodes(
    target: *const AstralPatchTarget,
    nodes: *mut AstralInsertNode,
    capacity: usize,
    at_start: *mut c_int,
) -> c_int {
    let target = unsafe { &*target };
    if target_identifier(target) != b"picker-image:picked://p7" {
        return 0;
    }
    assert!(target.node == 6101 && capacity > 0);
    unsafe { *at_start = 0 };
    let node = unsafe { &mut *nodes };
    *node = AstralInsertNode::empty();
    node.kind = INSERT_PLAYER;
    node.parent = -1;
    put_text(&mut node.uri, "https://media.discordapp.net/test.mp4");
    1
}

fn picker_preview_insert_test() {
    set_prefixes(&[c"picker-image:picked://"], astral_wire_set_insert_prefixes);
    astral_wire_set_node_inserter(Some(picker_preview_nodes));
    let mut sheet = batch();
    sheet.create(6100, "sheet", 0);
    sheet.create(6101, "stack", 0);
    sheet.create(6102, "image", 1);
    sheet.string(542, "picked://p7");
    sheet.create(6103, "view", 1);
    sheet.string(9, "draft-sheet-add-0");
    sheet.create(6111, "stack", 0);
    sheet.create(6112, "image", 1);
    sheet.string(542, "picked://p7");
    sheet.children(6101, &[6102]);
    sheet.children(6100, &[6101, 6103]);
    sheet.children(6111, &[6112]);
    let line = rewritten_line(&sheet);
    let player = inserted_after(&line, "[3,6101,[6102,");

    let line = rewritten_line(&removal(&[6100, 6101, 6102, 6103]));
    assert!(line.contains(&format!("[2,{player},[[361,1,false]]]")), "{line}");
    assert!(line.contains(&format!("[4,[{player}]]")), "{line}");
    astral_wire_set_node_inserter(None);
    unsafe { astral_wire_set_insert_prefixes(null(), 0) };
}

fn child_edit(batch: &mut Batch, parent: i32, keep: i32, drop: i32, added: &[i32]) {
    batch.byte(10);
    batch.int(parent);
    batch.int(1);
    batch.int(keep);
    batch.int(drop);
    batch.int(i32::try_from(added.len()).expect("count"));
    for id in added {
        batch.int(*id);
    }
}

fn child_edits_test() {
    let mut list = batch();
    list.children(2000, &[2001, 2002, 2003]);
    rewrite(&list);

    let mut edit = batch();
    child_edit(&mut edit, 2000, 1, 1, &[2009]);
    let line = line_of(&rewritten(&edit));
    assert!(line.contains("[3,2000,[2001,2009,2003]]"), "{line}");

    let mut append = batch();
    child_edit(&mut append, 2000, 3, 0, &[2004]);
    let line = line_of(&rewritten(&append));
    assert!(line.contains("[3,2000,[2001,2009,2003,2004]]"), "{line}");

    let mut overflow = batch();
    child_edit(&mut overflow, 2000, 9, 0, &[]);
    assert!(rewrite(&overflow).is_none());
    let mut known: *const i32 = null();
    assert_eq!(unsafe { wire_discord_children(2000, &mut known) }, 0);
}

fn settings_overview_test() {
    let line = rewritten_line(&Batch::overview());
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[3,10,[11,2046820352,20]]"), "{line}");
    assert!(
        line.contains("[1,2046820355,\"view\",[[9,6,\"settings.row.astral.general\"],[11,6,{\"n\":6"),
        "{line}"
    );
    let clone_at = line.find("[1,2046820355,").expect("clone");
    let next_at = clone_at + 1 + line[clone_at + 1..].find("[1,2046820356,").expect("next");
    let clone = &line[clone_at..next_at];
    assert!(clone.contains("[320,7"), "{clone}");
    assert!(clone.contains("[389,5,12],[390,5,12],[391,5,12],[392,5,12]"), "{clone}");
    assert!(clone.contains("[733,11,{\"words\":2}]"), "{clone}");
    assert!(line.contains("[542,6,"), "{line}");

    let mut grown = batch();
    grown.children(10, &[11, 20, 30]);
    let line = line_of(&rewritten(&grown));
    assert!(line.contains("[3,10,[11,2046820352,20,30]]"), "{line}");

    assert!(rewrite(&update(5, 0)).is_none());

    let line = line_of(&rewritten(&removal(&[10, 11])));
    assert!(
        line.contains("[4,[2046820352,2046820353,2046820354,2046820355,2046820356,2046820357,2046820358,2046820359,2046820360]]"),
        "{line}"
    );
    rewritten(&Batch::overview());
}

fn settings_pages_test() {
    let plugin_rows = [AstralRowSpec {
        on: 1,
        ..row(
            c"plugin.dev.astral.tint",
            c"Cyan Text",
            Some(c"res://ic_mana_puzzle_piece"),
            ROW_SWITCH,
        )
    }];
    let developer_rows = [
        AstralRowSpec {
            subtitle: c"Shows a sample".as_ptr(),
            ..row(c"style-test", c"Text style test", Some(c"res://ic_mana_wrench"), ROW_SWITCH)
        },
        AstralRowSpec {
            detail: c"Phoenix".as_ptr(),
            ..row(c"engine", c"Engine", Some(c"res://ic_mana_bug"), ROW_INFO)
        },
        row(c"more", c"More", None, ROW_LINK),
    ];
    let sections = [
        AstralSectionSpec {
            title: c"Plugins".as_ptr(),
            rows: plugin_rows.as_ptr(),
            count: 1,
        },
        AstralSectionSpec {
            title: c"Developer".as_ptr(),
            rows: developer_rows.as_ptr(),
            count: 3,
        },
    ];
    let page = AstralPageSpec {
        title: c"astral".as_ptr(),
        sections: sections.as_ptr(),
        count: 2,
        ..zeroed()
    };

    let line = pushed(&page);
    assert_eq!(astral_page_depth(), 1);
    for expected in [
        "\"complete\":true",
        "[3,5,[6,100,2046820608]]",
        "[2,5,[[252,3,2]]]",
        "[9,6,\"astral.back\"]",
        "[9,6,\"astral.row.plugin.dev.astral.tint\"]",
        "[9,6,\"astral.switch.plugin.dev.astral.tint\"]",
        "[9,6,\"astral.switch.style-test\"]",
        "[414,6,\"switch\"]",
        "[90,4,4283983346]",
        "[90,3,520093696]",
        "[535,5,28]",
        "[535,5,0]",
        "[499,6,{\"n\":14",
        "[322,5,0.62]",
    ] {
        assert!(line.contains(expected), "{expected} in {line}");
    }
    assert!(!line.contains("[740,12"), "{line}");

    let line = pushed(&page);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[3,5,[6,100,2046820608,2047082752]]"), "{line}");
    assert!(line.contains("[2,5,[[252,3,3]]]"), "{line}");
    assert_eq!(astral_page_depth(), 2);
    let line = popped();
    assert!(line.contains("[2,5,[[252,3,2]]]"), "{line}");
    assert!(line.contains("[3,5,[6,100,2046820608]]"), "{line}");
    assert!(line.contains("[4,[2047082752,"), "{line}");
    assert_eq!(astral_page_depth(), 1);

    let flipped = [row(
        c"plugin.dev.astral.tint",
        c"Cyan Text",
        Some(c"res://ic_mana_puzzle_piece"),
        ROW_SWITCH,
    )];
    let refreshed_sections = [AstralSectionSpec {
        title: c"Plugins".as_ptr(),
        rows: flipped.as_ptr(),
        count: 1,
    }];
    let refreshed_page = AstralPageSpec {
        title: c"astral".as_ptr(),
        sections: refreshed_sections.as_ptr(),
        count: 1,
        ..zeroed()
    };
    let (result, bytes) = taken(|buffer| unsafe { astral_page_refresh(&refreshed_page, buffer) });
    assert_ne!(result, 0);
    let line = line_of(&bytes);
    assert!(line.contains("\"complete\":true"), "{line}");
    assert!(line.contains("[4,["), "{line}");
    assert!(line.contains("[90,3,520093696]"), "{line}");
    assert!(!line.contains("[90,4,4283983346]"), "{line}");

    let line = popped();
    assert!(line.contains("[2,5,[[252,3,1]]]"), "{line}");
    assert!(line.contains("[3,5,[6,100]]"), "{line}");
    assert!(line.contains("[4,[2046820608,"), "{line}");
    assert_eq!(astral_page_depth(), 0);

    pushed(&page);
    pushed(&page);
    let mut navigate = batch();
    navigate.children(5, &[6]);
    let line = line_of(&rewritten(&navigate));
    assert!(line.contains("[4,[2046820608,"), "{line}");
    assert!(line.contains("[4,[2047082752,"), "{line}");
    assert_eq!(astral_page_depth(), 0);
}

#[test]
fn wire_harness_scenarios() {
    let category = [row(c"general", c"astral", Some(c"res://astral_logo"), ROW_LINK)];
    unsafe { astral_wire_set_category(c"astral".as_ptr(), category.as_ptr(), category.len()) };
    child_edits_test();
    message_background_test();
    node_patch_test();
    composer_send_patch_test();
    late_prefix_patch_test();
    late_text_selectable_test();
    source_size_patch_test();
    within_patch_test();
    decoration_test();
    gradient_tag_test();
    relabel_test();
    recycled_author_test();
    palette_test();
    recolor_test();
    surface_tint_test();
    live_theme_test();
    if !cfg!(miri) {
        tracker_overflow_test();
    }
    list_row_test();
    composer_send_test();
    fade_overlay_test();
    tint_test();
    settings_overview_test();
    settings_pages_test();
    card_page_test();
    category_rows_test();
    profile_relabel_test();
    gradient_theme_test();
    assert_eq!(astral_wire_rewrite_failures(), 0);
    node_insert_test();
    picker_preview_insert_test();
    unsupported_version_test();
}
