use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, class, define_class, msg_send, sel};
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSArray, NSString};

use crate::phoenix::image::window;

const SAMPLE_SECONDS: f64 = 0.5;
const FONT_SIZE: CGFloat = 12.0;
const CENTER_ALIGNMENT: isize = 1;
const CORNER_RADIUS: CGFloat = 6.0;
const BACKGROUND_ALPHA: CGFloat = 0.6;
const TRAILING_INSET: CGFloat = -8.0;
const TOP_INSET: CGFloat = 4.0;
const WIDTH: CGFloat = 64.0;
const HEIGHT: CGFloat = 20.0;
const WINDOW_ATTEMPTS: u32 = 30;
const RETRY_DELAY: Duration = Duration::from_secs(1);

static REQUEST: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" {
    static UIFontWeightSemibold: CGFloat;
    static NSRunLoopCommonModes: &'static NSString;
}

#[derive(Default)]
struct Sample {
    label: RefCell<Option<Retained<AnyObject>>>,
    link: RefCell<Option<Retained<AnyObject>>>,
    frames: Cell<usize>,
    start: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralFpsCounter"]
    #[ivars = Sample]
    struct FpsCounter;

    impl FpsCounter {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &AnyObject) {
            let sample = self.ivars();
            let timestamp: f64 = unsafe { msg_send![link, timestamp] };
            if sample.start.get() == 0.0 {
                sample.start.set(timestamp);
            }
            sample.frames.set(sample.frames.get() + 1);
            let elapsed = timestamp - sample.start.get();
            if elapsed < SAMPLE_SECONDS {
                return;
            }
            let rate = sample.frames.get() as f64 / elapsed;
            if let Some(label) = sample.label.borrow().as_ref() {
                let text = NSString::from_str(&format!("{rate:.0} FPS"));
                let _: () = unsafe { msg_send![&**label, setText: &*text] };
                let parent: Option<Retained<AnyObject>> = unsafe { msg_send![&**label, superview] };
                if let Some(parent) = parent {
                    let _: () = unsafe { msg_send![&*parent, bringSubviewToFront: &**label] };
                }
            }
            sample.frames.set(0);
            sample.start.set(timestamp);
        }
    }
);

thread_local! {
    static COUNTER: RefCell<Option<Retained<FpsCounter>>> = const { RefCell::new(None) };
}

fn make_label() -> Retained<AnyObject> {
    let label: Retained<AnyObject> = unsafe { msg_send![class!(UILabel), new] };
    let font: Retained<AnyObject> = unsafe {
        msg_send![class!(UIFont), monospacedDigitSystemFontOfSize: FONT_SIZE, weight: UIFontWeightSemibold]
    };
    let white: Retained<AnyObject> = unsafe { msg_send![class!(UIColor), whiteColor] };
    let shade: Retained<AnyObject> = unsafe {
        msg_send![class!(UIColor), colorWithWhite: 0.0 as CGFloat, alpha: BACKGROUND_ALPHA]
    };
    let layer: Retained<AnyObject> = unsafe { msg_send![&*label, layer] };
    unsafe {
        let _: () = msg_send![&*label, setFont: &*font];
        let _: () = msg_send![&*label, setTextColor: &*white];
        let _: () = msg_send![&*label, setBackgroundColor: &*shade];
        let _: () = msg_send![&*label, setTextAlignment: CENTER_ALIGNMENT];
        let _: () = msg_send![&*layer, setCornerRadius: CORNER_RADIUS];
        let _: () = msg_send![&*layer, setMasksToBounds: true];
        let _: () = msg_send![&*layer, setZPosition: CGFloat::MAX];
        let _: () = msg_send![&*label, setUserInteractionEnabled: false];
        let _: () = msg_send![&*label, setText: &*NSString::from_str("-- FPS")];
        let _: () = msg_send![&*label, setTranslatesAutoresizingMaskIntoConstraints: false];
    }
    label
}

fn anchor(view: &AnyObject, name: objc2::runtime::Sel) -> Retained<AnyObject> {
    unsafe { msg_send![view, performSelector: name] }
}

fn pin(label: &AnyObject, window: &AnyObject) {
    let guide: Retained<AnyObject> = unsafe { msg_send![window, safeAreaLayoutGuide] };
    let trailing = anchor(label, sel!(trailingAnchor));
    let top = anchor(label, sel!(topAnchor));
    let constraints: [Retained<AnyObject>; 4] = unsafe {
        [
            msg_send![&*trailing, constraintEqualToAnchor: &*anchor(&guide, sel!(trailingAnchor)), constant: TRAILING_INSET],
            msg_send![&*top, constraintEqualToAnchor: &*anchor(&guide, sel!(topAnchor)), constant: TOP_INSET],
            msg_send![&*anchor(label, sel!(widthAnchor)), constraintEqualToConstant: WIDTH],
            msg_send![&*anchor(label, sel!(heightAnchor)), constraintEqualToConstant: HEIGHT],
        ]
    };
    let list = NSArray::from_retained_slice(&constraints);
    let _: () = unsafe { msg_send![class!(NSLayoutConstraint), activateConstraints: &*list] };
}

fn start(window: &AnyObject) -> Retained<FpsCounter> {
    let counter = FpsCounter::alloc().set_ivars(Sample::default());
    let counter: Retained<FpsCounter> = unsafe { msg_send![super(counter), init] };
    let label = make_label();
    let _: () = unsafe { msg_send![window, addSubview: &*label] };
    pin(&label, window);
    let link: Retained<AnyObject> = unsafe {
        msg_send![class!(CADisplayLink), displayLinkWithTarget: &*counter, selector: sel!(tick:)]
    };
    let run_loop: Retained<AnyObject> = unsafe { msg_send![class!(NSRunLoop), mainRunLoop] };
    let _: () =
        unsafe { msg_send![&*link, addToRunLoop: &*run_loop, forMode: NSRunLoopCommonModes] };
    counter.ivars().label.replace(Some(label));
    counter.ivars().link.replace(Some(link));
    counter
}

fn stop(counter: &FpsCounter) {
    if let Some(link) = counter.ivars().link.take() {
        let _: () = unsafe { msg_send![&*link, invalidate] };
    }
    if let Some(label) = counter.ivars().label.take() {
        let _: () = unsafe { msg_send![&*label, removeFromSuperview] };
    }
}

fn show(on: bool, request: u64, attempts: u32) {
    if MainThreadMarker::new().is_none() || REQUEST.load(Ordering::Acquire) != request {
        return;
    }
    COUNTER.with_borrow_mut(|counter| {
        if let Some(previous) = counter.take() {
            stop(&previous);
        }
        if !on {
            return;
        }
        *counter = window().map(|window| start(&window));
        if counter.is_none() && attempts > 0 {
            let later = DispatchTime::try_from(RETRY_DELAY).unwrap_or(DispatchTime::NOW);
            let _ = DispatchQueue::main().after(later, move || show(on, request, attempts - 1));
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralShowFpsOverlay(on: Bool) {
    let on = on.as_bool();
    let request = REQUEST.fetch_add(1, Ordering::AcqRel) + 1;
    DispatchQueue::main().exec_async(move || show(on, request, WINDOW_ATTEMPTS));
}
