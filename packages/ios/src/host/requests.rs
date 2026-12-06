use core::cell::RefCell;
use core::ffi::{CStr, c_void};
use core::ptr::NonNull;
use core::time::Duration;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Once, OnceLock};

use astral_core::app::{
    self,
    host::{Bridge, Reply, Request},
};
use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, DispatchTime, GlobalQueueIdentifier};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{Message, class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGRect, CGSize};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString, NSURL};
use objc2_ui_kit::UIEdgeInsets;
use serde_json::{Map, Value, json};

use crate::runtime::bridging::json_object;
use crate::runtime::shared::{Sendable, Shared};

const PERMILLE: f64 = 1000.0;
const SILENCE_SAMPLE_RATE: u32 = 8000;
const MAIN_WAIT: Duration = Duration::from_secs(1);
const AUDIO_RETRY: Duration = Duration::from_secs(1);
const CHANNELS_LINK: &str = "https://discord.com/channels/";
const APP_CHANNELS_LINK: &str = "discord://-/channels/";
const LINK_KEY: &str = "astral_link";
const REPLY_KEY: &str = "astral_reply";
const SECRETS_SERVICE: &str = "app.astral.plugin-secrets";
const ICON_PREFIX: &str = "Astral";
const BACKUP_FILE: &str = "astral-backup.toml";
const FILE_SCHEME: &str = "file://";
const VISIBLE_ALPHA: CGFloat = 0.01;
const GESTURE_ENDED: isize = 3;
const GESTURE_POSSIBLE: isize = 0;
const TOUCH_UP_INSIDE: usize = 1 << 6;
const BUTTON_TRAIT: u64 = 1;
const MIX_WITH_OTHERS: usize = 1;
const ALERT_SOUND_BADGE: usize = 7;
const NOT_DETERMINED: isize = 0;
const BOUNDARY_IMMEDIATE: isize = 0;
const WHEELS: isize = 1;
const MODE_TIME: isize = 0;
const MODE_DATE: isize = 1;
const MODE_DATE_AND_TIME: isize = 2;
const ACTION_SHEET: isize = 0;
const ACTION_DEFAULT: isize = 0;
const ACTION_CANCEL: isize = 1;
const DATE_PICKER_HEIGHT: CGFloat = 216.0;
const STATUS_SUCCESS: i32 = 0;

unsafe extern "C" {
    static AVAudioSessionCategoryPlayback: &'static NSString;
    static AVAudioSessionInterruptionNotification: &'static NSString;
    static AVAudioSessionMediaServicesWereResetNotification: &'static NSString;
    static UIApplicationDidEnterBackgroundNotification: &'static NSString;
    static AVSpeechUtteranceMinimumSpeechRate: f32;
    static AVSpeechUtteranceMaximumSpeechRate: f32;
    static UIAccessibilityAnnouncementNotification: u32;
    static NSFontAttributeName: &'static NSString;
    static UIFontWeightLight: CGFloat;
    static UIFontWeightRegular: CGFloat;
    static UIFontWeightMedium: CGFloat;
    static UIFontWeightSemibold: CGFloat;
    static UIFontWeightBold: CGFloat;
    static UIFontWeightHeavy: CGFloat;
    static kSecClass: &'static AnyObject;
    static kSecClassGenericPassword: &'static AnyObject;
    static kSecAttrService: &'static AnyObject;
    static kSecAttrAccount: &'static AnyObject;
    static kSecReturnData: &'static AnyObject;
    static kSecMatchLimit: &'static AnyObject;
    static kSecMatchLimitOne: &'static AnyObject;
    static kSecValueData: &'static AnyObject;
    static kSecAttrAccessible: &'static AnyObject;
    static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: &'static AnyObject;
    fn NSLog(format: &NSString, ...);
    fn UIAccessibilityPostNotification(notification: u32, argument: *const AnyObject);
    fn SecItemCopyMatching(query: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemAdd(query: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemDelete(query: *const AnyObject) -> i32;
    fn class_getInstanceVariable(
        class: *const AnyClass,
        name: *const core::ffi::c_char,
    ) -> *const c_void;
    fn object_getIvar(object: *const AnyObject, ivar: *const c_void) -> *mut AnyObject;
}

static KEEP_ALIVE_WANTED: AtomicBool = AtomicBool::new(false);
static PUSH_REGISTERED: AtomicBool = AtomicBool::new(false);
static CURRENT_PLAYER: Mutex<Option<Shared<AnyObject>>> = Mutex::new(None);
static SPEECH: OnceLock<Shared<AnyObject>> = OnceLock::new();

thread_local! {
    static KEEP_ALIVE_PLAYER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn log_line(line: &str) {
    unsafe { NSLog(&ns("astral %@"), &*ns(line)) };
    app::developer_log(line);
}

fn is_main_thread() -> bool {
    unsafe { libc::pthread_main_np() != 0 }
}

fn main_async(work: impl FnOnce() + 'static) {
    let work = Sendable(work);
    DispatchQueue::main().exec_async(move || (work.into_inner())());
}

fn main_after(delay: Duration, work: impl FnOnce() + 'static) {
    let work = Sendable(work);
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || (work.into_inner())());
}

fn background(work: impl FnOnce() + Send + 'static) {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::UserInitiated,
    ))
    .exec_async(work);
}

fn on_main<T: Send + 'static>(work: impl FnOnce() -> T + 'static) -> T {
    if is_main_thread() {
        return work();
    }
    let (sender, receiver) = mpsc::channel();
    let work = Sendable(work);
    DispatchQueue::main().exec_sync(move || {
        let _ = sender.send((work.into_inner())());
    });
    receiver.recv().expect("main queue ran the work")
}

fn on_main_within<T: Send + 'static>(work: impl FnOnce() -> T + 'static) -> Option<T> {
    if is_main_thread() {
        return Some(work());
    }
    let (sender, receiver) = mpsc::channel();
    let work = Sendable(work);
    DispatchQueue::main().exec_async(move || {
        let _ = sender.send((work.into_inner())());
    });
    receiver.recv_timeout(MAIN_WAIT).ok()
}

fn optional_text(text: *mut NSString) -> Option<String> {
    unsafe { text.as_ref() }.map(ToString::to_string)
}

fn dictionary(json: &str) -> Option<Retained<NSDictionary>> {
    json_object(json).and_then(|object| object.downcast::<NSDictionary>().ok())
}

fn dictionary_of(value: &Value) -> Option<Retained<NSDictionary>> {
    dictionary(&value.to_string())
}

