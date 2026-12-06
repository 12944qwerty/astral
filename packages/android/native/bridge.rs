use std::collections::HashMap;
use std::sync::Mutex;

use astral_core::app::host::{Bridge, Reply, Request};
use jni::JavaVM;
use jni::objects::{GlobalRef, JClass, JObject, JStaticMethodID, JString, JValue, JValueOwned};
use jni::signature::{Primitive, ReturnType};
use jni::sys::jvalue;

#[cfg(target_os = "android")]
const LOG_INFO: core::ffi::c_int = 4;
const LOG_TAG: &core::ffi::CStr = c"astral";
const LOCAL_FRAME: i32 = 16;

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn __android_log_write(
        priority: core::ffi::c_int,
        tag: *const core::ffi::c_char,
        text: *const core::ffi::c_char,
    ) -> core::ffi::c_int;
}

#[cfg(target_os = "android")]
pub fn log(line: &str) {
    let Ok(text) = std::ffi::CString::new(line.replace('\0', " ")) else {
        return;
    };
    unsafe { __android_log_write(LOG_INFO, LOG_TAG.as_ptr(), text.as_ptr()) };
}

#[cfg(not(target_os = "android"))]
pub fn log(line: &str) {
    eprintln!("{}: {line}", LOG_TAG.to_string_lossy());
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Deliver,
    DiscordRequest,
    ExportBackup,
    ImportBackup,
    OpenReport,
    RefreshEmoji,
    ShowAlert,
    TriggerHaptic,
    CopyText,
    PickFile,
    CancelFilePick,
    OpenWebAuth,
    CancelWebAuth,
    EditText,
    RestartGatewaySession,
    PasteText,
    OpenUrl,
    Notify,
    Speak,
    SetAudioRate,
    ShareText,
    PickDate,
    EditMedia,
    PlaySound,
    StopAudio,
    DispatchGateway,
    SendGateway,
    PressNode,
    InsertComposerText,
    ShowConfirm,
    OpenSheet,
    UpdateSheet,
    CloseSheet,
    SyncChooseFolder,
    Announce,
    InvokeHost,
}

#[derive(Clone, Copy)]
enum Returns {
    Nothing,
    Flag,
    Text,
}

impl Method {
    const ALL: [Method; 36] = [
        Method::Deliver,
        Method::DiscordRequest,
        Method::ExportBackup,
        Method::ImportBackup,
        Method::OpenReport,
        Method::RefreshEmoji,
        Method::ShowAlert,
        Method::TriggerHaptic,
        Method::CopyText,
        Method::PickFile,
        Method::CancelFilePick,
        Method::OpenWebAuth,
        Method::CancelWebAuth,
        Method::EditText,
        Method::RestartGatewaySession,
        Method::PasteText,
        Method::OpenUrl,
        Method::Notify,
        Method::Speak,
        Method::SetAudioRate,
        Method::ShareText,
        Method::PickDate,
        Method::EditMedia,
        Method::PlaySound,
        Method::StopAudio,
        Method::DispatchGateway,
        Method::SendGateway,
        Method::PressNode,
        Method::InsertComposerText,
        Method::ShowConfirm,
        Method::OpenSheet,
        Method::UpdateSheet,
        Method::CloseSheet,
        Method::SyncChooseFolder,
        Method::Announce,
        Method::InvokeHost,
    ];

