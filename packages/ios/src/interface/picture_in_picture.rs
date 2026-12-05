use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::sync::Arc;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, Message, class, define_class, msg_send,
};
use objc2_core_foundation::{CGFloat, CGRect};
use objc2_foundation::{NSArray, NSString};

use crate::runtime::shared::Shared;

const RESUME_DELAY: Duration = Duration::from_millis(300);
const START_RETRY: Duration = Duration::from_millis(200);
const START_ATTEMPTS: u32 = 10;
const NO_OPTIONS: usize = 0;

unsafe extern "C" {
    static AVAudioSessionCategoryPlayback: &'static NSString;
    static AVAudioSessionModeMoviePlayback: &'static NSString;
}

#[derive(Default)]
struct Following {
    player: RefCell<Option<Weak<AnyObject>>>,
}

fn resume(player: Option<&Weak<AnyObject>>) {
    let Some(player) = player.and_then(Weak::load) else {
        return;
    };
    let rate: f32 = unsafe { msg_send![&*player, rate] };
    if rate == 0.0 {
        let _: () = unsafe { msg_send![&*player, play] };
    }
}

fn emit(active: bool) {
    use astral_core::lua::enums::Event;
    let event = if active {
        Event::PictureInPictureStart
    } else {
        Event::PictureInPictureStop
    };
    astral_core::app::emit_event(event.value());
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralPictureInPictureDelegate"]
    #[ivars = Following]
    struct PipDelegate;

    impl PipDelegate {
        #[unsafe(method(pictureInPictureControllerDidStartPictureInPicture:))]
        fn did_start(&self, _controller: &AnyObject) {
            let player = self.ivars().player.borrow().clone();
            resume(player.as_ref());
            let later = DispatchTime::try_from(RESUME_DELAY).unwrap_or(DispatchTime::NOW);
            let player = crate::runtime::shared::Sendable(player);
            let _ = DispatchQueue::main().after(later, move || resume(player.into_inner().as_ref()));
            emit(true);
        }

        #[unsafe(method(pictureInPictureControllerDidStopPictureInPicture:))]
        fn did_stop(&self, _controller: &AnyObject) {
            emit(false);
        }
    }
);

thread_local! {
    static CONTROLLER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<PipDelegate>>> = const { RefCell::new(None) };
}

fn collect_player_layers(
    layer: &AnyObject,
    player_layer: &AnyClass,
    found: &mut Vec<Retained<AnyObject>>,
) {
    let matches: bool = unsafe { msg_send![layer, isKindOfClass: player_layer] };
    if matches {
        let player: Option<Retained<AnyObject>> = unsafe { msg_send![layer, player] };
        let hidden: bool = unsafe { msg_send![layer, isHidden] };
        if player.is_some() && !hidden {
            found.push(layer.retain());
        }
    }
    let sublayers: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![layer, sublayers] };
    for sublayer in sublayers.iter().flat_map(|list| list.iter()) {
        collect_player_layers(&sublayer, player_layer, found);
    }
}

fn area(layer: &AnyObject) -> CGFloat {
    let bounds: CGRect = unsafe { msg_send![layer, bounds] };
    bounds.size.width * bounds.size.height
}

fn largest_player_layer() -> Option<Retained<AnyObject>> {
    let player_layer = AnyClass::get(c"AVPlayerLayer")?;
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    let window_scene = class!(UIWindowScene);
    let mut found = Vec::new();
    for scene in &scenes {
        let is_window_scene: bool = unsafe { msg_send![&*scene, isKindOfClass: window_scene] };
        if !is_window_scene {
            continue;
        }
        let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
        for window in &windows {
            let hidden: bool = unsafe { msg_send![&*window, isHidden] };
            if !hidden {
                let layer: Retained<AnyObject> = unsafe { msg_send![&*window, layer] };
                collect_player_layers(&layer, player_layer, &mut found);
            }
        }
    }
    found.into_iter().reduce(|best, layer| {
        if area(&layer) > area(&best) {
            layer
        } else {
            best
        }
    })
}

fn is_current(controller: &AnyObject) -> bool {
    CONTROLLER.with_borrow(|current| {
        current
            .as_deref()
            .is_some_and(|current| core::ptr::eq(current, controller))
    })
}

