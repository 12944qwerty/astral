#![allow(clippy::missing_safety_doc)]

use workspace_hack as _;

#[cfg(target_os = "ios")]
mod access_gate;
mod bridge;
#[cfg(target_vendor = "apple")]
mod facts;
#[cfg(target_os = "ios")]
mod objc;
mod shapes;
mod text;

use astral_core::app::{self, pressable::Pressable};

pub use crate::bridge::{
    AstralBridge, AstralReply, AstralReplyKind, AstralRequest, AstralRequestKind,
};
pub use crate::text::{AstralOwned, AstralText};

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum AstralPressable {
    Ignored,
    Slider,
    Navigator,
    Inserted,
    MessageAction,
}

impl AstralPressable {
    const fn of(pressable: Pressable) -> Self {
        match pressable {
            Pressable::Ignored => AstralPressable::Ignored,
            Pressable::Slider => AstralPressable::Slider,
            Pressable::Navigator => AstralPressable::Navigator,
            Pressable::Inserted => AstralPressable::Inserted,
            Pressable::MessageAction => AstralPressable::MessageAction,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_attach(bridge: AstralBridge) {
    bridge::attach(bridge);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_start_wire_tracking() {
    app::prepare_wire_tracking();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_free(owned: AstralOwned) {
    owned.release();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_plugins() -> AstralOwned {
    AstralOwned::text(app::plugins())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_pick_expression(identifier: AstralText) -> bool {
    astral_core::lua::host::events::pick_expression(&identifier.text())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_ios_hook_points(
    path: AstralText,
    build: AstralText,
    ops_arrived: *mut u64,
    host_call: *mut u64,
) -> bool {
    let Some((ops, host)) =
        app::hook_cache::hook_points(std::path::Path::new(&path.text()), &build.text())
    else {
        return false;
    };
    let (Some(ops_out), Some(host_out)) = (unsafe { ops_arrived.as_mut() }, unsafe {
        host_call.as_mut()
    }) else {
        return false;
    };
    *ops_out = ops;
    *host_out = host;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_remember_hook_points(
    path: AstralText,
    build: AstralText,
    ops_arrived: u64,
    host_call: u64,
) -> bool {
    app::hook_cache::remember_hook_points(
        std::path::Path::new(&path.text()),
        &build.text(),
        ops_arrived,
        host_call,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_hook_flag(path: AstralText, key: AstralText) -> bool {
    app::hook_cache::flag(std::path::Path::new(&path.text()), &key.text())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_set_hook_flag(path: AstralText, key: AstralText) -> bool {
    app::hook_cache::set_flag(std::path::Path::new(&path.text()), &key.text())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_pressable(identifier: AstralText) -> AstralPressable {
    AstralPressable::of(app::pressable::pressable(&identifier.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_press(identifier: AstralText) -> bool {
    app::pressable::press(&identifier.text())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_sheet_event(
    sheet: u64,
    action: AstralText,
    value: AstralText,
    closed: bool,
) {
    app::sheet_event(sheet, action.text(), value.text(), closed);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_media_edit(request: u64, saved: bool) {
    app::complete_media_edit(request, saved);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_date(request: u64, picked: i64, chosen: bool) {
    app::complete_date(request, chosen.then_some(picked));
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_confirm(request: u64, accepted: bool) {
    app::complete_confirm(request, accepted);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_web_auth(
    request: u64,
    url: AstralText,
    cookies: AstralText,
    error: AstralText,
) {
    app::complete_web_auth(
        request,
        url.optional(),
        cookies.optional(),
        error.optional(),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_file_pick(
    request: u64,
    name: AstralText,
    data: AstralText,
    error: AstralText,
) {
    let failure = error.optional();
    app::complete_file_pick(
        request,
        name.present().then(|| name.bytes()),
        data.present().then(|| data.bytes()),
        failure.as_deref(),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_sheet_input_changed(identifier: AstralText, text: AstralText) {
    app::sheet_input_changed(&identifier.text(), &text.text());
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_overlay_view_gone(identifier: AstralText) {
    app::overlay_view_gone(&identifier.text());
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_file_pick_at(
    request: u64,
    name: AstralText,
    path: AstralText,
) {
    app::complete_file_pick_at(request, &name.text(), &path.text());
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_complete_text_edit(request: u64, value: AstralText) {
    app::complete_text_edit(request, value.optional());
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_page_category() -> AstralOwned {
    AstralOwned::text(app::page_category())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_refresh_catalog(force: bool) {
    app::refresh_catalog(force);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_restart_softly() -> usize {
    app::restart_softly()
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_emoji_animated() -> bool {
    app::emoji_animated()
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_stop_list_reason(phoenix: AstralText) -> AstralOwned {
    AstralOwned::optional(app::stop_list_reason(&phoenix.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_developer_log(line: AstralText) {
    app::developer_log(&line.text());
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_pending_updates() -> AstralOwned {
    let updates = app::pending_updates();
    if updates.is_empty() {
        return AstralOwned::NONE;
    }
    AstralOwned::new(updates)
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_export_backup() -> AstralOwned {
    AstralOwned::text(app::export_backup())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_apply_backup(contents: AstralText) -> AstralOwned {
    AstralOwned::optional(app::apply_backup(&contents.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_decorations_pending() -> bool {
    app::decorations_pending()
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_refresh_settings() {
    app::refresh_settings();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_refresh_decorations() {
    app::refresh_decorations();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_navigator_slide(identifier: AstralText, fraction: f64) {
    astral_core::settings::navigator::slide(&identifier.text(), fraction);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_navigator_back() -> bool {
    astral_core::settings::navigator::back()
}
