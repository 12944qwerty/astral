use std::sync::Arc;

use astral_core::app::host::{Bridge, Reply, Request};

use crate::text::AstralText;

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum AstralRequestKind {
    ShowAlert,
    ShowTooltip,
    TriggerHaptic,
    WriteClipboard,
    ReadClipboard,
    OpenUrl,
    Notify,
    Speak,
    PlaySound,
    StopAudio,
    WebAuth,
    CancelWebAuth,
    Confirm,
    OpenSheet,
    UpdateSheet,
    CloseSheet,
    PickFile,
    CancelFilePick,
    FetchPickedMedia,
    PressNode,
    InsertComposerText,
    DispatchGateway,
    RefreshEmoji,
    OpenReport,
    ExportBackup,
    ImportBackup,
    RestartGatewaySession,
    EditText,
    EnvironmentFacts,
    DiscordRequest,
    KeepAlive,
    OfferPick,
    DismissSheets,
    PictureInPicture,
    SetAudioRate,
    RefreshDecorations,
    RefreshSettings,
    InjectGateway,
    AppIcons,
    SetAppIcon,
    SyncFolderName,
    SyncChooseFolder,
    SyncForgetFolder,
    SyncRead,
    SyncWrite,
    KeepAwake,
    FpsOverlay,
    ShareText,
    MeasureText,
    PickDate,
    EditMedia,
    Announce,
    ReadSecret,
    WriteSecret,
    SendGateway,
    FileSavedMedia,
    SetCutout,
}

#[repr(C)]
pub struct AstralRequest {
    pub kind: AstralRequestKind,
    pub identifier: u64,
    pub number: i64,
    pub flag: bool,
    pub first: AstralText,
    pub second: AstralText,
    pub third: AstralText,
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AstralReplyKind {
    Done,
    Flag,
    Text,
    Bytes,
    Unsupported,
}

#[repr(C)]
pub struct AstralReply {
    pub kind: AstralReplyKind,
    pub flag: bool,
    pub bytes: *mut u8,
    pub length: usize,
}

pub type AstralDeliver = unsafe extern "C" fn(bytes: *const u8, length: usize);
pub type AstralHandle = unsafe extern "C" fn(request: *const AstralRequest) -> AstralReply;
pub type AstralLog = unsafe extern "C" fn(line: AstralText);
pub type AstralWireLock = unsafe extern "C" fn();

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AstralBridge {
    pub deliver: AstralDeliver,
    pub handle: AstralHandle,
    pub log: AstralLog,
    pub lock_wire: AstralWireLock,
    pub unlock_wire: AstralWireLock,
}

struct Outgoing<'a> {
    kind: AstralRequestKind,
    identifier: u64,
    number: i64,
    flag: bool,
    texts: [&'a [u8]; 3],
}

impl<'a> Outgoing<'a> {
    fn new(kind: AstralRequestKind) -> Outgoing<'a> {
        Outgoing {
            kind,
            identifier: 0,
            number: 0,
            flag: false,
            texts: [&[], &[], &[]],
        }
    }