fn spec_of(json: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn field<'a>(spec: &'a Map<String, Value>, key: &str, fallback: &'a str) -> &'a str {
    spec.get(key).and_then(Value::as_str).unwrap_or(fallback)
}

fn application() -> Retained<AnyObject> {
    unsafe { msg_send![class!(UIApplication), sharedApplication] }
}

fn pasteboard() -> Retained<AnyObject> {
    unsafe { msg_send![class!(UIPasteboard), generalPasteboard] }
}

fn url(text: &str) -> Option<Retained<NSURL>> {
    NSURL::URLWithString(&ns(text))
}

fn open_url(link: &NSURL) {
    let options = NSDictionary::<NSString, AnyObject>::new();
    let nothing: *const AnyObject = core::ptr::null();
    let _: () = unsafe {
        msg_send![&*application(), openURL: link, options: &*options, completionHandler: nothing]
    };
}

fn app_link(link: &str) -> String {
    link.strip_prefix(CHANNELS_LINK).map_or_else(
        || link.to_owned(),
        |rest| format!("{APP_CHANNELS_LINK}{rest}"),
    )
}

fn top_controller() -> Option<Retained<AnyObject>> {
    crate::phoenix::image::top_controller()
}

fn present_from_top(controller: &AnyObject) {
    let Some(top) = top_controller() else {
        return;
    };
    let view: Retained<AnyObject> = unsafe { msg_send![&*top, view] };
    let popover: Option<Retained<AnyObject>> =
        unsafe { msg_send![controller, popoverPresentationController] };
    if let Some(popover) = popover {
        let _: () = unsafe { msg_send![&*popover, setSourceView: &*view] };
    }
    let nothing: *const AnyObject = core::ptr::null();
    let _: () = unsafe {
        msg_send![&*top, presentViewController: controller, animated: true, completion: nothing]
    };
}

fn share(item: Retained<AnyObject>) {
    main_async(move || {
        let items = NSArray::from_retained_slice(&[item]);
        let nothing: *const AnyObject = core::ptr::null();
        let sheet: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(UIActivityViewController), alloc], initWithActivityItems: &*items, applicationActivities: nothing]
        };
        present_from_top(&sheet);
    });
}

fn is_kind(object: &AnyObject, class: &AnyClass) -> bool {
    let kind: Bool = unsafe { msg_send![object, isKindOfClass: class] };
    kind.as_bool()
}

fn identifier_of(view: &AnyObject) -> Option<String> {
    let identifier: Option<Retained<NSString>> =
        unsafe { msg_send![view, accessibilityIdentifier] };
    identifier.map(|identifier| identifier.to_string())
}

fn subviews(view: &AnyObject) -> Vec<Retained<AnyObject>> {
    let children: Retained<NSArray<AnyObject>> = unsafe { msg_send![view, subviews] };
    children.to_vec()
}

fn recognizers(view: &AnyObject) -> Vec<Retained<AnyObject>> {
    let list: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![view, gestureRecognizers] };
    list.map(|list| list.to_vec()).unwrap_or_default()
}

fn is_visible(view: &AnyObject) -> bool {
    let hidden: bool = unsafe { msg_send![view, isHidden] };
    let alpha: CGFloat = unsafe { msg_send![view, alpha] };
    !hidden && alpha >= VISIBLE_ALPHA
}

fn identified_view(
    view: &AnyObject,
    identifier: &str,
    prefix: bool,
) -> Option<Retained<AnyObject>> {
    if !is_visible(view) {
        return None;
    }
    if let Some(own) = identifier_of(view)
        && (if prefix {
            own.starts_with(identifier)
        } else {
            own == identifier
        })
    {
        return Some(view.retain());
    }
    subviews(view)
        .iter()
        .rev()
        .find_map(|child| identified_view(child, identifier, prefix))
}

fn is_enabled_tap(recognizer: &AnyObject) -> bool {
    let enabled: bool = unsafe { msg_send![recognizer, isEnabled] };
    enabled && is_kind(recognizer, class!(UITapGestureRecognizer))
}

fn ivar(object: &AnyObject, name: &CStr) -> Option<*mut AnyObject> {
    let variable = unsafe { class_getInstanceVariable(object.class(), name.as_ptr()) };
    (!variable.is_null()).then(|| unsafe { object_getIvar(object, variable) })
}

fn target_and_action(entry: &AnyObject) -> Option<(Retained<AnyObject>, Sel)> {
    let target = unsafe { Retained::retain(ivar(entry, c"_target")?) }?;
    let action = ivar(entry, c"_action")?;
    let action = unsafe { core::mem::transmute::<*mut AnyObject, Option<Sel>>(action) }?;
    let responds: bool = unsafe { msg_send![&*target, respondsToSelector: action] };
    responds.then_some((target, action))
}

fn fire(recognizer: &AnyObject) -> bool {
    let Some(targets) =
        ivar(recognizer, c"_targets").and_then(|targets| unsafe { Retained::retain(targets) })
    else {
        return false;
    };
    let targets: Retained<NSArray<AnyObject>> = unsafe { Retained::cast_unchecked(targets) };
    let settable: bool = unsafe { msg_send![recognizer, respondsToSelector: sel!(setState:)] };
    let mut fired = false;
    for entry in targets.iter() {
        let Some((target, action)) = target_and_action(&entry) else {
            continue;
        };
        if settable {
            let _: () = unsafe { msg_send![recognizer, setState: GESTURE_ENDED] };
        }
        let _: () = unsafe { msg_send![&*target, performSelector: action, withObject: recognizer] };
        fired = true;
        if settable {
            let _: () = unsafe { msg_send![recognizer, setState: GESTURE_POSSIBLE] };
        }
    }
    fired
}

fn fire_tap_recognizer(view: &AnyObject, ancestors: bool) -> bool {
    let mut current = Some(view.retain());
    while let Some(view) = current {
        if recognizers(&view)
            .iter()
            .filter(|recognizer| is_enabled_tap(recognizer))
            .any(|recognizer| fire(recognizer))
        {
            return true;
        }
        current = if ancestors {
            unsafe { msg_send![&*view, superview] }
        } else {
            None
        };
    }
    false
}

fn is_pressable(view: &AnyObject) -> bool {
    if is_kind(view, class!(UIControl)) {
        return true;
    }
    let element: bool = unsafe { msg_send![view, isAccessibilityElement] };
    let traits: u64 = unsafe { msg_send![view, accessibilityTraits] };
    (element && traits & BUTTON_TRAIT != 0)
        || recognizers(view)
            .iter()
            .any(|recognizer| is_enabled_tap(recognizer))
}

fn collect_pressable(view: &AnyObject, anchor: &AnyObject, found: &mut Vec<Retained<AnyObject>>) {
    if !is_visible(view) {
        return;
    }
    if core::ptr::eq(view, anchor) || is_pressable(view) {
        found.push(view.retain());
    }
    for child in subviews(view) {
        collect_pressable(&child, anchor, found);
    }
}

