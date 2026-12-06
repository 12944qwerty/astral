use std::collections::HashMap;
use std::sync::Mutex;

use astral_core::app::host::{Bridge, Reply, Request};
use jni::JavaVM;
use jni::objects::{GlobalRef, JClass, JObject, JStaticMethodID, JValue, JValueOwned};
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
    RefreshEmoji,
    PickFile,
    CancelFilePick,
    OpenWebAuth,
    CancelWebAuth,
    RestartGatewaySession,
    DispatchGateway,
    SendGateway,
    OpenSheet,
    UpdateSheet,
    CloseSheet,
    SyncChooseFolder,
    InvokeHost,
}

#[derive(Clone, Copy)]
enum Returns {
    Nothing,
    Flag,
}

impl Method {
    const ALL: [Method; 17] = [
        Method::Deliver,
        Method::DiscordRequest,
        Method::ExportBackup,
        Method::ImportBackup,
        Method::RefreshEmoji,
        Method::PickFile,
        Method::CancelFilePick,
        Method::OpenWebAuth,
        Method::CancelWebAuth,
        Method::RestartGatewaySession,
        Method::DispatchGateway,
        Method::SendGateway,
        Method::OpenSheet,
        Method::UpdateSheet,
        Method::CloseSheet,
        Method::SyncChooseFolder,
        Method::InvokeHost,
    ];

    const fn name(self) -> &'static str {
        match self {
            Method::Deliver => "deliver",
            Method::DiscordRequest => "discordRequest",
            Method::ExportBackup => "exportBackup",
            Method::ImportBackup => "importBackup",
            Method::RefreshEmoji => "refreshEmoji",
            Method::InvokeHost => "invokeHost",
            Method::PickFile => "pickFile",
            Method::CancelFilePick => "cancelFilePick",
            Method::OpenWebAuth => "openWebAuth",
            Method::CancelWebAuth => "cancelWebAuth",
            Method::RestartGatewaySession => "restartGatewaySession",
            Method::DispatchGateway => "dispatchGateway",
            Method::SendGateway => "sendGateway",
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
            Method::PickFile | Method::OpenSheet | Method::UpdateSheet => "(JLjava/lang/String;)V",
            Method::CancelFilePick | Method::CancelWebAuth | Method::CloseSheet => "(J)V",
            Method::ExportBackup
            | Method::ImportBackup
            | Method::RefreshEmoji
            | Method::RestartGatewaySession
            | Method::SyncChooseFolder => "()V",
            Method::DispatchGateway | Method::SendGateway => "(Ljava/lang/String;)V",
            Method::OpenWebAuth => "(JLjava/lang/String;Ljava/lang/String;)V",
            Method::InvokeHost => "([B)Z",
        }
    }

    const fn required(self) -> bool {
        !matches!(
            self,
            Method::DispatchGateway
                | Method::SendGateway
                | Method::OpenSheet
                | Method::UpdateSheet
                | Method::CloseSheet
                | Method::SyncChooseFolder
                | Method::InvokeHost
        )
    }

    const fn returns(self) -> Returns {
        match self {
            Method::InvokeHost => Returns::Flag,
            _ => Returns::Nothing,
        }
    }
}

pub enum Argument<'a> {
    Text(&'a str),
    Long(i64),
    Bytes(&'a [u8]),
}

#[derive(Clone, Copy)]
enum Returned {
    Failed,
    Nothing,
    Flag(bool),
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
                })
                .collect();
            let class = JClass::from(env.new_local_ref(self.class.as_obj())?);
            let returns = method.returns();
            let kind = match returns {
                Returns::Nothing => ReturnType::Primitive(Primitive::Void),
                Returns::Flag => ReturnType::Primitive(Primitive::Boolean),
            };
            let result = unsafe { env.call_static_method_unchecked(&class, id, kind, &values) };
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Ok(Returned::Failed);
            }
            let Ok(result) = result else {
                return Ok(Returned::Failed);
            };
            Ok(convert(returns, result))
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

fn convert(returns: Returns, result: JValueOwned) -> Returned {
    match returns {
        Returns::Nothing => Returned::Nothing,
        Returns::Flag => Returned::Flag(result.z().unwrap_or(false)),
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

    fn run(&self, work: impl FnOnce(&mut jni::JNIEnv) -> jni::errors::Result<()>) -> Reply {
        self.flag_from(|env| work(env).map(|()| true))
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
            Request::ShowAlert { title, message } => {
                self.run(|env| crate::dialogs::alert(env, title.to_owned(), message.to_owned()))
            }
            Request::ShowTooltip { text } => {
                Reply::Flag(crate::tooltips::show(&self.vm, text.to_owned()))
            }
            Request::Announce { text } => {
                self.run(|env| crate::system_actions::announce(env, text.to_owned()))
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
                self.run(|env| crate::system_actions::trigger_haptic(env, strength))
            }
            Request::WriteClipboard { value } => {
                self.run(|env| crate::system_actions::copy_text(env, value.to_owned()))
            }
            Request::ReadClipboard => Reply::Text(
                self.with_env(|env| {
                    let pasted = crate::system_actions::paste_text(env);
                    java_value(env, "read the clipboard", pasted)
                })
                .flatten()
                .flatten(),
            ),
            Request::OpenUrl { url } => {
                self.run(|env| crate::system_actions::open_url(env, url.to_owned()))
            }
            Request::Notify {
                delay_ms,
                title,
                payload,
            } => self
                .run(|env| crate::notifications::notify(env, delay_ms, title.to_owned(), payload)),
            Request::Speak {
                rate_permille,
                text,
                language,
            } => self.run(|env| {
                crate::audio::speak(env, rate_permille, text.to_owned(), language.to_owned())
            }),
            Request::PlaySound {
                volume_permille,
                path,
            } => self.run(|env| crate::audio::play_sound(env, volume_permille, path.to_owned())),
            Request::StopAudio => {
                self.run(crate::audio::stop);
                Reply::Done
            }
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
            Request::Confirm { request, spec } => self.run(|env| {
                crate::dialogs::confirm(env, request, crate::dialogs::ConfirmText::from_spec(spec))
            }),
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
            } => self.flag_from(|env| {
                crate::system_actions::press_node(env, identifier.to_owned(), prefix, after)
            }),
            Request::InsertComposerText { text, replace } => self.flag_from(|env| {
                crate::system_actions::insert_composer_text(env, text.to_owned(), replace)
            }),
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
                self.run(|env| crate::system_actions::open_report(env, text.to_owned()));
                Reply::Done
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
            } => self.run(|env| {
                crate::dialogs::edit_text(env, request, title.to_owned(), value.to_owned(), maximum)
            }),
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
            Request::EditMedia { request, url } => match self.vm_handle() {
                Some(vm) => {
                    crate::media_editor::edit(vm, request, url.to_owned());
                    Reply::Flag(true)
                }
                None => Reply::Flag(false),
            },
            Request::PickDate { request, spec } => self.run(|env| {
                crate::dialogs::pick_date(env, request, crate::dialogs::DateSpec::from_spec(spec))
            }),
            Request::KeepAwake { on } => {
                self.flag_from(|env| crate::window_controls::keep_awake(env, on))
            }
            Request::FpsOverlay { on } => self.flag_from(|env| crate::fps_overlay::show(env, on)),
            Request::SetCutout { visible } => {
                self.flag_from(|env| crate::cutout_overlay::set_enabled(env, visible))
            }
            Request::ShareText { text } => {
                self.flag_from(|env| crate::system_actions::share_text(env, text))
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
            Request::SetAudioRate { .. } => Reply::Flag(false),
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
