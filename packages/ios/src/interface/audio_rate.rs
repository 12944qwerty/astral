use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::{NSBundle, NSHashTable, NSURL};

use crate::runtime::shared::Shared;
use crate::runtime::swizzle::{Kind, class, replace};

type PlayerAction = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;

static RATE: AtomicU32 = AtomicU32::new(0x3F80_0000);
static PLAYERS: OnceLock<Mutex<Shared<NSHashTable<AnyObject>>>> = OnceLock::new();
static ORIGINAL_PREPARE: OnceLock<PlayerAction> = OnceLock::new();
static ORIGINAL_PLAY: OnceLock<PlayerAction> = OnceLock::new();

fn rate() -> f32 {
    f32::from_bits(RATE.load(Ordering::Relaxed))
}

fn players() -> &'static Mutex<Shared<NSHashTable<AnyObject>>> {
    PLAYERS.get_or_init(|| Mutex::new(Shared(NSHashTable::weakObjectsHashTable())))
}

fn follows(player: &AnyObject) -> bool {
    let url: Option<Retained<NSURL>> = unsafe { msg_send![player, url] };
    let Some(path) = url
        .and_then(|url| url.URLByStandardizingPath())
        .and_then(|url| url.path())
    else {
        return false;
    };
    path.length() > 0 && !path.hasPrefix(&NSBundle::mainBundle().bundlePath())
}

fn apply(player: &AnyObject) {
    if !follows(player) {
        return;
    }
    let _: () = unsafe { msg_send![player, setEnableRate: true] };
    let _: () = unsafe { msg_send![player, setRate: rate()] };
    if let Ok(players) = players().lock() {
        players.0.addObject(Some(player));
    }
}

unsafe extern "C-unwind" fn prepare(player: *mut AnyObject, selector: Sel) -> Bool {
    if let Some(current) = unsafe { player.as_ref() }.filter(|current| follows(current)) {
        let _: () = unsafe { msg_send![current, setEnableRate: true] };
    }
    ORIGINAL_PREPARE
        .get()
        .map_or(Bool::NO, |original| unsafe { original(player, selector) })
}

unsafe extern "C-unwind" fn play(player: *mut AnyObject, selector: Sel) -> Bool {
    if let Some(current) = unsafe { player.as_ref() } {
        apply(current);
    }
    ORIGINAL_PLAY
        .get()
        .map_or(Bool::NO, |original| unsafe { original(player, selector) })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSetAudioRate(new_rate: f32) -> Bool {
    RATE.store(new_rate.to_bits(), Ordering::Relaxed);
    let current = players()
        .lock()
        .map(|players| Shared(players.0.allObjects()))
        .ok();
    DispatchQueue::main().exec_async(move || {
        let Some(current) = current else {
            return;
        };
        for player in &current.0 {
            let _: () = unsafe { msg_send![&*player, setRate: new_rate] };
        }
    });
    Bool::YES
}

fn hook(
    player: &objc2::runtime::AnyClass,
    selector: Sel,
    replacement: PlayerAction,
    slot: &OnceLock<PlayerAction>,
) {
    let replacement = unsafe { core::mem::transmute::<PlayerAction, Imp>(replacement) };
    if let Some(original) = unsafe { replace(player, &Kind::Instance, selector, replacement) } {
        let _ = slot.set(unsafe { core::mem::transmute::<Imp, PlayerAction>(original) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallAudioRate() {
    let Some(player) = class(c"AVAudioPlayer") else {
        return;
    };
    if ORIGINAL_PLAY.get().is_some() {
        return;
    }
    players();
    hook(player, sel!(prepareToPlay), prepare, &ORIGINAL_PREPARE);
    hook(player, sel!(play), play, &ORIGINAL_PLAY);
}