fn pressable_after(
    window: &AnyObject,
    anchor: &AnyObject,
    after: usize,
) -> Option<Retained<AnyObject>> {
    let mut pressable = Vec::new();
    collect_pressable(window, anchor, &mut pressable);
    let index = pressable
        .iter()
        .position(|view| core::ptr::eq(&**view, anchor))?;
    pressable.get(index + after).cloned()
}

fn scene_windows() -> Vec<Retained<AnyObject>> {
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application(), connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    scenes
        .iter()
        .filter(|scene| is_kind(scene, class!(UIWindowScene)))
        .flat_map(|scene| {
            let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
            windows.to_vec()
        })
        .collect()
}

fn activate(view: &AnyObject) -> bool {
    if fire_tap_recognizer(view, false) {
        return true;
    }
    let activated: bool = unsafe { msg_send![view, accessibilityActivate] };
    if activated || fire_tap_recognizer(view, true) {
        return true;
    }
    if is_kind(view, class!(UIControl)) {
        let _: () = unsafe { msg_send![view, sendActionsForControlEvents: TOUCH_UP_INSIDE] };
        return true;
    }
    false
}

fn press_identified_view(identifier: &str, prefix: bool, after: usize) -> bool {
    for window in scene_windows().iter().rev() {
        let Some(view) = identified_view(window, identifier, prefix) else {
            continue;
        };
        let target = if after > 0 {
            pressable_after(window, &view, after)
        } else {
            Some(view)
        };
        return target.is_some_and(|view| activate(&view));
    }
    false
}

fn silent_audio() -> Vec<u8> {
    let samples = SILENCE_SAMPLE_RATE;
    let mut wave = Vec::new();
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt ");
    wave.extend_from_slice(&16u32.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&SILENCE_SAMPLE_RATE.to_le_bytes());
    wave.extend_from_slice(&(SILENCE_SAMPLE_RATE * 2).to_le_bytes());
    wave.extend_from_slice(&2u16.to_le_bytes());
    wave.extend_from_slice(&16u16.to_le_bytes());
    wave.extend_from_slice(b"data");
    wave.extend_from_slice(&(samples * 2).to_le_bytes());
    wave.resize(wave.len() + (samples * 2) as usize, 0);
    wave
}

fn audio_session() -> Retained<AnyObject> {
    unsafe { msg_send![class!(AVAudioSession), sharedInstance] }
}

fn silent_player() -> Option<Retained<AnyObject>> {
    let data = NSData::with_bytes(&silent_audio());
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let player: Option<Retained<AnyObject>> = unsafe {
        msg_send![msg_send![class!(AVAudioPlayer), alloc], initWithData: &*data, error: failure]
    };
    let player = player?;
    let _: () = unsafe { msg_send![&*player, setNumberOfLoops: -1isize] };
    let _: () = unsafe { msg_send![&*player, setVolume: 0f32] };
    Some(player)
}

fn play_silence() -> bool {
    let session = audio_session();
    let category: Option<Retained<NSString>> = unsafe { msg_send![&*session, category] };
    let options: usize = unsafe { msg_send![&*session, categoryOptions] };
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let playback = unsafe { AVAudioSessionCategoryPlayback };
    if !category.is_some_and(|category| category.isEqualToString(playback))
        || options & MIX_WITH_OTHERS == 0
    {
        let _: bool = unsafe {
            msg_send![&*session, setCategory: playback, withOptions: MIX_WITH_OTHERS, error: failure]
        };
    }
    let _: bool = unsafe { msg_send![&*session, setActive: true, error: failure] };
    KEEP_ALIVE_PLAYER.with_borrow_mut(|player| {
        if player.is_none() {
            *player = silent_player();
        }
        player.as_ref().is_some_and(|player| {
            let playing: bool = unsafe { msg_send![&**player, isPlaying] };
            playing || unsafe { msg_send![&**player, play] }
        })
    })
}

fn watch_audio_session() {
    static WATCHED: Once = Once::new();
    WATCHED.call_once(|| {
        let center: Retained<AnyObject> = unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
        let queue: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
        let names = unsafe {
            [
                UIApplicationDidEnterBackgroundNotification,
                AVAudioSessionInterruptionNotification,
                AVAudioSessionMediaServicesWereResetNotification,
            ]
        };
        for name in names {
            let handler = RcBlock::new(|note: NonNull<AnyObject>| {
                let name: Retained<NSString> = unsafe { msg_send![note.as_ref(), name] };
                if name.isEqualToString(unsafe { AVAudioSessionMediaServicesWereResetNotification }) {
                    KEEP_ALIVE_PLAYER.with_borrow_mut(|player| *player = None);
                }
                main_after(AUDIO_RETRY, || {
                    if KEEP_ALIVE_WANTED.load(Ordering::SeqCst) {
                        play_silence();
                    }
                });
            });
            let nothing: *const AnyObject = core::ptr::null();
            let _: Retained<AnyObject> =
                unsafe { msg_send![&*center, addObserverForName: name, object: nothing, queue: &*queue, usingBlock: &*handler] };
        }
    });
}

fn set_keep_alive(on: bool) -> bool {
    KEEP_ALIVE_WANTED.store(on, Ordering::SeqCst);
    if !on {
        KEEP_ALIVE_PLAYER.with_borrow_mut(|player| {
            if let Some(player) = player.take() {
                let _: () = unsafe { msg_send![&*player, stop] };
            }
        });
        return true;
    }
    watch_audio_session();
    play_silence()
}