fn start_when_possible(controller: Retained<AnyObject>, attempts: u32) {
    if !is_current(&controller) {
        return;
    }
    let possible: bool = unsafe { msg_send![&*controller, isPictureInPicturePossible] };
    if possible {
        let _: () = unsafe { msg_send![&*controller, startPictureInPicture] };
        return;
    }
    if attempts == 0 {
        astral_core::support::log::log(
            astral_core::support::log::WARNING,
            astral_core::support::log::DEFAULT_CATEGORY,
            "Failed to start picture in picture: never became possible",
        );
        return;
    }
    let later = DispatchTime::try_from(START_RETRY).unwrap_or(DispatchTime::NOW);
    let controller = Shared(controller);
    let _ = DispatchQueue::main().after(later, move || {
        start_when_possible(controller.get().retain(), attempts - 1)
    });
}

fn activate_playback_session() {
    let session: Retained<AnyObject> = unsafe { msg_send![class!(AVAudioSession), sharedInstance] };
    let mut failure: *mut AnyObject = core::ptr::null_mut();
    let set: Bool = unsafe {
        msg_send![&*session, setCategory: AVAudioSessionCategoryPlayback, mode: AVAudioSessionModeMoviePlayback, options: NO_OPTIONS, error: &mut failure]
    };
    if !set.as_bool() {
        let reason: Option<Retained<NSString>> = unsafe { failure.as_ref() }
            .and_then(|error| unsafe { msg_send![error, localizedDescription] });
        astral_core::support::log::log(
            astral_core::support::log::WARNING,
            astral_core::support::log::DEFAULT_CATEGORY,
            &format!(
                "Failed to set the playback audio session for picture in picture: {}",
                reason.map(|text| text.to_string()).unwrap_or_default()
            ),
        );
    }
    let nothing: *mut *mut AnyObject = core::ptr::null_mut();
    let _: Bool = unsafe { msg_send![&*session, setActive: true, error: nothing] };
}

fn controller_for(layer: &AnyObject) -> Retained<AnyObject> {
    let existing = CONTROLLER.with_borrow(Clone::clone);
    if let Some(existing) = existing.as_deref() {
        let active: bool = unsafe { msg_send![existing, isPictureInPictureActive] };
        if active {
            let _: () = unsafe { msg_send![existing, stopPictureInPicture] };
        }
        let current: Option<Retained<AnyObject>> = unsafe { msg_send![existing, playerLayer] };
        if current
            .as_deref()
            .is_some_and(|current| core::ptr::eq(current, layer))
        {
            return existing.retain();
        }
        let nothing: *mut AnyObject = core::ptr::null_mut();
        let _: () = unsafe { msg_send![existing, setDelegate: nothing] };
    }
    let controller: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(AVPictureInPictureController), alloc], initWithPlayerLayer: layer]
    };
    CONTROLLER.with_borrow_mut(|stored| *stored = Some(controller.clone()));
    controller
}

fn delegate() -> Retained<PipDelegate> {
    DELEGATE.with_borrow_mut(|stored| {
        stored
            .get_or_insert_with(|| {
                let fresh = PipDelegate::alloc().set_ivars(Following::default());
                unsafe { msg_send![super(fresh), init] }
            })
            .clone()
    })
}

fn start() -> bool {
    let Some(layer) = largest_player_layer() else {
        return false;
    };
    activate_playback_session();
    let controller = controller_for(&layer);
    let delegate = delegate();
    let player: Option<Retained<AnyObject>> = unsafe { msg_send![&*layer, player] };
    delegate
        .ivars()
        .player
        .replace(player.as_deref().map(Weak::new));
    let _: () = unsafe { msg_send![&*controller, setDelegate: &*delegate] };
    start_when_possible(controller, START_ATTEMPTS);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralStartPictureInPicture(_width: CGFloat, _height: CGFloat) -> Bool {
    let supported: bool = unsafe {
        msg_send![
            class!(AVPictureInPictureController),
            isPictureInPictureSupported
        ]
    };
    if !supported {
        return Bool::NO;
    }
    if MainThreadMarker::new().is_some() {
        return Bool::new(start());
    }
    let started = Arc::new(AtomicBool::new(false));
    let result = started.clone();
    DispatchQueue::main().exec_sync(move || result.store(start(), Ordering::Release));
    Bool::new(started.load(Ordering::Acquire))
}