    const fn name(self) -> &'static str {
        match self {
            Method::Deliver => "deliver",
            Method::DiscordRequest => "discordRequest",
            Method::ExportBackup => "exportBackup",
            Method::ImportBackup => "importBackup",
            Method::OpenReport => "openReport",
            Method::RefreshEmoji => "refreshEmoji",
            Method::ShowAlert => "showAlert",
            Method::TriggerHaptic => "triggerHaptic",
            Method::Announce => "announce",
            Method::InvokeHost => "invokeHost",
            Method::CopyText => "copyText",
            Method::PickFile => "pickFile",
            Method::CancelFilePick => "cancelFilePick",
            Method::OpenWebAuth => "openWebAuth",
            Method::CancelWebAuth => "cancelWebAuth",
            Method::EditText => "editText",
            Method::RestartGatewaySession => "restartGatewaySession",
            Method::PasteText => "pasteText",
            Method::OpenUrl => "openURL",
            Method::Notify => "notify",
            Method::Speak => "speak",
            Method::SetAudioRate => "setAudioRate",
            Method::ShareText => "shareText",
            Method::PickDate => "pickDate",
            Method::EditMedia => "editMedia",
            Method::PlaySound => "playSound",
            Method::StopAudio => "stopAudio",
            Method::DispatchGateway => "dispatchGateway",
            Method::SendGateway => "sendGateway",
            Method::PressNode => "pressNode",
            Method::InsertComposerText => "insertComposerText",
            Method::ShowConfirm => "showConfirm",
            Method::OpenSheet => "openSheet",
            Method::UpdateSheet => "updateSheet",
            Method::CloseSheet => "closeSheet",
            Method::SyncChooseFolder => "syncChooseFolder",
        }
    }

    const fn signature(self) -> &'static str {
        match self {
            Method::Deliver => "([B)V",
            Method::DiscordRequest => "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            Method::ShowConfirm => {
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"
            }
            Method::PickFile | Method::OpenSheet | Method::UpdateSheet | Method::EditMedia => {
                "(JLjava/lang/String;)V"
            }
            Method::CancelFilePick | Method::CancelWebAuth | Method::CloseSheet => "(J)V",
            Method::ExportBackup
            | Method::ImportBackup
            | Method::RefreshEmoji
            | Method::RestartGatewaySession
            | Method::SyncChooseFolder
            | Method::StopAudio => "()V",
            Method::OpenReport
            | Method::TriggerHaptic
            | Method::Announce
            | Method::CopyText
            | Method::OpenUrl
            | Method::DispatchGateway
            | Method::SendGateway => "(Ljava/lang/String;)V",
            Method::ShowAlert => "(Ljava/lang/String;Ljava/lang/String;)V",
            Method::OpenWebAuth | Method::Notify | Method::Speak | Method::PlaySound => {
                "(JLjava/lang/String;Ljava/lang/String;)V"
            }
            Method::EditText => "(JLjava/lang/String;Ljava/lang/String;I)V",
            Method::PasteText => "()Ljava/lang/String;",
            Method::SetAudioRate => "(J)Z",
            Method::ShareText => "(Ljava/lang/String;)Z",
            Method::InvokeHost => "([B)Z",
            Method::PickDate => "(JLjava/lang/String;Ljava/lang/String;JJJ)V",
            Method::PressNode => "(Ljava/lang/String;ZJ)Z",
            Method::InsertComposerText => "(Ljava/lang/String;Z)Z",
        }
    }

    const fn required(self) -> bool {
        !matches!(
            self,
            Method::DispatchGateway
                | Method::SendGateway
                | Method::SetAudioRate
                | Method::ShareText
                | Method::PickDate
                | Method::EditMedia
                | Method::PressNode
                | Method::InsertComposerText
                | Method::ShowConfirm
                | Method::OpenSheet
                | Method::UpdateSheet
                | Method::CloseSheet
                | Method::SyncChooseFolder
                | Method::Announce
                | Method::InvokeHost
        )
    }

    const fn returns(self) -> Returns {
        match self {
            Method::PressNode
            | Method::InsertComposerText
            | Method::ShareText
            | Method::InvokeHost => Returns::Flag,
            Method::PasteText => Returns::Text,
            _ => Returns::Nothing,
        }
    }
}