fn notification_center() -> Retained<AnyObject> {
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

fn post_notification(request: &AnyObject) {
    let identifier: Retained<NSString> = unsafe { msg_send![request, identifier] };
    let identifier = identifier.to_string();
    let handler = RcBlock::new(move |error: *mut AnyObject| {
        if let Some(error) = unsafe { error.as_ref() } {
            let reason: Retained<NSString> = unsafe { msg_send![error, localizedDescription] };
            log_line(&format!(
                "Failed to post notification {identifier}: {reason}"
            ));
        }
    });
    let _: () = unsafe {
        msg_send![&*notification_center(), addNotificationRequest: request, withCompletionHandler: &*handler]
    };
}

fn post_when_authorized(request: Retained<AnyObject>) {
    let request = Shared(request);
    let handler = RcBlock::new(move |settings: NonNull<AnyObject>| {
        let status: isize = unsafe { msg_send![settings.as_ref(), authorizationStatus] };
        if status != NOT_DETERMINED {
            post_notification(request.get());
            return;
        }
        let pending = request.0.clone();
        let authorized = RcBlock::new(move |granted: Bool, error: *mut AnyObject| {
            if granted.as_bool() {
                post_notification(&pending);
                return;
            }
            let identifier: Retained<NSString> = unsafe { msg_send![&*pending, identifier] };
            let reason = unsafe { error.as_ref() }
                .map(|error| {
                    let reason: Retained<NSString> =
                        unsafe { msg_send![error, localizedDescription] };
                    reason.to_string()
                })
                .unwrap_or_else(|| "denied".into());
            log_line(&format!(
                "Failed to get notification permission for {identifier}: {reason}"
            ));
        });
        let _: () = unsafe {
            msg_send![&*notification_center(), requestAuthorizationWithOptions: ALERT_SOUND_BADGE, completionHandler: &*authorized]
        };
    });
    let _: () = unsafe {
        msg_send![&*notification_center(), getNotificationSettingsWithCompletionHandler: &*handler]
    };
}

fn notification_request(content: &AnyObject, trigger: Option<&AnyObject>) -> Retained<AnyObject> {
    let uuid: Retained<AnyObject> = unsafe { msg_send![class!(NSUUID), UUID] };
    let identifier: Retained<NSString> = unsafe { msg_send![&*uuid, UUIDString] };
    unsafe {
        msg_send![class!(UNNotificationRequest), requestWithIdentifier: &*identifier, content: content, trigger: trigger]
    }
}

fn notify(delay_ms: i64, title: &str, payload: &str) -> Reply {
    let payload = spec_of(payload);
    let content: Retained<AnyObject> =
        unsafe { msg_send![class!(UNMutableNotificationContent), new] };
    let sound: Retained<AnyObject> =
        unsafe { msg_send![class!(UNNotificationSound), defaultSound] };
    let _: () = unsafe { msg_send![&*content, setTitle: &*ns(title)] };
    let _: () = unsafe { msg_send![&*content, setBody: &*ns(field(&payload, "body", ""))] };
    let _: () = unsafe { msg_send![&*content, setSound: &*sound] };
    let link = field(&payload, "link", "");
    let reply = payload
        .get("reply")
        .filter(|reply| reply.is_object())
        .cloned();
    let mut info = Map::new();
    if !link.is_empty() {
        info.insert(LINK_KEY.into(), Value::String(app_link(link)));
    }
    if let Some(reply) = &reply {
        info.insert(REPLY_KEY.into(), reply.clone());
    }
    if !info.is_empty() {
        if let Some(info) = dictionary_of(&Value::Object(info)) {
            let _: () = unsafe { msg_send![&*content, setUserInfo: &*info] };
        }
        crate::host::notification_taps::AstralRouteNotificationTaps();
    }
    let delay = delay_ms as f64 / PERMILLE;
    let trigger: Option<Retained<AnyObject>> = (delay >= 1.0).then(|| unsafe {
        msg_send![class!(UNTimeIntervalNotificationTrigger), triggerWithTimeInterval: delay, repeats: false]
    });
    let Some(reply) = reply.as_ref().and_then(dictionary_of) else {
        post_when_authorized(notification_request(&content, trigger.as_deref()));
        return Reply::Flag(true);
    };
    let reply: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { Retained::cast_unchecked(reply) };
    let ready = RcBlock::new(move |category: NonNull<NSString>| {
        let _: () = unsafe { msg_send![&*content, setCategoryIdentifier: category.as_ref()] };
        post_when_authorized(notification_request(&content, trigger.as_deref()));
    });
    crate::host::notification_taps::AstralWithReplyCategory(&reply, &ready);
    Reply::Flag(true)
}

fn speech() -> &'static AnyObject {
    SPEECH
        .get_or_init(|| Shared(unsafe { msg_send![class!(AVSpeechSynthesizer), new] }))
        .get()
}

fn speak(rate_permille: i64, text: &str, language: &str) -> Reply {
    let utterance: Retained<AnyObject> =
        unsafe { msg_send![class!(AVSpeechUtterance), speechUtteranceWithString: &*ns(text)] };
    let fraction = (rate_permille as f64 / PERMILLE) as f32;
    let (minimum, maximum) = unsafe {
        (
            AVSpeechUtteranceMinimumSpeechRate,
            AVSpeechUtteranceMaximumSpeechRate,
        )
    };
    let _: () =
        unsafe { msg_send![&*utterance, setRate: minimum + (maximum - minimum) * fraction] };
    if !language.is_empty() {
        let voice: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(AVSpeechSynthesisVoice), voiceWithLanguage: &*ns(language)] };
        let _: () = unsafe { msg_send![&*utterance, setVoice: voice.as_deref()] };
    }
    main_async(move || {
        let _: () = unsafe { msg_send![speech(), speakUtterance: &*utterance] };
    });
    Reply::Flag(true)
}

fn keep_player(player: Option<Retained<AnyObject>>) {
    let Ok(mut current) = CURRENT_PLAYER.lock() else {
        return;
    };
    if let Some(previous) = current.take() {
        let _: () = unsafe { msg_send![previous.get(), stop] };
    }
    *current = player.map(Shared);
}

fn play_sound(volume_permille: i64, path: &str) -> Reply {
    let file = NSURL::fileURLWithPath(&ns(path));
    let volume = (volume_permille as f64 / PERMILLE) as f32;
    main_async(move || {
        let mut failure: *mut AnyObject = core::ptr::null_mut();
        let player: Option<Retained<AnyObject>> = unsafe {
            msg_send![msg_send![class!(AVAudioPlayer), alloc], initWithContentsOfURL: &*file, error: &mut failure]
        };
        let Some(player) = player else {
            let name = file
                .lastPathComponent()
                .map(|name| name.to_string())
                .unwrap_or_default();
            let reason = unsafe { failure.as_ref() }
                .map(|error| {
                    let reason: Retained<NSString> =
                        unsafe { msg_send![error, localizedDescription] };
                    reason.to_string()
                })
                .unwrap_or_default();
            log_line(&format!("Failed to play {name}: {reason}"));
            return;
        };
        let _: () = unsafe { msg_send![&*player, setVolume: volume] };
        keep_player(Some(player.clone()));
        let _: bool = unsafe { msg_send![&*player, play] };
    });
    Reply::Flag(true)
}

fn stop_audio() -> Reply {
    main_async(|| {
        let _: bool = unsafe { msg_send![speech(), stopSpeakingAtBoundary: BOUNDARY_IMMEDIATE] };
        keep_player(None);
    });
    Reply::Done
}

fn web_auth(request: u64, address: &str, callback: &str) -> Reply {
    let completion = RcBlock::new(
        |completed: u64, url: *mut NSString, cookies: *mut NSString, error: *mut NSString| {
            app::complete_web_auth(
                completed,
                optional_text(url),
                optional_text(cookies),
                optional_text(error),
            );
        },
    );
    Reply::Flag(crate::host::browser_auth::AstralOpenPluginWebAuth(
        request,
        &ns(address),
        &ns(callback),
        &completion,
    ))
}

