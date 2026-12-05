#![allow(clippy::missing_safety_doc)]

use workspace_hack as _;

#[cfg(target_os = "ios")]
mod access_gate;
mod bridge;
#[cfg(target_vendor = "apple")]
mod facts;
#[cfg(target_os = "ios")]
mod objc;
mod text;

use astral_core::app;

pub use crate::bridge::{
    AstralBridge, AstralReply, AstralReplyKind, AstralRequest, AstralRequestKind,
};
pub use crate::text::{AstralOwned, AstralText};

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_attach(bridge: AstralBridge) {
    bridge::attach(bridge);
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
pub extern "C" fn astral_ios_developer_log(line: AstralText) {
    app::developer_log(&line.text());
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
pub extern "C" fn astral_ios_refresh_settings() {
    app::refresh_settings();
}