pub enum Argument<'a> {
    Text(&'a str),
    Long(i64),
    Int(i32),
    Flag(bool),
    Bytes(&'a [u8]),
}

enum Returned {
    Failed,
    Nothing,
    Flag(bool),
    Text(Option<String>),
}

pub struct JniBridge {
    vm: JavaVM,
    class: GlobalRef,
    methods: HashMap<Method, JStaticMethodID>,
    calls: Mutex<()>,
}

impl JniBridge {
    pub fn new(
        vm: JavaVM,
        class: GlobalRef,
        methods: HashMap<Method, JStaticMethodID>,
    ) -> JniBridge {
        JniBridge {
            vm,
            class,
            methods,
            calls: Mutex::new(()),
        }
    }

    pub fn resolve(
        env: &mut jni::JNIEnv,
        class: &JClass,
    ) -> Option<HashMap<Method, JStaticMethodID>> {
        let mut methods = HashMap::new();
        for method in Method::ALL {
            match env.get_static_method_id(class, method.name(), method.signature()) {
                Ok(id) => {
                    methods.insert(method, id);
                }
                Err(_) => {
                    let _ = env.exception_clear();
                    if method.required() {
                        return None;
                    }
                }
            }
        }
        Some(methods)
    }

    fn call(&self, method: Method, arguments: &[Argument]) -> Returned {
        let Some(id) = self.methods.get(&method).copied() else {
            return Returned::Failed;
        };
        let Ok(mut env) = self.vm.attach_current_thread() else {
            return Returned::Failed;
        };
        let outcome = env.with_local_frame(LOCAL_FRAME, |env| -> jni::errors::Result<Returned> {
            let mut objects: Vec<JObject> = Vec::with_capacity(arguments.len());
            for argument in arguments {
                match argument {
                    Argument::Text(text) => objects.push(JObject::from(env.new_string(text)?)),
                    Argument::Bytes(bytes) => {
                        objects.push(JObject::from(env.byte_array_from_slice(bytes)?))
                    }
                    _ => objects.push(JObject::null()),
                }
            }
            let values: Vec<jvalue> = arguments
                .iter()
                .zip(&objects)
                .map(|(argument, object)| match argument {
                    Argument::Text(_) | Argument::Bytes(_) => JValue::Object(object).as_jni(),
                    Argument::Long(value) => JValue::Long(*value).as_jni(),
                    Argument::Int(value) => JValue::Int(*value).as_jni(),
                    Argument::Flag(value) => JValue::Bool(u8::from(*value)).as_jni(),
                })
                .collect();
            let class = JClass::from(env.new_local_ref(self.class.as_obj())?);
            let returns = method.returns();
            let kind = match returns {
                Returns::Nothing => ReturnType::Primitive(Primitive::Void),
                Returns::Flag => ReturnType::Primitive(Primitive::Boolean),
                Returns::Text => ReturnType::Object,
            };
            let result = unsafe { env.call_static_method_unchecked(&class, id, kind, &values) };
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Ok(Returned::Failed);
            }
            let Ok(result) = result else {
                return Ok(Returned::Failed);
            };
            Ok(convert(env, returns, result))
        });
        outcome.unwrap_or(Returned::Failed)
    }

    fn locked(&self, method: Method, arguments: &[Argument]) -> Returned {
        let _held = self
            .calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.call(method, arguments)
    }
}

fn convert(env: &mut jni::JNIEnv, returns: Returns, result: JValueOwned) -> Returned {
    match returns {
        Returns::Nothing => Returned::Nothing,
        Returns::Flag => Returned::Flag(result.z().unwrap_or(false)),
        Returns::Text => {
            let object = result.l().unwrap_or_else(|_| JObject::null());
            if object.is_null() {
                return Returned::Text(None);
            }
            let text = JString::from(object);
            Returned::Text(env.get_string(&text).ok().map(String::from))
        }
    }
}

fn succeeded(returned: &Returned) -> Reply {
    Reply::Flag(!matches!(returned, Returned::Failed))
}

fn into_reply(returned: Returned) -> Reply {
    match returned {
        Returned::Failed => Reply::Flag(false),
        Returned::Nothing => Reply::Done,
        Returned::Flag(flag) => Reply::Flag(flag),
        Returned::Text(text) => Reply::Text(text),
    }
}

fn java_value<T>(
    env: &mut jni::JNIEnv,
    operation: &str,
    outcome: jni::errors::Result<T>,
) -> Option<T> {
    match outcome {
        Ok(value) => Some(value),
        Err(error) => {
            let described = crate::java::describe_failure(env, &error);
            log(&format!("Failed to {operation}: {described}"));
            None
        }
    }
}