fn confirm(request: u64, spec: &str) -> Reply {
    let spec = spec_of(spec);
    let options = json!({
        "title": field(&spec, "title", ""),
        "message": field(&spec, "message", ""),
        "image": field(&spec, "image", ""),
        "icon": field(&spec, "icon", ""),
        "subtitle": field(&spec, "subtitle", ""),
        "details": spec.get("details").filter(|details| details.is_array()).cloned().unwrap_or_else(|| json!([])),
        "confirm": field(&spec, "confirm", "OK"),
        "cancel": field(&spec, "cancel", "Cancel"),
        "destructive": spec.get("destructive").and_then(Value::as_bool).unwrap_or(false),
    });
    let Some(options) = dictionary_of(&options) else {
        return Reply::Flag(false);
    };
    let completion = RcBlock::new(move |accepted: Bool| {
        let accepted = accepted.as_bool();
        background(move || app::complete_confirm(request, accepted));
    });
    Reply::Flag(crate::interface::confirm_sheet::AstralShowConfirm(&options, &completion).as_bool())
}

fn open_sheet(sheet: u64, spec: &str) -> Reply {
    let Some(spec) = dictionary(spec) else {
        return Reply::Flag(false);
    };
    Reply::Flag(crate::interface::plugin_sheet::AstralOpenSheet(sheet, &spec).as_bool())
}

fn update_sheet(sheet: u64, spec: &str) -> Reply {
    if let Some(spec) = dictionary(spec) {
        crate::interface::plugin_sheet::AstralUpdateSheet(sheet, &spec);
    }
    Reply::Done
}

fn strings(values: &[&str]) -> Retained<NSArray<NSString>> {
    let values: Vec<Retained<NSString>> = values.iter().map(|value| ns(value)).collect();
    NSArray::from_retained_slice(&values)
}

fn pick_file(request: u64, extensions: &str) -> Reply {
    let extensions: Vec<&str> = extensions
        .split('\n')
        .filter(|extension| !extension.is_empty())
        .collect();
    let completion = RcBlock::new(
        |completed: u64, path: *mut NSString, name: *mut NSString, error: *mut NSString| {
            match optional_text(path) {
                Some(path) => app::complete_file_pick_at(
                    completed,
                    &optional_text(name).unwrap_or_default(),
                    &path,
                ),
                None => {
                    app::complete_file_pick(completed, None, None, optional_text(error).as_deref())
                }
            }
        },
    );
    Reply::Flag(
        crate::interface::file_picker::AstralPickPluginFile(
            request,
            &strings(&extensions),
            &completion,
        )
        .as_bool(),
    )
}

fn insert_composer_text(text: &str, replace: bool) -> Reply {
    let text = ns(text);
    main_async(move || {
        crate::interface::lua_composer::AstralInsertComposerText(&text, Bool::new(replace));
    });
    Reply::Flag(true)
}

fn refresh_emoji() -> Reply {
    main_async(|| crate::interface::emoji_composer::AstralRepaintEmojiComposers());
    crate::phoenix::settings::AstralPhoenixRefreshDecorations();
    Reply::Done
}

fn open_report(text: &str, address: &str) -> Reply {
    let text = ns(text);
    let issue = url(address);
    main_async(move || {
        let _: () = unsafe { msg_send![&*pasteboard(), setString: &*text] };
        if let Some(issue) = issue {
            open_url(&issue);
        }
    });
    Reply::Done
}

fn export_backup() -> Reply {
    let path = std::env::temp_dir().join(BACKUP_FILE);
    if std::fs::write(&path, app::export_backup()).is_err() {
        return Reply::Flag(false);
    }
    share(
        NSURL::fileURLWithPath(&ns(&path.to_string_lossy()))
            .into_super()
            .into(),
    );
    Reply::Done
}

fn import_backup() -> Reply {
    main_async(|| {
        let completion = RcBlock::new(|data: *mut AnyObject, _name: *mut NSString| {
            let failure = match unsafe { data.as_ref() } {
                Some(data) => {
                    let data: &NSData = unsafe { &*core::ptr::from_ref(data).cast::<NSData>() };
                    app::apply_backup(&String::from_utf8_lossy(&data.to_vec()))
                }
                None => Some("could not read the file".into()),
            };
            let (title, message) = match &failure {
                Some(failure) => ("Import failed", failure.as_str()),
                None => (
                    "Settings imported",
                    "Missing marketplace addons are being installed.",
                ),
            };
            crate::interface::file_picker::show_alert(title, message, None);
        });
        crate::interface::file_picker::AstralPickFile(&strings(&["toml"]), &completion);
    });
    Reply::Done
}

fn edit_text(request: u64, title: &str, value: &str, maximum: i32) -> Reply {
    let completion = RcBlock::new(move |edited: *mut NSString| {
        app::complete_text_edit(request, optional_text(edited));
    });
    let maximum = usize::try_from(maximum).unwrap_or(0);
    crate::interface::file_picker::AstralEditText(&ns(title), &ns(value), maximum, &completion);
    Reply::Flag(true)
}

fn read_push_registered() -> bool {
    let registered: bool =
        unsafe { msg_send![&*application(), isRegisteredForRemoteNotifications] };
    PUSH_REGISTERED.store(registered, Ordering::Relaxed);
    registered
}

fn push_registered() -> bool {
    if is_main_thread() {
        return read_push_registered();
    }
    main_async(|| {
        read_push_registered();
    });
    PUSH_REGISTERED.load(Ordering::Relaxed)
}

fn environment_facts() -> Reply {
    let mut facts = crate::launch::environment_report::environment_facts();
    facts.insert("push".into(), json!({ "registered": push_registered() }));
    facts.insert(
        "compatibility".into(),
        Value::String(crate::phoenix::image::compatibility().into()),
    );
    facts.insert(
        "phoenix".into(),
        Value::String(crate::phoenix::image::phoenix_uuid()),
    );
    Reply::Text(Some(crate::launch::facts::merge(
        &Value::Object(facts).to_string(),
    )))
}

fn dismiss_sheets() -> Reply {
    main_async(|| {
        for window in scene_windows() {
            let key: bool = unsafe { msg_send![&*window, isKeyWindow] };
            let root: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*window, rootViewController] };
            let Some(root) = root.filter(|_| key) else {
                continue;
            };
            let presented: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*root, presentedViewController] };
            if presented.is_some() {
                let nothing: *const AnyObject = core::ptr::null();
                let _: () = unsafe {
                    msg_send![&*root, dismissViewControllerAnimated: true, completion: nothing]
                };
            }
        }
    });
    Reply::Flag(true)
}

fn date_of(value: Option<&Value>) -> Option<Retained<AnyObject>> {
    let milliseconds = value?.as_f64()?;
    Some(unsafe {
        msg_send![class!(NSDate), dateWithTimeIntervalSince1970: milliseconds / PERMILLE]
    })
}

fn alert_action(title: &str, style: isize, handler: impl Fn() + 'static) -> Retained<AnyObject> {
    let handler = RcBlock::new(move |_action: NonNull<AnyObject>| handler());
    unsafe {
        msg_send![class!(UIAlertAction), actionWithTitle: &*ns(title), style: style, handler: &*handler]
    }
}