    fn identifier(mut self, identifier: u64) -> Outgoing<'a> {
        self.identifier = identifier;
        self
    }

    fn number(mut self, number: i64) -> Outgoing<'a> {
        self.number = number;
        self
    }

    fn flag(mut self, flag: bool) -> Outgoing<'a> {
        self.flag = flag;
        self
    }

    fn texts(mut self, texts: &[&'a str]) -> Outgoing<'a> {
        for (slot, text) in self.texts.iter_mut().zip(texts) {
            *slot = text.as_bytes();
        }
        self
    }

    fn data(mut self, data: &'a [u8]) -> Outgoing<'a> {
        self.texts[1] = data;
        self
    }

    fn request(&self) -> AstralRequest {
        let [first, second, third] = self.texts;
        AstralRequest {
            kind: self.kind,
            identifier: self.identifier,
            number: self.number,
            flag: self.flag,
            first: AstralText::of(first),
            second: AstralText::of(second),
            third: AstralText::of(third),
        }
    }
}

fn outgoing<'a>(request: &Request<'a>) -> Outgoing<'a> {
    use AstralRequestKind as Kind;
    match *request {
        Request::ShowAlert { title, message } => {
            Outgoing::new(Kind::ShowAlert).texts(&[title, message])
        }
        Request::ShowTooltip { text } => Outgoing::new(Kind::ShowTooltip).texts(&[text]),
        Request::TriggerHaptic { strength } => {
            Outgoing::new(Kind::TriggerHaptic).texts(&[strength])
        }
        Request::WriteClipboard { value } => Outgoing::new(Kind::WriteClipboard).texts(&[value]),
        Request::ReadClipboard => Outgoing::new(Kind::ReadClipboard),
        Request::OpenUrl { url } => Outgoing::new(Kind::OpenUrl).texts(&[url]),
        Request::AppIcons => Outgoing::new(Kind::AppIcons),
        Request::SetAppIcon { name } => Outgoing::new(Kind::SetAppIcon).texts(&[name]),
        Request::SyncFolderName => Outgoing::new(Kind::SyncFolderName),
        Request::SyncChooseFolder => Outgoing::new(Kind::SyncChooseFolder),
        Request::SyncForgetFolder => Outgoing::new(Kind::SyncForgetFolder),
        Request::SyncRead => Outgoing::new(Kind::SyncRead),
        Request::SyncWrite { contents } => Outgoing::new(Kind::SyncWrite).texts(&[contents]),
        Request::Notify {
            delay_ms,
            title,
            payload,
        } => Outgoing::new(Kind::Notify)
            .number(delay_ms)
            .texts(&[title, payload]),
        Request::Speak {
            rate_permille,
            text,
            language,
        } => Outgoing::new(Kind::Speak)
            .number(rate_permille)
            .texts(&[text, language]),
        Request::PlaySound {
            volume_permille,
            path,
        } => Outgoing::new(Kind::PlaySound)
            .number(volume_permille)
            .texts(&[path]),
        Request::StopAudio => Outgoing::new(Kind::StopAudio),
        Request::WebAuth {
            request,
            url,
            callback_url,
        } => Outgoing::new(Kind::WebAuth)
            .identifier(request)
            .texts(&[url, callback_url]),
        Request::CancelWebAuth { request } => {
            Outgoing::new(Kind::CancelWebAuth).identifier(request)
        }
        Request::Confirm { request, spec } => Outgoing::new(Kind::Confirm)
            .identifier(request)
            .texts(&[spec]),
        Request::OpenSheet { sheet, spec } => Outgoing::new(Kind::OpenSheet)
            .identifier(sheet)
            .texts(&[spec]),
        Request::UpdateSheet { sheet, spec } => Outgoing::new(Kind::UpdateSheet)
            .identifier(sheet)
            .texts(&[spec]),
        Request::CloseSheet { sheet } => Outgoing::new(Kind::CloseSheet).identifier(sheet),
        Request::PickFile {
            request,
            extensions,
        } => Outgoing::new(Kind::PickFile)
            .identifier(request)
            .texts(&[extensions]),
        Request::CancelFilePick { request } => {
            Outgoing::new(Kind::CancelFilePick).identifier(request)
        }
        Request::FetchPickedMedia { limit } => {
            Outgoing::new(Kind::FetchPickedMedia).identifier(limit)
        }
        Request::PressNode {
            identifier,
            prefix,
            after,
        } => Outgoing::new(Kind::PressNode)
            .flag(prefix)
            .number(after)
            .texts(&[identifier]),
        Request::InsertComposerText { text, replace } => Outgoing::new(Kind::InsertComposerText)
            .flag(replace)
            .texts(&[text]),
        Request::DispatchGateway { message } => {
            Outgoing::new(Kind::DispatchGateway).texts(&[message])
        }
        Request::SendGateway { message } => Outgoing::new(Kind::SendGateway).texts(&[message]),
        Request::RefreshEmoji => Outgoing::new(Kind::RefreshEmoji),
        Request::OpenReport { text, url } => Outgoing::new(Kind::OpenReport).texts(&[text, url]),
        Request::ExportBackup => Outgoing::new(Kind::ExportBackup),
        Request::ImportBackup => Outgoing::new(Kind::ImportBackup),
        Request::RestartGatewaySession => Outgoing::new(Kind::RestartGatewaySession),
        Request::EditText {
            request,
            title,
            value,
            maximum,
        } => Outgoing::new(Kind::EditText)
            .identifier(request)
            .number(i64::from(maximum))
            .texts(&[title, value]),
        Request::EnvironmentFacts => Outgoing::new(Kind::EnvironmentFacts),
        Request::DiscordRequest {
            request,
            method,
            path,
            body,
        } => Outgoing::new(Kind::DiscordRequest)
            .identifier(request)
            .texts(&[method, path, body]),
        Request::KeepAlive { on } => Outgoing::new(Kind::KeepAlive).flag(on),
        Request::OfferPick { name, data } => {
            Outgoing::new(Kind::OfferPick).texts(&[name]).data(data)
        }
        Request::DismissSheets => Outgoing::new(Kind::DismissSheets),
        Request::KeepAwake { on } => Outgoing::new(Kind::KeepAwake).flag(on),
        Request::FpsOverlay { on } => Outgoing::new(Kind::FpsOverlay).flag(on),
        Request::SetCutout { visible } => Outgoing::new(Kind::SetCutout).flag(visible),
        Request::PickDate { request, spec } => Outgoing::new(Kind::PickDate)
            .identifier(request)
            .texts(&[spec]),
        Request::EditMedia { request, url } => Outgoing::new(Kind::EditMedia)
            .identifier(request)
            .texts(&[url]),
        Request::ShareText { text } => Outgoing::new(Kind::ShareText).texts(&[text]),
        Request::FileSavedMedia { album, since_ms } => Outgoing::new(Kind::FileSavedMedia)
            .number(since_ms)
            .texts(&[album]),
        Request::MeasureText {
            text,
            size_permille,
            weight,
        } => Outgoing::new(Kind::MeasureText)
            .texts(&[text])
            .number(packed_size(
                size_permille.max(0) as u64,
                weight.max(0) as u64,
            )),
        Request::SetAudioRate { rate_permille } => {
            Outgoing::new(Kind::SetAudioRate).number(rate_permille)
        }
        Request::PictureInPicture { width, height } => {
            Outgoing::new(Kind::PictureInPicture).number(packed_size(width, height))
        }
        Request::RefreshDecorations => Outgoing::new(Kind::RefreshDecorations),
        Request::RefreshSettings => Outgoing::new(Kind::RefreshSettings),
        Request::InjectGateway { message } => Outgoing::new(Kind::InjectGateway).texts(&[message]),
        Request::Announce { text } => Outgoing::new(Kind::Announce).texts(&[text]),
        Request::ReadSecret { name } => Outgoing::new(Kind::ReadSecret).texts(&[name]),
        Request::WriteSecret { name, value } => {
            Outgoing::new(Kind::WriteSecret).texts(&[name, value])
        }
    }
}