impl JniBridge {
    fn vm_handle(&self) -> Option<JavaVM> {
        unsafe { JavaVM::from_raw(self.vm.get_java_vm_pointer()) }.ok()
    }

    fn with_env<T>(&self, work: impl FnOnce(&mut jni::JNIEnv) -> T) -> Option<T> {
        let mut env = self.vm.attach_current_thread().ok()?;
        Some(work(&mut env))
    }

    fn flag_from(&self, work: impl FnOnce(&mut jni::JNIEnv) -> jni::errors::Result<bool>) -> Reply {
        let flag = self.with_env(|env| {
            let outcome = work(env);
            java_value(env, "answer a host request", outcome)
        });
        Reply::Flag(flag.flatten().unwrap_or(false))
    }

    pub fn invoke_host(&self, frame: &[u8]) -> bool {
        matches!(
            self.call(Method::InvokeHost, &[Argument::Bytes(frame)]),
            Returned::Flag(true)
        )
    }
}

impl Bridge for JniBridge {
    fn deliver(&self, bytes: &[u8]) {
        self.call(Method::Deliver, &[Argument::Bytes(bytes)]);
    }

    fn log(&self, line: &str) {
        log(line);
    }

    fn request(&self, request: Request) -> Reply {
        match request {
            Request::ShowAlert { title, message } => into_reply(self.locked(
                Method::ShowAlert,
                &[Argument::Text(title), Argument::Text(message)],
            )),
            Request::ShowTooltip { text } => {
                Reply::Flag(crate::tooltips::show(&self.vm, text.to_owned()))
            }
            Request::Announce { text } => {
                succeeded(&self.locked(Method::Announce, &[Argument::Text(text)]))
            }
            Request::ReadSecret { name } => Reply::Text(
                self.with_env(|env| crate::plugin_secrets::read(env, name))
                    .flatten(),
            ),
            Request::WriteSecret { name, value } => Reply::Flag(
                self.with_env(|env| crate::plugin_secrets::write(env, name, value))
                    .unwrap_or(false),
            ),
            Request::TriggerHaptic { strength } => {
                succeeded(&self.locked(Method::TriggerHaptic, &[Argument::Text(strength)]))
            }
            Request::WriteClipboard { value } => {
                succeeded(&self.locked(Method::CopyText, &[Argument::Text(value)]))
            }
            Request::ReadClipboard => into_reply(self.locked(Method::PasteText, &[])),
            Request::OpenUrl { url } => {
                succeeded(&self.locked(Method::OpenUrl, &[Argument::Text(url)]))
            }
            Request::Notify {
                delay_ms,
                title,
                payload,
            } => succeeded(&self.locked(
                Method::Notify,
                &[
                    Argument::Long(delay_ms),
                    Argument::Text(title),
                    Argument::Text(payload),
                ],
            )),
            Request::Speak {
                rate_permille,
                text,
                language,
            } => succeeded(&self.locked(
                Method::Speak,
                &[
                    Argument::Long(rate_permille),
                    Argument::Text(text),
                    Argument::Text(language),
                ],
            )),
            Request::PlaySound {
                volume_permille,
                path,
            } => succeeded(&self.locked(
                Method::PlaySound,
                &[
                    Argument::Long(volume_permille),
                    Argument::Text(path),
                    Argument::Text(""),
                ],
            )),
            Request::StopAudio => into_reply(self.locked(Method::StopAudio, &[])),
            Request::WebAuth {
                request,
                url,
                callback_url,
            } => succeeded(&self.locked(
                Method::OpenWebAuth,
                &[
                    Argument::Long(signed(request)),
                    Argument::Text(url),
                    Argument::Text(callback_url),
                ],
            )),
            Request::CancelWebAuth { request } => {
                into_reply(self.locked(Method::CancelWebAuth, &[Argument::Long(signed(request))]))
            }
            Request::Confirm { request, spec } => {
                let confirm = ConfirmText::from_spec(spec);
                succeeded(&self.locked(
                    Method::ShowConfirm,
                    &[
                        Argument::Long(signed(request)),
                        Argument::Text(&confirm.title),
                        Argument::Text(&confirm.message),
                        Argument::Text(&confirm.confirm),
                        Argument::Text(&confirm.cancel),
                        Argument::Text(&confirm.image),
                    ],
                ))
            }
            Request::OpenSheet { sheet, spec } => succeeded(&self.locked(
                Method::OpenSheet,
                &[Argument::Long(signed(sheet)), Argument::Text(spec)],
            )),
            Request::UpdateSheet { sheet, spec } => into_reply(self.locked(
                Method::UpdateSheet,
                &[Argument::Long(signed(sheet)), Argument::Text(spec)],
            )),
            Request::CloseSheet { sheet } => {
                into_reply(self.locked(Method::CloseSheet, &[Argument::Long(signed(sheet))]))
            }
            Request::PickFile {
                request,
                extensions,
            } => succeeded(&self.locked(
                Method::PickFile,
                &[Argument::Long(signed(request)), Argument::Text(extensions)],
            )),
            Request::CancelFilePick { request } => {
                into_reply(self.locked(Method::CancelFilePick, &[Argument::Long(signed(request))]))
            }
            Request::FetchPickedMedia { limit } => {
                if let Some(vm) = self.vm_handle() {
                    crate::media_store::fetch_picked(vm, signed(limit));
                }
                Reply::Done
            }
            Request::PressNode {
                identifier,
                prefix,
                after,
            } => into_reply(self.call(
                Method::PressNode,
                &[
                    Argument::Text(identifier),
                    Argument::Flag(prefix),
                    Argument::Long(after),
                ],
            )),
            Request::InsertComposerText { text, replace } => into_reply(self.call(
                Method::InsertComposerText,
                &[Argument::Text(text), Argument::Flag(replace)],
            )),
            Request::DispatchGateway { message } | Request::InjectGateway { message } => {
                succeeded(&self.locked(Method::DispatchGateway, &[Argument::Text(message)]))
            }
            Request::SendGateway { message } => {
                succeeded(&self.locked(Method::SendGateway, &[Argument::Text(message)]))
            }
            Request::RefreshEmoji | Request::RefreshDecorations => {
                into_reply(self.locked(Method::RefreshEmoji, &[]))
            }
            Request::OpenReport { text, .. } => {
                into_reply(self.locked(Method::OpenReport, &[Argument::Text(text)]))
            }
            Request::ExportBackup => into_reply(self.locked(Method::ExportBackup, &[])),
            Request::ImportBackup => into_reply(self.locked(Method::ImportBackup, &[])),
            Request::RestartGatewaySession => {
                into_reply(self.locked(Method::RestartGatewaySession, &[]))
            }
            Request::EditText {
                request,
                title,
                value,
                maximum,
            } => succeeded(&self.locked(
                Method::EditText,
                &[
                    Argument::Long(signed(request)),
                    Argument::Text(title),
                    Argument::Text(value),
                    Argument::Int(maximum),
                ],
            )),
            Request::EnvironmentFacts => {
                let platform = self.with_env(crate::environment_facts::collect);
                Reply::Text(Some(crate::facts::merge(
                    platform.as_deref().unwrap_or("{}"),
                )))
            }
            Request::DiscordRequest {
                request,
                method,
                path,
                body,
            } => into_reply(self.locked(
                Method::DiscordRequest,
                &[
                    Argument::Long(signed(request)),
                    Argument::Text(method),
                    Argument::Text(path),
                    Argument::Text(body),
                ],
            )),
            Request::SyncFolderName => {
                Reply::Text(self.with_env(crate::sync_folder::name).flatten())
            }
            Request::SyncChooseFolder => into_reply(self.locked(Method::SyncChooseFolder, &[])),
            Request::SyncForgetFolder => {
                self.with_env(crate::sync_folder::forget);
                Reply::Done
            }
            Request::SyncRead => Reply::Text(self.with_env(crate::sync_folder::read).flatten()),
            Request::Screen => Reply::Text(self.with_env(crate::screen_geometry::screen).flatten()),
            Request::SyncWrite { contents } => Reply::Flag(
                self.with_env(|env| crate::sync_folder::write(env, contents))
                    .unwrap_or(false),
            ),
            Request::EditMedia { request, url } => succeeded(&self.locked(
                Method::EditMedia,
                &[Argument::Long(signed(request)), Argument::Text(url)],
            )),
            Request::PickDate { request, spec } => {
                let date = DateSpec::from_spec(spec);
                succeeded(&self.locked(
                    Method::PickDate,
                    &[
                        Argument::Long(signed(request)),
                        Argument::Text(&date.title),
                        Argument::Text(&date.mode),
                        Argument::Long(date.initial),
                        Argument::Long(date.minimum),
                        Argument::Long(date.maximum),
                    ],
                ))
            }
            Request::KeepAwake { on } => {
                self.flag_from(|env| crate::window_controls::keep_awake(env, on))
            }
            Request::FpsOverlay { on } => self.flag_from(|env| crate::fps_overlay::show(env, on)),
            Request::SetCutout { visible } => {
                self.flag_from(|env| crate::cutout_overlay::set_enabled(env, visible))
            }
            Request::ShareText { text } => {
                into_reply(self.locked(Method::ShareText, &[Argument::Text(text)]))
            }
            Request::FileSavedMedia { album, since_ms } => {
                let filed = self.vm_handle().is_some_and(|vm| {
                    crate::media_store::file_saved(vm, album.to_owned(), since_ms)
                });
                Reply::Flag(filed)
            }
            Request::MeasureText {
                text,
                size_permille,
                weight,
            } => Reply::Text(
                self.with_env(|env| {
                    let measured =
                        crate::window_controls::measure_text(env, text, size_permille, weight);
                    java_value(env, "measure text", measured)
                })
                .flatten(),
            ),
            Request::SetAudioRate { rate_permille } => {
                into_reply(self.locked(Method::SetAudioRate, &[Argument::Long(rate_permille)]))
            }
            Request::PictureInPicture { width, height } => self.flag_from(|env| {
                crate::picture_in_picture::enter(env, signed(width), signed(height))
            }),
            Request::AppIcons
            | Request::SetAppIcon { .. }
            | Request::KeepAlive { .. }
            | Request::OfferPick { .. }
            | Request::DismissSheets
            | Request::RefreshSettings => Reply::Unsupported,
        }
    }
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

const NO_DATE: i64 = i64::MIN;

struct ConfirmText {
    title: String,
    message: String,
    confirm: String,
    cancel: String,
    image: String,
}

fn spec_text(spec: &serde_json::Value, field: &str, fallback: &str) -> String {
    spec[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

impl ConfirmText {
    fn from_spec(spec: &str) -> ConfirmText {
        let spec: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
        let details = spec["details"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|detail| detail["text"].as_str())
            .filter(|text| !text.is_empty())
            .map(|text| format!("\u{2022} {text}"))
            .collect::<Vec<_>>()
            .join("\n");
        let message = [
            spec_text(&spec, "subtitle", ""),
            spec_text(&spec, "message", ""),
            details,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
        ConfirmText {
            title: spec_text(&spec, "title", ""),
            message,
            confirm: spec_text(&spec, "confirm", "OK"),
            cancel: spec_text(&spec, "cancel", "Cancel"),
            image: spec_text(&spec, "image", ""),
        }
    }
}

struct DateSpec {
    title: String,
    mode: String,
    initial: i64,
    minimum: i64,
    maximum: i64,
}

impl DateSpec {
    fn from_spec(spec: &str) -> DateSpec {
        let spec: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
        let moment = |field: &str| spec[field].as_i64().unwrap_or(NO_DATE);
        DateSpec {
            title: spec_text(&spec, "title", ""),
            mode: spec_text(&spec, "mode", "date"),
            initial: moment("initial"),
            minimum: moment("minimum"),
            maximum: moment("maximum"),
        }
    }
}