fn date_picker(spec: &Map<String, Value>) -> Retained<AnyObject> {
    let picker: Retained<AnyObject> = unsafe { msg_send![class!(UIDatePicker), new] };
    let mode = match field(spec, "mode", "date") {
        "time" => MODE_TIME,
        "datetime" => MODE_DATE_AND_TIME,
        _ => MODE_DATE,
    };
    let initial =
        date_of(spec.get("initial")).unwrap_or_else(|| unsafe { msg_send![class!(NSDate), date] });
    let _: () = unsafe { msg_send![&*picker, setPreferredDatePickerStyle: WHEELS] };
    let _: () = unsafe { msg_send![&*picker, setDatePickerMode: mode] };
    let _: () = unsafe { msg_send![&*picker, setDate: &*initial] };
    let _: () =
        unsafe { msg_send![&*picker, setMinimumDate: date_of(spec.get("minimum")).as_deref()] };
    let _: () =
        unsafe { msg_send![&*picker, setMaximumDate: date_of(spec.get("maximum")).as_deref()] };
    picker
}

fn finish_date(request: u64, date: Option<&AnyObject>) {
    let picked = date.map(|date| {
        let seconds: f64 = unsafe { msg_send![date, timeIntervalSince1970] };
        (seconds * PERMILLE).round() as i64
    });
    background(move || app::complete_date(request, picked));
}

fn present_date_picker(request: u64, spec: &Map<String, Value>) {
    if top_controller().is_none() {
        finish_date(request, None);
        return;
    }
    let picker = date_picker(spec);
    let content: Retained<AnyObject> = unsafe { msg_send![class!(UIViewController), new] };
    let _: () = unsafe { msg_send![&*content, setView: &*picker] };
    let _: () = unsafe {
        msg_send![&*content, setPreferredContentSize: CGSize::new(0.0, DATE_PICKER_HEIGHT)]
    };
    let title = field(spec, "title", "");
    let title = (!title.is_empty()).then(|| ns(title));
    let nothing: *const NSString = core::ptr::null();
    let alert: Retained<AnyObject> = unsafe {
        msg_send![class!(UIAlertController), alertControllerWithTitle: title.as_deref(), message: nothing, preferredStyle: ACTION_SHEET]
    };
    let _: () =
        unsafe { msg_send![&*alert, setValue: &*content, forKey: &*ns("contentViewController")] };
    let chosen = picker.clone();
    let done = alert_action("Done", ACTION_DEFAULT, move || {
        let date: Retained<AnyObject> = unsafe { msg_send![&*chosen, date] };
        finish_date(request, Some(&date));
    });
    let cancel = alert_action("Cancel", ACTION_CANCEL, move || finish_date(request, None));
    let _: () = unsafe { msg_send![&*alert, addAction: &*done] };
    let _: () = unsafe { msg_send![&*alert, addAction: &*cancel] };
    present_from_top(&alert);
}

fn pick_date(request: u64, spec: &str) -> Reply {
    let spec = spec_of(spec);
    main_async(move || present_date_picker(request, &spec));
    Reply::Flag(true)
}

fn edit_media(request: u64, address: &str) -> Reply {
    let Some(link) = url(address).filter(|link| {
        link.scheme()
            .is_some_and(|scheme| scheme.to_string() == "https")
    }) else {
        return Reply::Flag(false);
    };
    let completion = RcBlock::new(move |saved: Bool| {
        let saved = saved.as_bool();
        background(move || app::complete_media_edit(request, saved));
    });
    crate::interface::media_editor::AstralEditMedia(&link, &completion);
    Reply::Flag(true)
}

fn share_text(text: &str) -> Reply {
    if text.is_empty() {
        return Reply::Flag(false);
    }
    let item: Retained<AnyObject> = match text.strip_prefix(FILE_SCHEME) {
        Some(path) if !std::path::Path::new(path).exists() => return Reply::Flag(false),
        Some(path) => NSURL::fileURLWithPath(&ns(path)).into_super().into(),
        None => ns(text).into_super().into(),
    };
    share(item);
    Reply::Flag(true)
}

fn file_saved_media(album: &str, since_ms: i64) -> Reply {
    if album.is_empty() {
        return Reply::Flag(false);
    }
    let since: Retained<AnyObject> = unsafe {
        msg_send![class!(NSDate), dateWithTimeIntervalSince1970: since_ms as f64 / PERMILLE]
    };
    crate::interface::saved_media_album::AstralFileSavedMedia(&ns(album), &since);
    Reply::Flag(true)
}

fn font_weight(weight: i64) -> CGFloat {
    unsafe {
        match weight {
            800.. => UIFontWeightHeavy,
            700..800 => UIFontWeightBold,
            600..700 => UIFontWeightSemibold,
            500..600 => UIFontWeightMedium,
            ..=300 => UIFontWeightLight,
            _ => UIFontWeightRegular,
        }
    }
}

fn measure_text(text: &str, size_permille: i64, weight: i64) -> Reply {
    let size = size_permille.max(0) as f64 / PERMILLE;
    let font: Retained<AnyObject> = unsafe {
        msg_send![class!(UIFont), systemFontOfSize: size as CGFloat, weight: font_weight(weight)]
    };
    let attributes = NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[unsafe { NSFontAttributeName }],
        &[font],
    );
    let measured: CGSize = unsafe { msg_send![&*ns(text), sizeWithAttributes: &*attributes] };
    Reply::Text(Some(format!("{:.2}", measured.width.ceil())))
}

fn refresh_decorations() -> Reply {
    crate::phoenix::settings::AstralPhoenixRefreshDecorations();
    main_async(|| crate::interface::lua_composer::AstralRepaintLuaComposers());
    Reply::Done
}