fn adopt_bytes(reply: &AstralReply) -> Option<Vec<u8>> {
    if reply.bytes.is_null() {
        return None;
    }
    let copied = unsafe { core::slice::from_raw_parts(reply.bytes, reply.length) }.to_vec();
    unsafe { libc::free(reply.bytes.cast()) };
    Some(copied)
}

fn adopt(reply: &AstralReply) -> Reply {
    let bytes = adopt_bytes(reply);
    match reply.kind {
        AstralReplyKind::Done => Reply::Done,
        AstralReplyKind::Flag => Reply::Flag(reply.flag),
        AstralReplyKind::Text => {
            Reply::Text(bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
        }
        AstralReplyKind::Bytes => Reply::Bytes(bytes),
        AstralReplyKind::Unsupported => Reply::Unsupported,
    }
}

pub struct CallbackBridge(pub AstralBridge);

#[cfg(target_vendor = "apple")]
fn merged_facts(platform: &str) -> String {
    crate::facts::merge(platform)
}

#[cfg(not(target_vendor = "apple"))]
fn merged_facts(platform: &str) -> String {
    platform.to_owned()
}

impl Bridge for CallbackBridge {
    fn deliver(&self, bytes: &[u8]) {
        unsafe { (self.0.deliver)(bytes.as_ptr(), bytes.len()) };
    }

    fn request(&self, request: Request) -> Reply {
        let facts = matches!(request, Request::EnvironmentFacts);
        let outgoing = outgoing(&request).request();
        let reply = adopt(&unsafe { (self.0.handle)(&raw const outgoing) });
        match reply {
            Reply::Text(platform) if facts => {
                Reply::Text(Some(merged_facts(platform.as_deref().unwrap_or("{}"))))
            }
            reply => reply,
        }
    }

    fn log(&self, line: &str) {
        unsafe { (self.0.log)(AstralText::of(line.as_bytes())) };
    }
}

pub fn attach(bridge: AstralBridge) {
    astral_core::app::state::share_wire_lock(bridge.lock_wire, bridge.unlock_wire);
    astral_core::app::set_bridge(Arc::new(CallbackBridge(bridge)));
}

fn packed_size(width: u64, height: u64) -> i64 {
    let clamp = |value: u64| i64::try_from(value.min(u64::from(u32::MAX))).unwrap_or(0);
    (clamp(width) << 32) | clamp(height)
}