fn app_icons() -> Vec<String> {
    let bundle: Retained<AnyObject> = unsafe { msg_send![class!(NSBundle), mainBundle] };
    let icons: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*bundle, objectForInfoDictionaryKey: &*ns("CFBundleIcons")] };
    let icons = icons.map_or(Value::Null, |icons| {
        crate::runtime::bridging::json_value(&icons)
    });
    let mut names: Vec<String> = icons
        .get("CFBundleAlternateIcons")
        .and_then(Value::as_object)
        .map(|alternates| {
            alternates
                .keys()
                .filter(|name| name.starts_with(ICON_PREFIX))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn app_icon_state() -> Reply {
    let state = on_main_within(|| {
        let application = application();
        let supported: bool = unsafe { msg_send![&*application, supportsAlternateIcons] };
        let current: Option<Retained<NSString>> =
            unsafe { msg_send![&*application, alternateIconName] };
        (
            supported,
            current
                .map(|current| current.to_string())
                .unwrap_or_default(),
        )
    });
    let Some((supported, current)) = state else {
        return Reply::Text(None);
    };
    Reply::Text(Some(
        json!({ "supported": supported, "current": current, "icons": app_icons() }).to_string(),
    ))
}

fn set_app_icon(name: &str) -> Reply {
    if !name.is_empty() && !app_icons().iter().any(|icon| icon == name) {
        return Reply::Flag(false);
    }
    let name = (!name.is_empty()).then(|| ns(name));
    main_async(move || {
        let handler = RcBlock::new(|_error: *mut AnyObject| background(app::refresh_settings));
        let _: () = unsafe {
            msg_send![&*application(), setAlternateIconName: name.as_deref(), completionHandler: &*handler]
        };
    });
    Reply::Flag(true)
}

fn secret_query(name: &str) -> Retained<AnyObject> {
    let query: Retained<AnyObject> = unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    let entries: [(&AnyObject, Retained<AnyObject>); 3] = unsafe {
        [
            (kSecClass, kSecClassGenericPassword.retain()),
            (kSecAttrService, ns(SECRETS_SERVICE).into_super().into()),
            (kSecAttrAccount, ns(name).into_super().into()),
        ]
    };
    for (key, value) in entries {
        let _: () = unsafe { msg_send![&*query, setObject: &*value, forKey: key] };
    }
    query
}

fn read_secret(name: &str) -> Reply {
    let query = secret_query(name);
    let yes: Retained<AnyObject> = unsafe { msg_send![class!(NSNumber), numberWithBool: true] };
    let _: () = unsafe { msg_send![&*query, setObject: &*yes, forKey: kSecReturnData] };
    let _: () = unsafe { msg_send![&*query, setObject: kSecMatchLimitOne, forKey: kSecMatchLimit] };
    let mut found: *mut AnyObject = core::ptr::null_mut();
    if unsafe { SecItemCopyMatching(&*query, &mut found) } != STATUS_SUCCESS {
        return Reply::Text(None);
    }
    let Some(found) = (unsafe { Retained::from_raw(found) }) else {
        return Reply::Text(None);
    };
    let data: Retained<NSData> = unsafe { Retained::cast_unchecked(found) };
    Reply::Text(String::from_utf8(data.to_vec()).ok())
}

fn write_secret(name: &str, value: &str) -> Reply {
    let query = secret_query(name);
    unsafe { SecItemDelete(&*query) };
    if value.is_empty() {
        return Reply::Flag(true);
    }
    let data = NSData::with_bytes(value.as_bytes());
    let _: () = unsafe { msg_send![&*query, setObject: &*data, forKey: kSecValueData] };
    let _: () = unsafe {
        msg_send![&*query, setObject: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, forKey: kSecAttrAccessible]
    };
    Reply::Flag(unsafe { SecItemAdd(&*query, core::ptr::null_mut()) } == STATUS_SUCCESS)
}

fn show_alert(title: &str, message: &str) -> Reply {
    let (title, message) = (title.to_owned(), message.to_owned());
    main_async(move || crate::interface::file_picker::show_alert(&title, &message, None));
    Reply::Done
}

fn haptic(strength: &str) -> Reply {
    let style: isize = match strength {
        "light" => 0,
        "medium" => 1,
        "heavy" => 2,
        _ => return Reply::Flag(false),
    };
    main_async(move || {
        let generator: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(UIImpactFeedbackGenerator), alloc], initWithStyle: style]
        };
        let _: () = unsafe { msg_send![&*generator, prepare] };
        let _: () = unsafe { msg_send![&*generator, impactOccurred] };
    });
    Reply::Flag(true)
}

fn write_clipboard(value: &str) -> Reply {
    let value = ns(value);
    main_async(move || {
        let _: () = unsafe { msg_send![&*pasteboard(), setString: &*value] };
    });
    Reply::Flag(true)
}

fn pasteboard_type(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "public.png",
        "image/jpeg" => "public.jpeg",
        "image/gif" => "com.compuserve.gif",
        "image/webp" => "org.webmproject.webp",
        _ => return None,
    })
}

fn write_clipboard_image(data: &[u8], mime: &str) -> Reply {
    let Some(kind) = pasteboard_type(mime) else {
        return Reply::Flag(false);
    };
    let data = NSData::with_bytes(data);
    let kind = ns(kind);
    main_async(move || {
        let _: () =
            unsafe { msg_send![&*pasteboard(), setData: &*data, forPasteboardType: &*kind] };
    });
    Reply::Flag(true)
}

fn read_clipboard() -> Reply {
    let value = on_main_within(|| {
        let value: Option<Retained<NSString>> = unsafe { msg_send![&*pasteboard(), string] };
        value.map(|value| value.to_string())
    });
    Reply::Text(value.flatten())
}

fn open_link(address: &str) -> Reply {
    let Some(link) = url(&app_link(address)) else {
        return Reply::Flag(false);
    };
    main_async(move || open_url(&link));
    Reply::Flag(true)
}

fn announce(text: &str) -> Reply {
    let text = ns(text);
    main_async(move || unsafe {
        UIAccessibilityPostNotification(
            UIAccessibilityAnnouncementNotification,
            core::ptr::from_ref(&*text).cast(),
        );
    });
    Reply::Flag(true)
}

fn keep_awake(on: bool) -> Reply {
    main_async(move || {
        let _: () = unsafe { msg_send![&*application(), setIdleTimerDisabled: on] };
    });
    Reply::Flag(true)
}

fn frame_of(frame: CGRect) -> Value {
    json!({
        "x": frame.origin.x,
        "y": frame.origin.y,
        "width": frame.size.width,
        "height": frame.size.height,
    })
}

fn screen() -> Reply {
    let screen = on_main_within(|| {
        let window = crate::phoenix::image::window()?;
        let bounds: CGRect = unsafe { msg_send![&*window, bounds] };
        let insets: UIEdgeInsets = unsafe { msg_send![&*window, safeAreaInsets] };
        let regions = crate::phoenix::dynamic_cutout::screen_regions(&window);
        crate::host::screen_posture::watch_hinge(&window);
        let (orientation, orientation_locked) = crate::host::screen_posture::orientation(&window);
        Some(
            json!({
                "width": bounds.size.width,
                "height": bounds.size.height,
                "insets": {
                    "top": insets.top,
                    "left": insets.left,
                    "bottom": insets.bottom,
                    "right": insets.right,
                },
                "regions": regions.into_iter().map(frame_of).collect::<Vec<_>>(),
                "orientation": orientation,
                "orientation_locked": orientation_locked,
                "fold": crate::host::screen_posture::fold(),
            })
            .to_string(),
        )
    });
    Reply::Text(screen.flatten())
}

fn text_reply(text: *mut NSString) -> Reply {
    Reply::Text(optional_text(text))
}

fn answer(request: &Request) -> Reply {
    use crate::host::network_filter as network;
    use crate::host::sync_folder as sync;
    match *request {
        Request::ShowAlert { title, message } => show_alert(title, message),
        Request::ShowTooltip { text } => {
            crate::phoenix::tooltips::AstralShowTooltip(&ns(text));
            Reply::Done
        }
        Request::TriggerHaptic { strength } => haptic(strength),
        Request::WriteClipboard { value } => write_clipboard(value),
        Request::ReadClipboard => read_clipboard(),
        Request::WriteClipboardImage { data, mime } => write_clipboard_image(data, mime),
        Request::OpenUrl { url } => open_link(url),
        Request::Notify {
            delay_ms,
            title,
            payload,
        } => notify(delay_ms, title, payload),
        Request::Speak {
            rate_permille,
            text,
            language,
        } => speak(rate_permille, text, language),
        Request::PlaySound {
            volume_permille,
            path,
        } => play_sound(volume_permille, path),
        Request::StopAudio => stop_audio(),
        Request::WebAuth {
            request,
            url,
            callback_url,
        } => web_auth(request, url, callback_url),
        Request::CancelWebAuth { request } => {
            crate::host::browser_auth::AstralCancelPluginWebAuth(request);
            Reply::Done
        }
        Request::Confirm { request, spec } => confirm(request, spec),
        Request::OpenSheet { sheet, spec } => open_sheet(sheet, spec),
        Request::UpdateSheet { sheet, spec } => update_sheet(sheet, spec),
        Request::CloseSheet { sheet } => {
            crate::interface::plugin_sheet::AstralCloseSheet(sheet);
            Reply::Done
        }
        Request::PickFile {
            request,
            extensions,
        } => pick_file(request, extensions),
        Request::CancelFilePick { request } => {
            crate::interface::file_picker::AstralCancelPluginFile(request);
            Reply::Done
        }
        Request::FetchPickedMedia { limit } => {
            crate::interface::picked_media::AstralFetchPickedMedia(
                usize::try_from(limit).unwrap_or(usize::MAX),
            );
            Reply::Done
        }
        Request::PressNode {
            identifier,
            prefix,
            after,
        } => {
            let identifier = identifier.to_owned();
            let after = usize::try_from(after).unwrap_or(0);
            Reply::Flag(on_main(move || {
                press_identified_view(&identifier, prefix, after)
            }))
        }
        Request::InsertComposerText { text, replace } => insert_composer_text(text, replace),
        Request::DispatchGateway { message } => {
            Reply::Flag(network::AstralDispatchLocalGatewayEvent(&ns(message)).as_bool())
        }
        Request::SendGateway { message } => {
            Reply::Flag(network::AstralSendGatewayFrame(&ns(message)).as_bool())
        }
        Request::RefreshEmoji => refresh_emoji(),
        Request::SyncFolderName => text_reply(sync::AstralSyncFolderName()),
        Request::SyncChooseFolder => {
            sync::AstralChooseSyncFolder();
            Reply::Done
        }
        Request::SyncForgetFolder => {
            sync::AstralForgetSyncFolder();
            Reply::Done
        }
        Request::SyncRead => text_reply(sync::AstralReadSyncFile()),
        Request::SyncWrite { contents } => {
            Reply::Flag(sync::AstralWriteSyncFile(&ns(contents)).as_bool())
        }
        Request::AppIcons => app_icon_state(),
        Request::SetAppIcon { name } => set_app_icon(name),
        Request::OpenReport { text, url } => open_report(text, url),
        Request::ExportBackup => export_backup(),
        Request::ImportBackup => import_backup(),
        Request::RestartGatewaySession => {
            network::AstralRestartGatewaySession();
            Reply::Done
        }
        Request::EditText {
            request,
            title,
            value,
            maximum,
        } => edit_text(request, title, value, maximum),
        Request::EnvironmentFacts => environment_facts(),
        Request::DiscordRequest {
            request,
            method,
            path,
            body,
        } => {
            network::AstralSendDiscordRequest(request, &ns(method), &ns(path), &ns(body));
            Reply::Done
        }
        Request::KeepAlive { on } => Reply::Flag(on_main(move || set_keep_alive(on))),
        Request::OfferPick { name, data } => Reply::Flag(
            crate::interface::pick_offer::AstralOfferPick(&NSData::with_bytes(data), &ns(name))
                .as_bool(),
        ),
        Request::DismissSheets => dismiss_sheets(),
        Request::SetAudioRate { rate_permille } => Reply::Flag(
            crate::interface::audio_rate::AstralSetAudioRate(
                (rate_permille as f64 / PERMILLE) as f32,
            )
            .as_bool(),
        ),
        Request::KeepAwake { on } => keep_awake(on),
        Request::FpsOverlay { on } => {
            crate::interface::fps_overlay::AstralShowFpsOverlay(Bool::new(on));
            Reply::Flag(true)
        }
        Request::SetCutout { visible } => {
            crate::phoenix::dynamic_cutout::AstralSetDynamicCutoutEnabled(Bool::new(visible));
            Reply::Flag(true)
        }
        Request::PickDate { request, spec } => pick_date(request, spec),
        Request::EditMedia { request, url } => edit_media(request, url),
        Request::ShareText { text } => share_text(text),
        Request::MeasureText {
            text,
            size_permille,
            weight,
        } => measure_text(text, size_permille, weight),
        Request::PictureInPicture { width, height } => Reply::Flag(
            crate::interface::picture_in_picture::AstralStartPictureInPicture(
                width as CGFloat,
                height as CGFloat,
            )
            .as_bool(),
        ),
        Request::RefreshDecorations => refresh_decorations(),
        Request::RefreshSettings => Reply::Done,
        Request::Announce { text } => announce(text),
        Request::ReadSecret { name } => read_secret(name),
        Request::WriteSecret { name, value } => write_secret(name, value),
        Request::Screen => screen(),
        Request::InjectGateway { message } => {
            Reply::Flag(network::AstralInjectGatewayMessage(&ns(message)).as_bool())
        }
        Request::FileSavedMedia { album, since_ms } => file_saved_media(album, since_ms),
    }
}

struct IosBridge;

impl Bridge for IosBridge {
    fn deliver(&self, bytes: &[u8]) {
        crate::phoenix::settings::AstralPhoenixDeliver(bytes.as_ptr(), bytes.len());
    }

    fn request(&self, request: Request) -> Reply {
        autoreleasepool(|_| answer(&request))
    }

    fn log(&self, line: &str) {
        log_line(line);
    }
}

pub fn attach() {
    main_async(|| {
        read_push_registered();
    });
    app::state::share_wire_lock(
        crate::phoenix::settings::AstralPhoenixLockWire,
        crate::phoenix::settings::AstralPhoenixUnlockWire,
    );
    app::set_bridge(Arc::new(IosBridge));
}
