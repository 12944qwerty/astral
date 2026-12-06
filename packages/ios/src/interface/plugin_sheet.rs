use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::ptr::NonNull;
use std::collections::HashMap;
use std::sync::OnceLock;

use astral_core::app;
use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, class, define_class, msg_send, sel,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange, NSString, NSURL};
use objc2_ui_kit::{UIEdgeInsets, UIResponder, UIView, UIViewController};
use serde_json::{Map, Value, json};

use crate::phoenix::image::top_controller;
use crate::runtime::bridging::json_value;
use crate::runtime::core_graphics::CGImage;
use crate::runtime::shared::{Sendable, Shared};
use crate::runtime::ui::{
    UIFontWeightBold, UIFontWeightMedium, UIFontWeightRegular, UIFontWeightSemibold, activate,
    anchor, color, discord_font, equal, fixed, rgb, without_autoresizing,
};

const INSET: CGFloat = 16.0;
const FILL_MINIMUM_HEIGHT: CGFloat = 140.0;
const CORNER_RADIUS: CGFloat = 8.0;
const MAXIMUM_INPUT: usize = 4000;
const COMPACT_PLACEHOLDER_HEIGHT: CGFloat = 320.0;
const LARGE_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAXIMUM_FRAMES: usize = 100;
const MINIMUM_FRAME_DELAY: f64 = 0.02;
const HORIZONTAL: isize = 0;
const VERTICAL: isize = 1;
const ALIGN_FILL: isize = 0;
const ALIGN_TOP: isize = 1;
const ALIGN_CENTER: isize = 3;
const FILL_EQUALLY: isize = 1;
const TEXT_CENTER: isize = 1;
const TEXT_RIGHT: isize = 2;
const TEXT_NATURAL: isize = 4;
const ASPECT_FIT: isize = 1;
const ALWAYS_TEMPLATE: isize = 2;
const ASPECT_FILL: isize = 2;
const CONTENT_CENTER: isize = 4;
const DISMISS_INTERACTIVE: isize = 2;
const SYMBOL_SEMIBOLD: isize = 6;
const PAGE_SHEET: isize = 1;
const LIGHT_STYLE: isize = 1;
const GESTURE_BEGAN: isize = 1;
const UNDERLINE_SINGLE: isize = 1;
const TRAIT_ITALIC: u32 = 1;
const TRAIT_BOLD: u32 = 1 << 1;
const CORNER_FIXED: isize = -1;
const CORNER_CAPSULE: isize = 4;
const TOUCH_UP_INSIDE: usize = 1 << 6;
const PRIORITY_LOW: f32 = 250.0;
const PRIORITY_REQUIRED: f32 = 1000.0;
const PRIORITY_LOWEST: f32 = 1.0;
const RETAIN_NONATOMIC: usize = 1;
const LONG_PRESS_DURATION: f64 = 0.35;
const SYMBOLS: [(&str, &str); 13] = [
    ("thumbs_up", "hand.thumbsup.fill"),
    ("thumbs_down", "hand.thumbsdown.fill"),
    ("star", "star.fill"),
    ("star_outline", "star"),
    ("voice_normal", "speaker.wave.2.fill"),
    ("chevron_right", "chevron.right"),
    ("flag", "flag.fill"),
    ("deny", "nosign"),
    ("trash", "trash.fill"),
    ("info", "info.circle.fill"),
    ("link", "link"),
    ("file", "doc.fill"),
    ("warning", "exclamationmark.triangle.fill"),
];

unsafe extern "C" {
    static NSFontAttributeName: &'static NSString;
    static NSForegroundColorAttributeName: &'static NSString;
    static NSBackgroundColorAttributeName: &'static NSString;
    static NSUnderlineStyleAttributeName: &'static NSString;
    static NSStrikethroughStyleAttributeName: &'static NSString;
    static UITextViewTextDidChangeNotification: &'static NSString;
    static AVPlayerItemDidPlayToEndTimeNotification: &'static NSString;
    static AVLayerVideoGravityResizeAspect: &'static NSString;
    static kCGImagePropertyGIFDictionary: &'static NSString;
    static kCGImagePropertyGIFUnclampedDelayTime: &'static NSString;
    static kCGImagePropertyGIFDelayTime: &'static NSString;
    fn CGImageSourceCreateWithData(
        data: *const AnyObject,
        options: *const AnyObject,
    ) -> *mut c_void;
    fn CGImageSourceGetCount(source: *const c_void) -> usize;
    fn CGImageSourceCreateImageAtIndex(
        source: *const c_void,
        index: usize,
        options: *const AnyObject,
    ) -> *mut CGImage;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: *const c_void,
        index: usize,
        options: *const AnyObject,
    ) -> *mut AnyObject;
    fn CGImageRelease(image: *mut CGImage);
    fn CFRelease(object: *const c_void);
    fn objc_setAssociatedObject(
        object: *mut AnyObject,
        key: *const c_void,
        value: *mut AnyObject,
        policy: usize,
    );
    fn objc_getAssociatedObject(object: *const AnyObject, key: *const c_void) -> *mut AnyObject;
}

static BASE_FONT_KEY: u8 = 0;

thread_local! {
    static SHEETS: RefCell<HashMap<u64, Retained<PluginSheet>>> = RefCell::new(HashMap::new());
}

fn images() -> &'static AnyObject {
    static IMAGES: OnceLock<Shared<AnyObject>> = OnceLock::new();
    IMAGES
        .get_or_init(|| Shared(unsafe { msg_send![class!(NSCache), new] }))
        .get()
}

fn cached_image(address: &str) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![images(), objectForKey: &*NSString::from_str(address)] }
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn pointer(object: &AnyObject) -> usize {
    core::ptr::from_ref(object) as usize
}

fn hex(value: u32) -> Retained<AnyObject> {
    let [_, red, green, blue] = value.to_be_bytes();
    rgb(red, green, blue)
}

fn with_alpha(color: &AnyObject, alpha: u32) -> Retained<AnyObject> {
    let alpha = CGFloat::from(alpha as u8) / 255.0;
    unsafe { msg_send![color, colorWithAlphaComponent: alpha] }
}

fn themed(dark: u32, light: u32) -> Retained<AnyObject> {
    let (dark, light) = (hex(dark), hex(light));
    let provider = RcBlock::new(move |traits: NonNull<AnyObject>| -> *mut AnyObject {
        let style: isize = unsafe { msg_send![traits.as_ref(), userInterfaceStyle] };
        let chosen = if style == LIGHT_STYLE { &light } else { &dark };
        Retained::as_ptr(chosen).cast_mut()
    });
    unsafe { msg_send![class!(UIColor), colorWithDynamicProvider: &*provider] }
}

fn sheet_background() -> Retained<AnyObject> {
    themed(0x23_2428, 0xF2_F3F5)
}

fn surface_color() -> Retained<AnyObject> {
    themed(0x2B_2D31, 0xFF_FFFF)
}

fn code_background() -> Retained<AnyObject> {
    themed(0x1E_1F22, 0xE3_E5E8)
}

fn primary_text() -> Retained<AnyObject> {
    themed(0xF2_F3F5, 0x06_0607)
}

fn muted_text() -> Retained<AnyObject> {
    themed(0xB5_BAC1, 0x4E_5058)
}

fn divider_color() -> Retained<AnyObject> {
    themed(0x3F_4147, 0xD4_D7DC)
}

fn named_color(name: &str) -> Option<Retained<AnyObject>> {
    match name {
        "muted" => Some(muted_text()),
        "primary" => Some(primary_text()),
        "link" => Some(themed(0x00_A8FC, 0x00_6CE7)),
        "positive" => Some(themed(0x23_A55A, 0x1F_8B4C)),
        "danger" => Some(themed(0xF2_3F43, 0xDA_373C)),
        _ => None,
    }
}

fn hex_color(text: &str) -> Option<Retained<AnyObject>> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    let parsed = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(hex(parsed)),
        8 => Some(with_alpha(&hex(parsed & 0xFF_FFFF), parsed >> 24)),
        _ => None,
    }
}

fn color_value(value: &Value, fallback: Retained<AnyObject>) -> Retained<AnyObject> {
    match value {
        Value::Number(number) => {
            let argb = number
                .as_u64()
                .and_then(|argb| u32::try_from(argb).ok())
                .unwrap_or(0);
            let base = hex(argb & 0xFF_FFFF);
            let alpha = argb >> 24;
            if alpha == 0 {
                base
            } else {
                with_alpha(&base, alpha)
            }
        }
        Value::String(text) => named_color(text)
            .or_else(|| hex_color(text))
            .unwrap_or(fallback),
        _ => fallback,
    }
}

fn number(item: &Value, key: &str, fallback: CGFloat) -> CGFloat {
    item[key].as_f64().unwrap_or(fallback)
}

fn text_value(item: &Value, key: &str) -> String {
    match &item[key] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => if *flag { "1" } else { "0" }.to_owned(),
        _ => String::new(),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => text.trim_start().starts_with([
            'y', 'Y', 't', 'T', '1', '2', '3', '4', '5', '6', '7', '8', '9',
        ]),
        _ => false,
    }
}

fn spec_flag(spec: &Value, key: &str, fallback: bool) -> bool {
    match &spec[key] {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        _ => fallback,
    }
}

fn has(item: &Value, key: &str) -> bool {
    item.get(key).is_some_and(|value| !value.is_null())
}

fn shape_of(value: &Value) -> Value {
    match value {
        Value::Array(children) => children.iter().map(shape_of).collect(),
        Value::Object(object) => {
            let kind = object
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let label = kind == "text" || kind == "heading";
            object
                .iter()
                .filter(|(key, _)| !(label && (*key == "text" || *key == "color")))
                .filter(|(key, _)| !(kind == "input" && *key == "value"))
                .map(|(key, child)| (key.clone(), shape_of(child)))
                .collect::<Map<String, Value>>()
                .into()
        }
        other => other.clone(),
    }
}

/// The header's spec without what was typed into its keyed inputs, which
/// keep their text across updates, to tell whether an update changed it.
fn header_identity(value: &Value) -> Value {
    match value {
        Value::Array(children) => children.iter().map(header_identity).collect(),
        Value::Object(object) => {
            let keyed_input =
                text_value(value, "type") == "input" && !text_value(value, "key").is_empty();
            object
                .iter()
                .filter(|(key, _)| !(keyed_input && *key == "value"))
                .map(|(key, child)| (key.clone(), header_identity(child)))
                .collect::<Map<String, Value>>()
                .into()
        }
        other => other.clone(),
    }
}

fn item_list(value: &Value) -> Vec<Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
        .cloned()
        .collect()
}

fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn run_range(run: &Value) -> Option<NSRange> {
    let from = usize::try_from(run["from"].as_u64()?).ok()?;
    let to = usize::try_from(run["to"].as_u64()?).ok()?;
    (to > from).then(|| NSRange::new(from, to - from))
}

fn mono_font(size: CGFloat) -> Retained<AnyObject> {
    let named: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(UIFont), fontWithName: &*ns("ggmono-Normal"), size: size] };
    named.unwrap_or_else(|| unsafe {
        msg_send![class!(UIFont), monospacedSystemFontOfSize: size, weight: UIFontWeightRegular]
    })
}

fn frame_delay(source: *const c_void, index: usize) -> f64 {
    let properties = unsafe {
        Retained::from_raw(CGImageSourceCopyPropertiesAtIndex(
            source,
            index,
            core::ptr::null(),
        ))
    };
    let gif: Option<Retained<AnyObject>> = properties.and_then(|properties| unsafe {
        msg_send![&*properties, objectForKey: kCGImagePropertyGIFDictionary]
    });
    let delay: Option<Retained<AnyObject>> = gif.and_then(|gif| {
        let unclamped: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*gif, objectForKey: kCGImagePropertyGIFUnclampedDelayTime] };
        unclamped
            .or_else(|| unsafe { msg_send![&*gif, objectForKey: kCGImagePropertyGIFDelayTime] })
    });
    let seconds: f64 = delay.map_or(0.0, |delay| unsafe { msg_send![&*delay, doubleValue] });
    seconds.max(MINIMUM_FRAME_DELAY)
}

fn still_image(data: &NSData) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![class!(UIImage), imageWithData: data] }
}

fn preview_image(data: &NSData) -> Option<Retained<AnyObject>> {
    if data.length() > LARGE_IMAGE_BYTES {
        return still_image(data);
    }
    let source =
        unsafe { CGImageSourceCreateWithData(core::ptr::from_ref(data).cast(), core::ptr::null()) };
    if source.is_null() {
        return still_image(data);
    }
    let count = unsafe { CGImageSourceGetCount(source) };
    if !(2..=MAXIMUM_FRAMES).contains(&count) {
        unsafe { CFRelease(source) };
        return still_image(data);
    }
    let mut frames: Vec<Retained<AnyObject>> = Vec::with_capacity(count);
    let mut duration = 0.0;
    for index in 0..count {
        let frame = unsafe { CGImageSourceCreateImageAtIndex(source, index, core::ptr::null()) };
        if frame.is_null() {
            continue;
        }
        frames.push(unsafe { msg_send![class!(UIImage), imageWithCGImage: frame.cast_const()] });
        unsafe { CGImageRelease(frame) };
        duration += frame_delay(source, index);
    }
    unsafe { CFRelease(source) };
    if frames.len() < 2 {
        return still_image(data);
    }
    let list = NSArray::from_retained_slice(&frames);
    let animated: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(UIImage), animatedImageWithImages: &*list, duration: duration] };
    animated.or_else(|| frames.into_iter().next())
}

fn on_main(work: impl FnOnce() + 'static) {
    let work = Sendable(work);
    DispatchQueue::main().exec_async(move || (work.into_inner())());
}

fn load_image(address: &str, completion: impl Fn(&AnyObject) + 'static) {
    if let Some(cached) = cached_image(address) {
        completion(&cached);
        return;
    }
    if !address.starts_with("https://") {
        return;
    }
    let Some(url) = NSURL::URLWithString(&ns(address)) else {
        return;
    };
    let address = address.to_owned();
    let address_key = address.clone();
    let job = Sendable((url, completion));
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::UserInitiated,
    ))
    .exec_async(move || {
        let (url, completion) = job.into_inner();
        let completion = Sendable(completion);
        let deliver = move |data: Option<Retained<NSData>>| {
            let Some(image) = data.as_deref().and_then(preview_image) else {
                return;
            };
            let _: () = unsafe { msg_send![images(), setObject: &*image, forKey: &*ns(&address)] };
            let job = Sendable((image, completion));
            DispatchQueue::main().exec_async(move || {
                let (image, completion) = job.into_inner();
                (completion.into_inner())(&image);
            });
        };
        if let Some(bytes) = astral_core::support::image_cache::read(&address_key) {
            deliver(Some(NSData::with_bytes(&bytes)));
            return;
        }
        let deliver = Sendable(RefCell::new(Some(deliver)));
        let handler = RcBlock::new(
            move |data: *mut NSData, _response: *mut AnyObject, _error: *mut AnyObject| {
                if let Some(deliver) = deliver.0.borrow_mut().take() {
                    deliver(unsafe { Retained::retain(data) });
                }
            },
        );
        let session: Retained<AnyObject> =
            unsafe { msg_send![class!(NSURLSession), sharedSession] };
        let task: Retained<AnyObject> =
            unsafe { msg_send![&*session, dataTaskWithURL: &*url, completionHandler: &*handler] };
        let _: () = unsafe { msg_send![&*task, resume] };
    });
}

fn base_font_key() -> *const c_void {
    core::ptr::from_ref(&BASE_FONT_KEY).cast()
}

fn base_font(label: &AnyObject) -> Retained<AnyObject> {
    let stored = unsafe { Retained::retain(objc_getAssociatedObject(label, base_font_key())) };
    stored.unwrap_or_else(|| unsafe { msg_send![label, font] })
}

fn remember_base_font(label: &AnyObject, font: &AnyObject) {
    unsafe {
        objc_setAssociatedObject(
            core::ptr::from_ref(label).cast_mut(),
            base_font_key(),
            core::ptr::from_ref(font).cast_mut(),
            RETAIN_NONATOMIC,
        );
    };
}

fn new_view(name: &AnyClass) -> Retained<AnyObject> {
    let view: Retained<AnyObject> = unsafe { msg_send![name, new] };
    view
}

fn vertical_stack(spacing: CGFloat) -> Retained<AnyObject> {
    let stack = new_view(class!(UIStackView));
    let _: () = unsafe { msg_send![&*stack, setAxis: VERTICAL] };
    let _: () = unsafe { msg_send![&*stack, setSpacing: spacing] };
    without_autoresizing(&stack);
    stack
}

fn set_hugging(view: &AnyObject, priority: f32, axis: isize) {
    let _: () = unsafe { msg_send![view, setContentHuggingPriority: priority, forAxis: axis] };
}

fn set_resistance(view: &AnyObject, priority: f32, axis: isize) {
    let _: () = unsafe {
        msg_send![view, setContentCompressionResistancePriority: priority, forAxis: axis]
    };
}

fn at_least(dimension: &AnyObject, constant: CGFloat) -> Retained<AnyObject> {
    unsafe { msg_send![dimension, constraintGreaterThanOrEqualToConstant: constant] }
}

fn set_active(constraint: &AnyObject, active: bool) {
    let _: () = unsafe { msg_send![constraint, setActive: active] };
}

fn set_constant(constraint: &AnyObject, constant: CGFloat) {
    let _: () = unsafe { msg_send![constraint, setConstant: constant] };
}

fn set_text(object: &AnyObject, text: &str) {
    let _: () = unsafe { msg_send![object, setText: &*ns(text)] };
}

fn text_of(object: &AnyObject) -> String {
    let text: Option<Retained<NSString>> = unsafe { msg_send![object, text] };
    text.map(|text| text.to_string()).unwrap_or_default()
}

fn layer_of(view: &AnyObject) -> Retained<AnyObject> {
    unsafe { msg_send![view, layer] }
}

fn set_corner_radius(view: &AnyObject, radius: CGFloat) {
    let _: () = unsafe { msg_send![&*layer_of(view), setCornerRadius: radius] };
}

fn clip(view: &AnyObject) {
    let _: () = unsafe { msg_send![view, setClipsToBounds: true] };
}

fn size_constraints(view: &AnyObject, width: CGFloat, height: CGFloat) {
    activate(&[
        fixed(&anchor(view, sel!(widthAnchor)), width),
        fixed(&anchor(view, sel!(heightAnchor)), height),
    ]);
}

fn add_arranged(stack: &AnyObject, view: &AnyObject) {
    let _: () = unsafe { msg_send![stack, addArrangedSubview: view] };
}

fn clear_arranged(stack: &AnyObject) {
    let views: Retained<NSArray<UIView>> = unsafe { msg_send![stack, arrangedSubviews] };
    for view in &views {
        let _: () = unsafe { msg_send![&*view, removeFromSuperview] };
    }
}

fn arranged_count(stack: &AnyObject) -> usize {
    let views: Retained<NSArray<UIView>> = unsafe { msg_send![stack, arrangedSubviews] };
    views.count()
}

fn pin_edges(content: &AnyObject, container: &AnyObject, padding: CGFloat) {
    activate(&[
        equal(
            &anchor(content, sel!(topAnchor)),
            &anchor(container, sel!(topAnchor)),
            padding,
        ),
        equal(
            &anchor(content, sel!(bottomAnchor)),
            &anchor(container, sel!(bottomAnchor)),
            -padding,
        ),
        equal(
            &anchor(content, sel!(leadingAnchor)),
            &anchor(container, sel!(leadingAnchor)),
            padding,
        ),
        equal(
            &anchor(content, sel!(trailingAnchor)),
            &anchor(container, sel!(trailingAnchor)),
            -padding,
        ),
    ]);
}

fn observe_text(text: &AnyObject, change: impl Fn(&AnyObject) + 'static) -> Retained<AnyObject> {
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
    let weak_text = Weak::from_retained(&text.retain());
    let block = RcBlock::new(move |_: NonNull<AnyObject>| {
        if let Some(text) = weak_text.load() {
            change(&text);
        }
    });
    unsafe {
        msg_send![&*center, addObserverForName: UITextViewTextDidChangeNotification, object: text, queue: &*main, usingBlock: &*block]
    }
}

fn placeholder_for(text: &AnyObject, item: &Value) -> Retained<AnyObject> {
    let placeholder = new_view(class!(UILabel));
    set_text(&placeholder, &text_value(item, "placeholder"));
    let font: Retained<AnyObject> = unsafe { msg_send![text, font] };
    let _: () = unsafe { msg_send![&*placeholder, setFont: &*font] };
    let _: () = unsafe { msg_send![&*placeholder, setTextColor: &*muted_text()] };
    without_autoresizing(&placeholder);
    let _: () = unsafe { msg_send![&*placeholder, setHidden: !text_of(text).is_empty()] };
    placeholder
}

fn input_text_view(initial: &str) -> Retained<AnyObject> {
    let text = new_view(class!(UITextView));
    let _: () = unsafe { msg_send![&*text, setFont: &*discord_font(16.0, UIFontWeightRegular)] };
    let _: () = unsafe { msg_send![&*text, setTextColor: &*primary_text()] };
    let _: () = unsafe { msg_send![&*text, setScrollEnabled: false] };
    set_text(&text, initial);
    text
}

struct Views {
    title: Retained<AnyObject>,
    subtitle: Retained<AnyObject>,
    stack: Retained<AnyObject>,
    header_stack: Retained<AnyObject>,
    header_gap: Retained<AnyObject>,
    footer_stack: Retained<AnyObject>,
    footer_gap: Retained<AnyObject>,
    fill_height: Retained<AnyObject>,
    scroll: Retained<AnyObject>,
}

struct SheetState {
    sheet: u64,
    spec: RefCell<Value>,
    views: RefCell<Option<Views>>,
    actions: RefCell<HashMap<usize, String>>,
    long_actions: RefCell<HashMap<usize, String>>,
    inputs: RefCell<HashMap<usize, Retained<AnyObject>>>,
    keyed_inputs: RefCell<HashMap<String, Retained<AnyObject>>>,
    item_labels: RefCell<Vec<Retained<AnyObject>>>,
    rendered_shape: RefCell<Option<Value>>,
    kept_texts: RefCell<Option<HashMap<String, String>>>,
    observers: RefCell<Vec<Retained<AnyObject>>>,
    header: RefCell<Option<HeaderViews>>,
    finished: Cell<bool>,
    compact_height: Cell<CGFloat>,
    resizing: Cell<bool>,
}

impl SheetState {
    fn new(sheet: u64, spec: Value) -> Self {
        Self {
            sheet,
            spec: RefCell::new(spec),
            views: RefCell::new(None),
            actions: RefCell::default(),
            long_actions: RefCell::default(),
            inputs: RefCell::default(),
            keyed_inputs: RefCell::default(),
            item_labels: RefCell::default(),
            rendered_shape: RefCell::new(None),
            kept_texts: RefCell::new(None),
            observers: RefCell::default(),
            header: RefCell::new(None),
            finished: Cell::new(false),
            compact_height: Cell::new(0.0),
            resizing: Cell::new(false),
        }
    }
}

fn remove_observers(observers: Vec<Retained<AnyObject>>) {
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    for observer in observers {
        let _: () = unsafe { msg_send![&*center, removeObserver: &*observer] };
    }
}

impl Drop for SheetState {
    fn drop(&mut self) {
        remove_observers(self.observers.take());
        if let Some(header) = self.header.take() {
            remove_observers(header.observers);
        }
    }
}

/// The pinned header as last drawn, with what it registered. An update with
/// the same header keeps these views, so a search field there keeps its
/// focus and the keyboard while the items under it change.
struct HeaderViews {
    spec: Value,
    actions: HashMap<usize, String>,
    long_actions: HashMap<usize, String>,
    inputs: HashMap<usize, Retained<AnyObject>>,
    keyed_inputs: HashMap<String, Retained<AnyObject>>,
    item_labels: Vec<Retained<AnyObject>>,
    observers: Vec<Retained<AnyObject>>,
}

#[derive(Default)]
struct VideoState {
    player: RefCell<Option<Retained<AnyObject>>>,
    end_observer: RefCell<Option<Retained<AnyObject>>>,
}

impl Drop for VideoState {
    fn drop(&mut self) {
        if let Some(observer) = self.end_observer.take() {
            remove_observers(vec![observer]);
        }
        if let Some(player) = self.player.take() {
            let _: () = unsafe { msg_send![&*player, pause] };
        }
    }
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[name = "AstralSheetVideoView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = VideoState]
    struct VideoView;

    impl VideoView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static AnyClass {
            class!(AVPlayerLayer)
        }
    }
);

impl VideoView {
    fn create(address: &str, marker: MainThreadMarker) -> Retained<Self> {
        let view = Self::alloc(marker).set_ivars(VideoState::default());
        let view: Retained<Self> = unsafe { msg_send![super(view), initWithFrame: CGRect::ZERO] };
        let url = address
            .starts_with("https://")
            .then(|| NSURL::URLWithString(&ns(address)))
            .flatten();
        let Some(url) = url else {
            return view;
        };
        let player: Retained<AnyObject> =
            unsafe { msg_send![class!(AVPlayer), playerWithURL: &*url] };
        let _: () = unsafe { msg_send![&*player, setMuted: true] };
        let layer = layer_of(&view);
        let _: () = unsafe { msg_send![&*layer, setPlayer: &*player] };
        let _: () = unsafe { msg_send![&*layer, setVideoGravity: AVLayerVideoGravityResizeAspect] };
        let center: Retained<AnyObject> =
            unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
        let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
        let item: Option<Retained<AnyObject>> = unsafe { msg_send![&*player, currentItem] };
        let weak_player = Weak::from_retained(&player);
        let looped = RcBlock::new(move |_: NonNull<AnyObject>| {
            let Some(player) = weak_player.load() else {
                return;
            };
            let replay = Weak::from_retained(&player);
            let restart = RcBlock::new(move |_: Bool| {
                if let Some(player) = replay.load() {
                    let _: () = unsafe { msg_send![&*player, play] };
                }
            });
            let start = time_zero();
            let _: () =
                unsafe { msg_send![&*player, seekToTime: start, completionHandler: &*restart] };
        });
        let observer: Retained<AnyObject> = unsafe {
            msg_send![&*center, addObserverForName: AVPlayerItemDidPlayToEndTimeNotification, object: item.as_deref(), queue: &*main, usingBlock: &*looped]
        };
        let _: () = unsafe { msg_send![&*player, play] };
        view.ivars().end_observer.replace(Some(observer));
        view.ivars().player.replace(Some(player));
        view
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

unsafe impl objc2::encode::Encode for CMTime {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
        "?",
        &[
            objc2::encode::Encoding::LongLong,
            objc2::encode::Encoding::Int,
            objc2::encode::Encoding::UInt,
            objc2::encode::Encoding::LongLong,
        ],
    );
}

unsafe extern "C" {
    static kCMTimeZero: CMTime;
}

fn time_zero() -> CMTime {
    unsafe { kCMTimeZero }
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "AstralPluginSheet"]
    #[thread_kind = MainThreadOnly]
    #[ivars = SheetState]
    struct PluginSheet;

    impl PluginSheet {
        #[unsafe(method(viewDidLoad))]
        fn view_did_load(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            self.build();
            self.render();
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn view_did_layout_subviews(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            self.fit_compact();
        }

        #[unsafe(method(viewDidDisappear:))]
        fn view_did_disappear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            let dismissed: bool = unsafe { msg_send![self, isBeingDismissed] };
            let presenter: Option<Retained<AnyObject>> = unsafe { msg_send![self, presentingViewController] };
            if dismissed || presenter.is_none() {
                self.finish();
            }
        }

        #[unsafe(method(presentationControllerDidDismiss:))]
        fn presentation_did_dismiss(&self, _presentation: &AnyObject) {
            self.finish();
        }

        #[unsafe(method(tapped:))]
        fn tapped(&self, recognizer: &AnyObject) {
            self.send_for(&self.ivars().actions, recognizer);
        }

        #[unsafe(method(held:))]
        fn held(&self, recognizer: &AnyObject) {
            let state: isize = unsafe { msg_send![recognizer, state] };
            if state == GESTURE_BEGAN {
                self.send_for(&self.ivars().long_actions, recognizer);
            }
        }

        #[unsafe(method(pressed:))]
        fn pressed(&self, button: &AnyObject) {
            let action = self.ivars().actions.borrow().get(&pointer(button)).cloned().unwrap_or_default();
            self.send(&action, "");
        }

        #[unsafe(method(submitted:))]
        fn submitted(&self, button: &AnyObject) {
            self.submit(button);
        }

        #[unsafe(method(textView:shouldChangeTextInRange:replacementText:))]
        fn should_change(&self, text_view: &AnyObject, range: NSRange, text: &NSString) -> bool {
            let current: Option<Retained<NSString>> = unsafe { msg_send![text_view, text] };
            let current = current.map_or(0, |current| current.length());
            current.saturating_sub(range.length) + text.length() <= MAXIMUM_INPUT
        }
    }
);

impl PluginSheet {
    fn create(sheet: u64, spec: Value, marker: MainThreadMarker) -> Retained<Self> {
        let controller = Self::alloc(marker).set_ivars(SheetState::new(sheet, spec));
        unsafe { msg_send![super(controller), init] }
    }

    fn marker(&self) -> MainThreadMarker {
        MainThreadMarker::from(self)
    }

    fn spec(&self) -> Value {
        self.ivars().spec.borrow().clone()
    }

    fn view_of(&self) -> Retained<AnyObject> {
        unsafe { msg_send![self, view] }
    }

    fn build(&self) {
        let root = self.view_of();
        let _: () = unsafe { msg_send![&*root, setBackgroundColor: &*sheet_background()] };
        let title = new_view(class!(UILabel));
        let _: () = unsafe { msg_send![&*title, setFont: &*discord_font(18.0, UIFontWeightBold)] };
        let _: () = unsafe { msg_send![&*title, setTextColor: &*primary_text()] };
        let _: () = unsafe { msg_send![&*title, setTextAlignment: TEXT_CENTER] };
        let _: () = unsafe { msg_send![&*title, setNumberOfLines: 2isize] };
        without_autoresizing(&title);
        let subtitle = new_view(class!(UILabel));
        let _: () =
            unsafe { msg_send![&*subtitle, setFont: &*discord_font(13.0, UIFontWeightMedium)] };
        let _: () = unsafe { msg_send![&*subtitle, setTextColor: &*muted_text()] };
        let _: () = unsafe { msg_send![&*subtitle, setTextAlignment: TEXT_CENTER] };
        without_autoresizing(&subtitle);
        let scroll = new_view(class!(UIScrollView));
        without_autoresizing(&scroll);
        let _: () = unsafe { msg_send![&*scroll, setAlwaysBounceVertical: true] };
        let _: () = unsafe { msg_send![&*scroll, setKeyboardDismissMode: DISMISS_INTERACTIVE] };
        let stack = vertical_stack(12.0);
        let _: () = unsafe { msg_send![&*scroll, addSubview: &*stack] };
        let header_stack = vertical_stack(12.0);
        let footer_stack = vertical_stack(12.0);
        for view in [&title, &subtitle, &header_stack, &footer_stack, &scroll] {
            let _: () = unsafe { msg_send![&*root, addSubview: &**view] };
        }
        let safe: Retained<AnyObject> = unsafe { msg_send![&*root, safeAreaLayoutGuide] };
        let keyboard: Retained<AnyObject> = unsafe { msg_send![&*root, keyboardLayoutGuide] };
        let content: Retained<AnyObject> = unsafe { msg_send![&*scroll, contentLayoutGuide] };
        let frame: Retained<AnyObject> = unsafe { msg_send![&*scroll, frameLayoutGuide] };
        let leading = |view: &AnyObject, inset: CGFloat| {
            equal(
                &anchor(view, sel!(leadingAnchor)),
                &anchor(&safe, sel!(leadingAnchor)),
                inset,
            )
        };
        let trailing = |view: &AnyObject, inset: CGFloat| {
            equal(
                &anchor(view, sel!(trailingAnchor)),
                &anchor(&safe, sel!(trailingAnchor)),
                -inset,
            )
        };
        activate(&[
            equal(
                &anchor(&title, sel!(topAnchor)),
                &anchor(&safe, sel!(topAnchor)),
                22.0,
            ),
            leading(&title, INSET),
            trailing(&title, INSET),
            equal(
                &anchor(&subtitle, sel!(topAnchor)),
                &anchor(&title, sel!(bottomAnchor)),
                2.0,
            ),
            leading(&subtitle, INSET),
            trailing(&subtitle, INSET),
            equal(
                &anchor(&header_stack, sel!(topAnchor)),
                &anchor(&subtitle, sel!(bottomAnchor)),
                14.0,
            ),
            leading(&header_stack, INSET),
            trailing(&header_stack, INSET),
            leading(&scroll, 0.0),
            trailing(&scroll, 0.0),
            leading(&footer_stack, INSET),
            trailing(&footer_stack, INSET),
            equal(
                &anchor(&footer_stack, sel!(bottomAnchor)),
                &anchor(&keyboard, sel!(topAnchor)),
                -INSET,
            ),
            equal(
                &anchor(&stack, sel!(topAnchor)),
                &anchor(&content, sel!(topAnchor)),
                0.0,
            ),
            equal(
                &anchor(&stack, sel!(bottomAnchor)),
                &anchor(&content, sel!(bottomAnchor)),
                -INSET,
            ),
            equal(
                &anchor(&stack, sel!(leadingAnchor)),
                &anchor(&frame, sel!(leadingAnchor)),
                INSET,
            ),
            equal(
                &anchor(&stack, sel!(trailingAnchor)),
                &anchor(&frame, sel!(trailingAnchor)),
                -INSET,
            ),
        ]);
        let header_gap = equal(
            &anchor(&scroll, sel!(topAnchor)),
            &anchor(&header_stack, sel!(bottomAnchor)),
            0.0,
        );
        set_active(&header_gap, true);
        let footer_gap = equal(
            &anchor(&scroll, sel!(bottomAnchor)),
            &anchor(&footer_stack, sel!(topAnchor)),
            0.0,
        );
        set_active(&footer_gap, true);
        let fill_height: Retained<AnyObject> = unsafe {
            msg_send![&*anchor(&stack, sel!(heightAnchor)), constraintGreaterThanOrEqualToAnchor: &*anchor(&frame, sel!(heightAnchor)), constant: -INSET]
        };
        self.ivars().views.replace(Some(Views {
            title,
            subtitle,
            stack,
            header_stack,
            header_gap,
            footer_stack,
            footer_gap,
            fill_height,
            scroll,
        }));
    }

    fn fit_compact(&self) {
        if self.ivars().resizing.get() || !truthy(&self.ivars().spec.borrow()["compact"]) {
            return;
        }
        let Some(scroll) = self
            .ivars()
            .views
            .borrow()
            .as_ref()
            .map(|views| views.scroll.clone())
        else {
            return;
        };
        let root = self.view_of();
        let bounds: CGRect = unsafe { msg_send![&*root, bounds] };
        let scroll_frame: CGRect = unsafe { msg_send![&*scroll, frame] };
        let insets: UIEdgeInsets = unsafe { msg_send![&*root, safeAreaInsets] };
        let content: CGSize = unsafe { msg_send![&*scroll, contentSize] };
        let chrome = bounds.size.height - scroll_frame.size.height - insets.bottom;
        let fitting = (chrome + content.height).ceil();
        if (fitting - self.ivars().compact_height.get()).abs() < 1.0 {
            return;
        }
        self.ivars().compact_height.set(fitting);
        let presentation: Retained<AnyObject> =
            unsafe { msg_send![self, sheetPresentationController] };
        let target = presentation.clone();
        let changes = RcBlock::new(move || {
            let _: () = unsafe { msg_send![&*target, invalidateDetents] };
        });
        self.ivars().resizing.set(true);
        let _: () = unsafe { msg_send![&*presentation, animateChanges: &*changes] };
        self.ivars().resizing.set(false);
    }

    fn collect_labels(items: &Value, labels: &mut Vec<Value>) {
        for item in item_list(items) {
            let kind = text_value(&item, "type");
            if kind == "text" || kind == "heading" {
                labels.push(item.clone());
            }
            Self::collect_labels(&item["items"], labels);
        }
    }

    fn update_in_place(&self) -> bool {
        let spec = self.spec();
        let shape = json!([
            shape_of(&spec["header"]),
            shape_of(&spec["items"]),
            shape_of(&spec["footer"])
        ]);
        if self.ivars().rendered_shape.borrow().as_ref() != Some(&shape) {
            self.ivars().rendered_shape.replace(Some(shape));
            return false;
        }
        let mut labels = Vec::new();
        for section in ["header", "items", "footer"] {
            Self::collect_labels(&spec[section], &mut labels);
        }
        let existing = self.ivars().item_labels.borrow().clone();
        if labels.len() != existing.len() {
            return false;
        }
        self.set_titles(&spec);
        for (item, label) in labels.iter().zip(existing) {
            let heading = text_value(item, "type") == "heading";
            let fallback = if heading {
                muted_text()
            } else {
                primary_text()
            };
            let _: () = unsafe {
                msg_send![&*label, setTextColor: &*color_value(&item["color"], fallback)]
            };
            let rich = self.rich_text(item, &label);
            let _: () = unsafe { msg_send![&*label, setAttributedText: &*rich] };
        }
        true
    }

    fn set_titles(&self, spec: &Value) {
        let views = self.ivars().views.borrow();
        let Some(views) = views.as_ref() else {
            return;
        };
        set_text(&views.title, &text_value(spec, "title"));
        set_text(&views.subtitle, &text_value(spec, "subtitle"));
    }

    fn fill(&self, stack: &AnyObject, items: &Value) -> bool {
        let mut fills = false;
        for item in item_list(items) {
            if let Some(view) = self.view_for_item(&item) {
                add_arranged(stack, &view);
            }
            fills = fills || truthy(&item["fill"]);
        }
        fills
    }

    fn render(&self) {
        if self.update_in_place() {
            return;
        }
        let state = self.ivars();
        let spec = self.spec();
        let header_spec = header_identity(&spec["header"]);
        let keep_header = state
            .header
            .borrow()
            .as_ref()
            .is_some_and(|header| header.spec == header_spec);
        state.item_labels.borrow_mut().clear();
        state.actions.borrow_mut().clear();
        state.inputs.borrow_mut().clear();
        state.long_actions.borrow_mut().clear();
        remove_observers(state.observers.take());
        let mut kept = HashMap::new();
        let mut focused: Option<(String, NSRange)> = None;
        for (key, existing) in state.keyed_inputs.take() {
            let in_kept_header = keep_header
                && state
                    .header
                    .borrow()
                    .as_ref()
                    .is_some_and(|header| header.keyed_inputs.contains_key(&key));
            if in_kept_header {
                continue;
            }
            kept.insert(key.clone(), text_of(&existing));
            let responder: bool = unsafe { msg_send![&*existing, isFirstResponder] };
            if responder {
                let selection: NSRange = unsafe { msg_send![&*existing, selectedRange] };
                focused = Some((key, selection));
            }
        }
        state.kept_texts.replace(Some(kept));
        self.set_titles(&spec);
        let Some((header_stack, header_gap, footer_stack, footer_gap, stack, fill_height)) =
            state.views.borrow().as_ref().map(|views| {
                (
                    views.header_stack.clone(),
                    views.header_gap.clone(),
                    views.footer_stack.clone(),
                    views.footer_gap.clone(),
                    views.stack.clone(),
                    views.fill_height.clone(),
                )
            })
        else {
            return;
        };
        if keep_header {
            if let Some(header) = state.header.borrow().as_ref() {
                state.actions.borrow_mut().extend(header.actions.clone());
                state
                    .long_actions
                    .borrow_mut()
                    .extend(header.long_actions.clone());
                state.inputs.borrow_mut().extend(header.inputs.clone());
                state
                    .keyed_inputs
                    .borrow_mut()
                    .extend(header.keyed_inputs.clone());
                state
                    .item_labels
                    .borrow_mut()
                    .extend(header.item_labels.clone());
            }
        } else {
            if let Some(old) = state.header.take() {
                remove_observers(old.observers);
            }
            clear_arranged(&header_stack);
            self.fill(&header_stack, &spec["header"]);
            set_constant(
                &header_gap,
                if arranged_count(&header_stack) > 0 {
                    14.0
                } else {
                    0.0
                },
            );
            state.header.replace(Some(HeaderViews {
                spec: header_spec,
                actions: state.actions.borrow().clone(),
                long_actions: state.long_actions.borrow().clone(),
                inputs: state.inputs.borrow().clone(),
                keyed_inputs: state.keyed_inputs.borrow().clone(),
                item_labels: state.item_labels.borrow().clone(),
                observers: state.observers.take(),
            }));
        }
        clear_arranged(&footer_stack);
        self.fill(&footer_stack, &spec["footer"]);
        set_constant(
            &footer_gap,
            if arranged_count(&footer_stack) > 0 {
                -12.0
            } else {
                INSET
            },
        );
        clear_arranged(&stack);
        let fills = self.fill(&stack, &spec["items"]);
        set_active(&fill_height, fills);
        state.kept_texts.replace(None);
        let Some((key, selection)) = focused else {
            return;
        };
        let Some(refocus) = state.keyed_inputs.borrow().get(&key).cloned() else {
            return;
        };
        let _: bool = unsafe { msg_send![&*refocus, becomeFirstResponder] };
        let length = utf16_length(&text_of(&refocus));
        let _: () = unsafe {
            msg_send![&*refocus, setSelectedRange: NSRange::new(selection.location.min(length), 0)]
        };
    }

    fn send(&self, action: &str, value: &str) {
        if !action.is_empty() {
            app::sheet_event(
                self.ivars().sheet,
                action.to_owned(),
                value.to_owned(),
                false,
            );
        }
    }

    fn send_for(&self, actions: &RefCell<HashMap<usize, String>>, recognizer: &AnyObject) {
        let view: Option<Retained<AnyObject>> = unsafe { msg_send![recognizer, view] };
        let action = view
            .and_then(|view| actions.borrow().get(&pointer(&view)).cloned())
            .unwrap_or_default();
        self.send(&action, "");
    }

    fn submit(&self, button: &AnyObject) {
        let key = pointer(button);
        let Some(input) = self.ivars().inputs.borrow().get(&key).cloned() else {
            return;
        };
        let text = text_of(&input).trim().to_owned();
        if text.is_empty() {
            return;
        }
        let action = self
            .ivars()
            .actions
            .borrow()
            .get(&key)
            .cloned()
            .unwrap_or_default();
        self.send(&action, &text);
        set_text(&input, "");
        let _: bool = unsafe { msg_send![&*input, resignFirstResponder] };
    }

    fn finish(&self) {
        let state = self.ivars();
        if state.finished.replace(true) {
            return;
        }
        let _kept = self.retain();
        SHEETS.with_borrow_mut(|sheets| sheets.remove(&state.sheet));
        app::sheet_event(state.sheet, String::new(), String::new(), true);
    }

    fn recognizer(&self, name: &AnyClass, action: objc2::runtime::Sel) -> Retained<AnyObject> {
        unsafe { msg_send![msg_send![name, alloc], initWithTarget: self, action: action] }
    }

    fn attach_action(&self, item: &Value, view: &AnyObject) {
        let long_action = text_value(item, "long_action");
        if !long_action.is_empty() {
            self.ivars()
                .long_actions
                .borrow_mut()
                .insert(pointer(view), long_action);
            let _: () = unsafe { msg_send![view, setUserInteractionEnabled: true] };
            let hold = self.recognizer(class!(UILongPressGestureRecognizer), sel!(held:));
            let _: () = unsafe { msg_send![&*hold, setMinimumPressDuration: LONG_PRESS_DURATION] };
            let _: () = unsafe { msg_send![view, addGestureRecognizer: &*hold] };
        }
        let action = text_value(item, "action");
        if action.is_empty() {
            return;
        }
        self.ivars()
            .actions
            .borrow_mut()
            .insert(pointer(view), action);
        let _: () = unsafe { msg_send![view, setUserInteractionEnabled: true] };
        let tap = self.recognizer(class!(UITapGestureRecognizer), sel!(tapped:));
        let _: () = unsafe { msg_send![view, addGestureRecognizer: &*tap] };
    }

    fn view_for_item(&self, item: &Value) -> Option<Retained<AnyObject>> {
        let kind = text_value(item, "type");
        let view = match kind.as_str() {
            "heading" => {
                let label = self.label(
                    item,
                    number(item, "size", 13.0),
                    unsafe { UIFontWeightBold },
                    muted_text(),
                );
                self.ivars().item_labels.borrow_mut().push(label.clone());
                Some(label)
            }
            "text" => {
                let weight = if truthy(&item["bold"]) {
                    unsafe { UIFontWeightSemibold }
                } else {
                    unsafe { UIFontWeightRegular }
                };
                let label = self.label(item, number(item, "size", 15.0), weight, primary_text());
                self.ivars().item_labels.borrow_mut().push(label.clone());
                Some(label)
            }
            "message" => Some(self.message(item)),
            "attachment" => Some(self.attachment(item)),
            "code" => Some(code(item)),
            "image" => Some(image(item)),
            "video" => Some(self.video(item)),
            "icon" => Some(icon(item)),
            "row" | "column" => Some(self.group(item, kind == "row")),
            "buttons" => Some(self.buttons(item)),
            "input" => Some(self.input(item)),
            "divider" => Some(divider()),
            "spacer" => Some(spacer(number(item, "size", 8.0))),
            "web" => Some(web(item)),
            _ => None,
        }?;
        let view = if has(item, "background") || has(item, "border") {
            card(&view, item)
        } else {
            view
        };
        without_autoresizing(&view);
        if kind != "buttons" && kind != "input" {
            self.attach_action(item, &view);
        }
        if has(item, "opacity") {
            let _: () = unsafe { msg_send![&*view, setAlpha: number(item, "opacity", 1.0)] };
        }
        Some(view)
    }

    fn label(
        &self,
        item: &Value,
        size: CGFloat,
        weight: CGFloat,
        fallback: Retained<AnyObject>,
    ) -> Retained<AnyObject> {
        let label = new_view(class!(UILabel));
        let font: Retained<AnyObject> = if truthy(&item["mono"]) {
            unsafe { msg_send![class!(UIFont), monospacedSystemFontOfSize: size, weight: weight] }
        } else {
            discord_font(size, weight)
        };
        let _: () = unsafe { msg_send![&*label, setFont: &*font] };
        remember_base_font(&label, &font);
        let _: () =
            unsafe { msg_send![&*label, setTextColor: &*color_value(&item["color"], fallback)] };
        let rich = self.rich_text(item, &label);
        let _: () = unsafe { msg_send![&*label, setAttributedText: &*rich] };
        let _: () =
            unsafe { msg_send![&*label, setNumberOfLines: number(item, "lines", 0.0) as isize] };
        let alignment = match text_value(item, "align").as_str() {
            "center" => TEXT_CENTER,
            "end" => TEXT_RIGHT,
            _ => TEXT_NATURAL,
        };
        let _: () = unsafe { msg_send![&*label, setTextAlignment: alignment] };
        set_resistance(&label, PRIORITY_LOW, HORIZONTAL);
        label
    }

    fn message(&self, item: &Value) -> Retained<AnyObject> {
        let author = if item["author"].is_object() {
            item["author"].clone()
        } else {
            json!({})
        };
        let mut name = json!({ "type": "text", "text": text_value(&author, "name"), "bold": true });
        if has(&author, "color") {
            name["color"] = author["color"].clone();
        }
        let mut author_items = vec![name];
        let badge = text_value(&author, "guild_badge_url");
        let tag = text_value(&author, "guild_tag");
        if !badge.is_empty() && !tag.is_empty() {
            author_items.push(json!({ "type": "image", "url": badge, "size": 16, "alt": tag }));
        }
        if !tag.is_empty() {
            author_items.push(json!({ "type": "text", "text": tag, "size": 12, "color": "muted" }));
        }
        let mut body_items =
            vec![json!({ "type": "row", "spacing": 4, "align": "center", "items": author_items })];
        let content = text_value(item, "content");
        if !content.is_empty() || item["runs"].is_array() {
            let mut text = json!({ "type": "text", "text": content });
            if has(item, "runs") {
                text["runs"] = item["runs"].clone();
            }
            body_items.push(text);
        }
        body_items.extend(item_list(&item["attachments"]));
        let body = json!({ "type": "column", "spacing": 6, "items": body_items });
        let mut row_items = Vec::new();
        let avatar_url = text_value(&author, "avatar_url");
        if !avatar_url.is_empty() {
            let mut avatar =
                json!({ "type": "image", "url": avatar_url, "round": true, "size": 40 });
            let decoration = text_value(&author, "decoration_url");
            if !decoration.is_empty() {
                avatar["decoration_url"] = json!(decoration);
            }
            row_items.push(avatar);
        }
        row_items.push(body);
        self.group(
            &json!({ "type": "row", "spacing": 12, "align": "top", "items": row_items }),
            true,
        )
    }

    fn attachment(&self, item: &Value) -> Retained<AnyObject> {
        let mut filename = text_value(item, "filename");
        if filename.is_empty() {
            filename = text_value(item, "url");
        }
        let symbol = icon(&json!({ "name": "file", "size": 18, "color": "muted" }));
        let label = self.label(
            &json!({ "text": filename, "size": 14, "bold": true }),
            14.0,
            unsafe { UIFontWeightSemibold },
            primary_text(),
        );
        let row = new_view(class!(UIStackView));
        let _: () = unsafe { msg_send![&*row, setAxis: HORIZONTAL] };
        let _: () = unsafe { msg_send![&*row, setAlignment: ALIGN_CENTER] };
        let _: () = unsafe { msg_send![&*row, setSpacing: 10.0 as CGFloat] };
        add_arranged(&row, &symbol);
        add_arranged(&row, &label);
        set_resistance(&label, PRIORITY_LOW, HORIZONTAL);
        card(&row, &json!({ "padding": 10, "radius": 8 }))
    }

    fn rich_text(&self, item: &Value, label: &AnyObject) -> Retained<AnyObject> {
        let text = text_value(item, "text");
        let current: Option<Retained<AnyObject>> = unsafe { msg_send![label, textColor] };
        let foreground = color_value(&item["color"], current.unwrap_or_else(primary_text));
        let base = base_font(label);
        remember_base_font(label, &base);
        let attributes: Retained<AnyObject> =
            unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
        unsafe {
            let _: () = msg_send![&*attributes, setObject: &*base, forKey: NSFontAttributeName];
            let _: () = msg_send![&*attributes, setObject: &*foreground, forKey: NSForegroundColorAttributeName];
        }
        let result: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(NSMutableAttributedString), alloc], initWithString: &*ns(&text), attributes: &*attributes]
        };
        let total = utf16_length(&text);
        let mut runs: Vec<Value> = item["runs"].as_array().cloned().unwrap_or_default();
        runs.sort_by_key(|run| core::cmp::Reverse(run["from"].as_u64().unwrap_or_default()));
        let add = |name: &NSString, value: &AnyObject, range: NSRange| {
            let _: () =
                unsafe { msg_send![&*result, addAttribute: name, value: value, range: range] };
        };
        let point_size: CGFloat = unsafe { msg_send![&*base, pointSize] };
        let descriptor: Retained<AnyObject> = unsafe { msg_send![&*base, fontDescriptor] };
        let mut replacements = Vec::new();
        for run in &runs {
            let Some(range) = run_range(run) else {
                continue;
            };
            if range.location + range.length > total {
                continue;
            }
            let style = text_value(run, "style");
            let heading = style.starts_with("heading");
            let mut traits: u32 = unsafe { msg_send![&*descriptor, symbolicTraits] };
            if style == "bold" || heading {
                traits |= TRAIT_BOLD;
            }
            if style == "italic" {
                traits |= TRAIT_ITALIC;
            }
            if style == "bold" || style == "italic" || heading {
                let changed: Option<Retained<AnyObject>> =
                    unsafe { msg_send![&*descriptor, fontDescriptorWithSymbolicTraits: traits] };
                if let Some(changed) = changed {
                    let font: Retained<AnyObject> = unsafe {
                        msg_send![class!(UIFont), fontWithDescriptor: &*changed, size: point_size]
                    };
                    add(unsafe { NSFontAttributeName }, &font, range);
                }
            }
            match style.as_str() {
                "spoiler" => {
                    add(
                        unsafe { NSForegroundColorAttributeName },
                        &color(sel!(clearColor)),
                        range,
                    );
                    add(
                        unsafe { NSBackgroundColorAttributeName },
                        &muted_text(),
                        range,
                    );
                }
                "quote" => add(
                    unsafe { NSForegroundColorAttributeName },
                    &muted_text(),
                    range,
                ),
                "subtext" => {
                    add(
                        unsafe { NSForegroundColorAttributeName },
                        &muted_text(),
                        range,
                    );
                    add(
                        unsafe { NSFontAttributeName },
                        &discord_font(point_size * 0.85, unsafe { UIFontWeightRegular }),
                        range,
                    );
                }
                "underline" => add(
                    unsafe { NSUnderlineStyleAttributeName },
                    &objc2_foundation::NSNumber::new_isize(UNDERLINE_SINGLE),
                    range,
                ),
                "strike" => add(
                    unsafe { NSStrikethroughStyleAttributeName },
                    &objc2_foundation::NSNumber::new_isize(UNDERLINE_SINGLE),
                    range,
                ),
                "code" => {
                    add(
                        unsafe { NSFontAttributeName },
                        &mono_font(point_size),
                        range,
                    );
                    add(
                        unsafe { NSBackgroundColorAttributeName },
                        &code_background(),
                        range,
                    );
                }
                "heading1" | "heading2" | "heading3" => {
                    let factor = match style.as_str() {
                        "heading1" => 1.3,
                        "heading2" => 1.15,
                        _ => 1.05,
                    };
                    add(
                        unsafe { NSFontAttributeName },
                        &discord_font(point_size * factor, unsafe { UIFontWeightBold }),
                        range,
                    );
                }
                "image" => replacements.push(run.clone()),
                _ => {}
            }
        }
        let current_length = || -> usize { unsafe { msg_send![&*result, length] } };
        for run in replacements {
            let Some(range) = run_range(&run) else {
                continue;
            };
            if range.location + range.length > current_length() {
                continue;
            }
            let address = text_value(&run, "image");
            let image = cached_image(&address);
            let attachment = new_view(class!(NSTextAttachment));
            let _: () = unsafe { msg_send![&*attachment, setImage: image.as_deref()] };
            let _: () = unsafe {
                msg_send![&*attachment, setBounds: CGRect::new(CGPoint::new(0.0, -3.0), CGSize::new(18.0, 18.0))]
            };
            let attached: Retained<AnyObject> = unsafe {
                msg_send![class!(NSAttributedString), attributedStringWithAttachment: &*attachment]
            };
            let _: () = unsafe {
                msg_send![&*result, replaceCharactersInRange: range, withAttributedString: &*attached]
            };
            if image.is_none() {
                let weak_label = Weak::from_retained(&label.retain());
                let weak_self = Weak::from_retained(&self.retain());
                let item = item.clone();
                load_image(&address, move |_| {
                    let (Some(label), Some(this)) = (weak_label.load(), weak_self.load()) else {
                        return;
                    };
                    let rich = this.rich_text(&item, &label);
                    let _: () = unsafe { msg_send![&*label, setAttributedText: &*rich] };
                });
            }
        }
        result
    }

    fn video(&self, item: &Value) -> Retained<AnyObject> {
        let view = VideoView::create(&text_value(item, "url"), self.marker());
        let view: Retained<AnyObject> = unsafe { Retained::cast_unchecked(view) };
        without_autoresizing(&view);
        size_constraints(
            &view,
            number(item, "width", 240.0),
            number(item, "height", 160.0),
        );
        set_corner_radius(&view, number(item, "radius", 8.0));
        clip(&view);
        view
    }

    fn group(&self, item: &Value, horizontal: bool) -> Retained<AnyObject> {
        let stack = new_view(class!(UIStackView));
        let _: () =
            unsafe { msg_send![&*stack, setAxis: if horizontal { HORIZONTAL } else { VERTICAL }] };
        let _: () = unsafe {
            msg_send![&*stack, setSpacing: number(item, "spacing", if horizontal { 10.0 } else { 4.0 })]
        };
        let alignment = match (horizontal, text_value(item, "align").as_str()) {
            (true, "top") => ALIGN_TOP,
            (true, _) => ALIGN_CENTER,
            (false, _) => ALIGN_FILL,
        };
        let _: () = unsafe { msg_send![&*stack, setAlignment: alignment] };
        let mut stretches = false;
        for child in item_list(&item["items"]) {
            let Some(view) = self.view_for_item(&child) else {
                continue;
            };
            let grows = text_value(&child, "type") == "column" || truthy(&child["grow"]);
            stretches |= grows;
            if horizontal && !grows {
                set_hugging(&view, PRIORITY_REQUIRED, HORIZONTAL);
            }
            add_arranged(&stack, &view);
        }
        if horizontal && !stretches {
            let spacer = new_view(class!(UIView));
            set_hugging(&spacer, PRIORITY_LOWEST, HORIZONTAL);
            set_resistance(&spacer, PRIORITY_LOWEST, HORIZONTAL);
            add_arranged(&stack, &spacer);
        }
        stack
    }

    fn button(&self, item: &Value) -> Retained<AnyObject> {
        let style = text_value(item, "style");
        let configuration: Retained<AnyObject> =
            unsafe { msg_send![class!(UIButtonConfiguration), filledButtonConfiguration] };
        let background = match style.as_str() {
            "danger" => hex(0xDA_373C),
            "primary" => hex(0x58_65F2),
            _ => themed(0x4E_5058, 0x6D_6F78),
        };
        unsafe {
            let _: () = msg_send![&*configuration, setTitle: &*ns(&text_value(item, "label"))];
            let _: () = msg_send![&*configuration, setCornerStyle: CORNER_FIXED];
            let background_configuration: Retained<AnyObject> =
                msg_send![&*configuration, background];
            let _: () = msg_send![&*background_configuration, setCornerRadius: CORNER_RADIUS];
            let _: () = msg_send![&*configuration, setBackground: &*background_configuration];
            let _: () =
                msg_send![&*configuration, setBaseForegroundColor: &*color(sel!(whiteColor))];
            let _: () = msg_send![&*configuration, setBaseBackgroundColor: &*background];
        }
        let transformer = RcBlock::new(|attributes: NonNull<NSDictionary>| -> *mut NSDictionary {
            let updated: Retained<NSDictionary> =
                unsafe { msg_send![attributes.as_ref(), mutableCopy] };
            let font = discord_font(15.0, unsafe { UIFontWeightSemibold });
            let _: () =
                unsafe { msg_send![&*updated, setObject: &*font, forKey: NSFontAttributeName] };
            Retained::autorelease_return(updated)
        });
        let _: () =
            unsafe { msg_send![&*configuration, setTitleTextAttributesTransformer: &*transformer] };
        let nothing: *const AnyObject = core::ptr::null();
        let button: Retained<AnyObject> = unsafe {
            msg_send![class!(UIButton), buttonWithConfiguration: &*configuration, primaryAction: nothing]
        };
        let _: () = unsafe { msg_send![&*button, setEnabled: !truthy(&item["disabled"])] };
        set_active(
            &fixed(
                &anchor(&button, sel!(heightAnchor)),
                number(item, "height", 40.0),
            ),
            true,
        );
        self.ivars()
            .actions
            .borrow_mut()
            .insert(pointer(&button), text_value(item, "action"));
        let _: () = unsafe {
            msg_send![&*button, addTarget: self, action: sel!(pressed:), forControlEvents: TOUCH_UP_INSIDE]
        };
        button
    }

    fn buttons(&self, item: &Value) -> Retained<AnyObject> {
        let stack = new_view(class!(UIStackView));
        let axis = if text_value(item, "direction") == "column" {
            VERTICAL
        } else {
            HORIZONTAL
        };
        let _: () = unsafe { msg_send![&*stack, setAxis: axis] };
        let _: () = unsafe { msg_send![&*stack, setSpacing: 8.0 as CGFloat] };
        let _: () = unsafe { msg_send![&*stack, setDistribution: FILL_EQUALLY] };
        for child in item_list(&item["buttons"]) {
            add_arranged(&stack, &self.button(&child));
        }
        stack
    }

    fn initial_text(&self, item: &Value) -> String {
        let key = text_value(item, "key");
        let kept = (!key.is_empty())
            .then(|| {
                self.ivars()
                    .kept_texts
                    .borrow()
                    .as_ref()
                    .and_then(|kept| kept.get(&key).cloned())
            })
            .flatten();
        kept.unwrap_or_else(|| text_value(item, "value"))
    }

    fn track(&self, text: &AnyObject, item: &Value) {
        let key = text_value(item, "key");
        if !key.is_empty() {
            self.ivars()
                .keyed_inputs
                .borrow_mut()
                .insert(key, text.retain());
        }
    }

    fn watch(&self, text: &AnyObject, placeholder: &AnyObject, item: &Value) {
        let weak_self = Weak::from_retained(&self.retain());
        let weak_placeholder = Weak::from_retained(&placeholder.retain());
        let change_action = text_value(item, "change_action");
        let observer = observe_text(text, move |text| {
            let value = text_of(text);
            if let Some(placeholder) = weak_placeholder.load() {
                let _: () = unsafe { msg_send![&*placeholder, setHidden: !value.is_empty()] };
            }
            if let Some(this) = weak_self.load() {
                this.send(&change_action, &value);
            }
        });
        self.ivars().observers.borrow_mut().push(observer);
    }

    fn register_submit(&self, button: &AnyObject, text: &AnyObject, item: &Value) {
        let key = pointer(button);
        self.ivars()
            .actions
            .borrow_mut()
            .insert(key, text_value(item, "action"));
        self.ivars().inputs.borrow_mut().insert(key, text.retain());
        let _: () = unsafe {
            msg_send![button, addTarget: self, action: sel!(submitted:), forControlEvents: TOUCH_UP_INSIDE]
        };
    }

    fn labelled_input(&self, item: &Value) -> Retained<AnyObject> {
        let text = input_text_view(&self.initial_text(item));
        let _: () = unsafe { msg_send![&*text, setBackgroundColor: &*surface_color()] };
        set_corner_radius(&text, CORNER_RADIUS);
        let _: () = unsafe {
            msg_send![&*text, setTextContainerInset: UIEdgeInsets { top: 12.0, left: 8.0, bottom: 12.0, right: 8.0 }]
        };
        let _: () = unsafe { msg_send![&*text, setDelegate: self] };
        self.track(&text, item);
        set_active(
            &at_least(
                &anchor(&text, sel!(heightAnchor)),
                number(item, "height", 96.0),
            ),
            true,
        );
        let placeholder = placeholder_for(&text, item);
        let _: () = unsafe { msg_send![&*text, addSubview: &*placeholder] };
        activate(&[
            equal(
                &anchor(&placeholder, sel!(leadingAnchor)),
                &anchor(&text, sel!(leadingAnchor)),
                13.0,
            ),
            equal(
                &anchor(&placeholder, sel!(topAnchor)),
                &anchor(&text, sel!(topAnchor)),
                12.0,
            ),
        ]);
        self.watch(&text, &placeholder, item);
        let submit = self.button(
            &json!({ "label": text_value(item, "submit_label"), "style": "primary", "action": "" }),
        );
        let _: () = unsafe {
            msg_send![&*submit, removeTarget: self, action: sel!(pressed:), forControlEvents: TOUCH_UP_INSIDE]
        };
        self.register_submit(&submit, &text, item);
        let stack = crate::runtime::ui::stack(&[text, submit]);
        let _: () = unsafe { msg_send![&*stack, setAxis: VERTICAL] };
        let _: () = unsafe { msg_send![&*stack, setSpacing: 8.0 as CGFloat] };
        stack
    }

    fn input(&self, item: &Value) -> Retained<AnyObject> {
        if !text_value(item, "submit_label").is_empty() {
            return self.labelled_input(item);
        }
        let container = new_view(class!(UIView));
        let _: () = unsafe { msg_send![&*container, setBackgroundColor: &*surface_color()] };
        set_corner_radius(&container, 20.0);
        let text = input_text_view(&self.initial_text(item));
        let _: () = unsafe { msg_send![&*text, setBackgroundColor: &*color(sel!(clearColor))] };
        let _: () = unsafe { msg_send![&*text, setDelegate: self] };
        self.track(&text, item);
        without_autoresizing(&text);
        let placeholder = placeholder_for(&text, item);
        self.watch(&text, &placeholder, item);
        let configuration: Retained<AnyObject> =
            unsafe { msg_send![class!(UIButtonConfiguration), filledButtonConfiguration] };
        let plane: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(UIImage), systemImageNamed: &*ns("paperplane.fill")] };
        unsafe {
            let _: () = msg_send![&*configuration, setImage: plane.as_deref()];
            let _: () = msg_send![&*configuration, setCornerStyle: CORNER_CAPSULE];
            let _: () = msg_send![&*configuration, setBaseBackgroundColor: &*hex(0x58_65F2)];
            let _: () =
                msg_send![&*configuration, setBaseForegroundColor: &*color(sel!(whiteColor))];
        }
        let nothing: *const AnyObject = core::ptr::null();
        let send: Retained<AnyObject> = unsafe {
            msg_send![class!(UIButton), buttonWithConfiguration: &*configuration, primaryAction: nothing]
        };
        without_autoresizing(&send);
        self.register_submit(&send, &text, item);
        for view in [&text, &placeholder, &send] {
            let _: () = unsafe { msg_send![&*container, addSubview: &**view] };
        }
        let has_action = !text_value(item, "action").is_empty();
        activate(&[
            equal(
                &anchor(&text, sel!(topAnchor)),
                &anchor(&container, sel!(topAnchor)),
                4.0,
            ),
            equal(
                &anchor(&text, sel!(bottomAnchor)),
                &anchor(&container, sel!(bottomAnchor)),
                -4.0,
            ),
            equal(
                &anchor(&text, sel!(leadingAnchor)),
                &anchor(&container, sel!(leadingAnchor)),
                10.0,
            ),
            equal(
                &anchor(&text, sel!(trailingAnchor)),
                &anchor(&send, sel!(leadingAnchor)),
                -6.0,
            ),
            at_least(&anchor(&text, sel!(heightAnchor)), 36.0),
            equal(
                &anchor(&placeholder, sel!(leadingAnchor)),
                &anchor(&text, sel!(leadingAnchor)),
                5.0,
            ),
            equal(
                &anchor(&placeholder, sel!(centerYAnchor)),
                &anchor(&text, sel!(centerYAnchor)),
                0.0,
            ),
            equal(
                &anchor(&send, sel!(trailingAnchor)),
                &anchor(&container, sel!(trailingAnchor)),
                -6.0,
            ),
            equal(
                &anchor(&send, sel!(bottomAnchor)),
                &anchor(&container, sel!(bottomAnchor)),
                -6.0,
            ),
            fixed(
                &anchor(&send, sel!(widthAnchor)),
                if has_action { 32.0 } else { 0.0 },
            ),
            fixed(&anchor(&send, sel!(heightAnchor)), 32.0),
        ]);
        let _: () = unsafe { msg_send![&*send, setHidden: !has_action] };
        container
    }
}

fn code(item: &Value) -> Retained<AnyObject> {
    let text = new_view(class!(UITextView));
    set_text(&text, &text_value(item, "text"));
    unsafe {
        let _: () = msg_send![&*text, setEditable: false];
        let _: () = msg_send![&*text, setSelectable: true];
        let _: () = msg_send![&*text, setFont: &*mono_font(number(item, "size", 12.0))];
        let _: () = msg_send![&*text, setTextColor: &*primary_text()];
        let _: () = msg_send![&*text, setBackgroundColor: &*code_background()];
        let _: () = msg_send![&*text, setTextContainerInset: UIEdgeInsets { top: 10.0, left: 8.0, bottom: 10.0, right: 8.0 }];
    }
    set_corner_radius(&text, CORNER_RADIUS);
    let height = number(item, "height", 0.0);
    let dimension = anchor(&text, sel!(heightAnchor));
    if truthy(&item["fill"]) {
        set_active(
            &at_least(
                &dimension,
                if height > 0.0 {
                    height
                } else {
                    FILL_MINIMUM_HEIGHT
                },
            ),
            true,
        );
        set_hugging(&text, PRIORITY_LOWEST, VERTICAL);
        set_resistance(&text, PRIORITY_LOW, VERTICAL);
    } else if height > 0.0 {
        set_active(&fixed(&dimension, height), true);
    } else {
        let _: () = unsafe { msg_send![&*text, setScrollEnabled: false] };
    }
    text
}

fn load_into(view: &AnyObject, address: &str) {
    let weak_view = Weak::from_retained(&view.retain());
    load_image(address, move |image| {
        if let Some(view) = weak_view.load() {
            let _: () = unsafe { msg_send![&*view, setImage: image] };
        }
    });
}

fn image(item: &Value) -> Retained<AnyObject> {
    let size = number(item, "size", 40.0);
    let width = number(item, "width", size);
    let height = number(item, "height", size);
    let decoration_address = text_value(item, "decoration_url");
    let view = new_view(class!(UIImageView));
    without_autoresizing(&view);
    let mode = if text_value(item, "fit") == "cover" {
        ASPECT_FILL
    } else {
        ASPECT_FIT
    };
    let _: () = unsafe { msg_send![&*view, setContentMode: mode] };
    clip(&view);
    let radius = if truthy(&item["round"]) {
        width.min(height) / 2.0
    } else {
        number(item, "radius", 0.0)
    };
    set_corner_radius(&view, radius);
    load_into(&view, &text_value(item, "url"));
    if decoration_address.is_empty() {
        size_constraints(&view, width, height);
        return view;
    }
    let container = new_view(class!(UIView));
    without_autoresizing(&container);
    size_constraints(&container, width, height);
    let _: () = unsafe { msg_send![&*container, addSubview: &*view] };
    activate(&[
        equal(
            &anchor(&view, sel!(centerXAnchor)),
            &anchor(&container, sel!(centerXAnchor)),
            0.0,
        ),
        equal(
            &anchor(&view, sel!(centerYAnchor)),
            &anchor(&container, sel!(centerYAnchor)),
            0.0,
        ),
        fixed(&anchor(&view, sel!(widthAnchor)), width * 0.78),
        fixed(&anchor(&view, sel!(heightAnchor)), height * 0.78),
    ]);
    let decoration = new_view(class!(UIImageView));
    without_autoresizing(&decoration);
    let _: () = unsafe { msg_send![&*decoration, setContentMode: ASPECT_FIT] };
    let _: () = unsafe { msg_send![&*container, addSubview: &*decoration] };
    pin_edges(&decoration, &container, 0.0);
    load_into(&decoration, &decoration_address);
    container
}

fn web(item: &Value) -> Retained<AnyObject> {
    let configuration: Retained<AnyObject> =
        unsafe { msg_send![class!(WKWebViewConfiguration), new] };
    let store: Retained<AnyObject> =
        unsafe { msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore] };
    let _: () = unsafe { msg_send![&*configuration, setWebsiteDataStore: &*store] };
    let _: () = unsafe { msg_send![&*configuration, setAllowsInlineMediaPlayback: true] };
    let view: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(WKWebView), alloc], initWithFrame: CGRect::ZERO, configuration: &*configuration]
    };
    let _: () = unsafe { msg_send![&*view, setOpaque: false] };
    let _: () = unsafe { msg_send![&*view, setBackgroundColor: &*color(sel!(clearColor))] };
    without_autoresizing(&view);
    set_active(
        &fixed(
            &anchor(&view, sel!(heightAnchor)),
            number(item, "height", 240.0),
        ),
        true,
    );
    set_corner_radius(&view, number(item, "radius", 8.0));
    clip(&view);
    let html = text_value(item, "html");
    let nothing: *const AnyObject = core::ptr::null();
    if !html.is_empty() {
        let _: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*view, loadHTMLString: &*ns(&html), baseURL: nothing] };
        return view;
    }
    let url = NSURL::URLWithString(&ns(&text_value(item, "url")));
    let secure = url.as_deref().is_some_and(|url| {
        let scheme: Option<Retained<NSString>> = unsafe { msg_send![url, scheme] };
        scheme.is_some_and(|scheme| scheme.to_string() == "https")
    });
    if let (true, Some(url)) = (secure, url) {
        let request: Retained<AnyObject> =
            unsafe { msg_send![class!(NSURLRequest), requestWithURL: &*url] };
        let _: Option<Retained<AnyObject>> = unsafe { msg_send![&*view, loadRequest: &*request] };
    }
    view
}

/// Discord's own `ic_mana_<name>` icon as a template image. Like Android's
/// sheet, an icon name draws Discord's icon first and a system symbol only
/// when Discord has none.
fn discord_sheet_icon(name: &str) -> Option<Retained<AnyObject>> {
    if name.is_empty() {
        return None;
    }
    crate::assets::image_assets::discord_icon(&format!("ic_mana_{name}"))
        .map(|image| unsafe { msg_send![&*image, imageWithRenderingMode: ALWAYS_TEMPLATE] })
}

fn icon(item: &Value) -> Retained<AnyObject> {
    let size = number(item, "size", 16.0);
    let name = text_value(item, "name");
    if let Some(image) = discord_sheet_icon(&name) {
        let view: Retained<AnyObject> =
            unsafe { msg_send![msg_send![class!(UIImageView), alloc], initWithImage: &*image] };
        let _: () =
            unsafe { msg_send![&*view, setTintColor: &*color_value(&item["color"], muted_text())] };
        let _: () = unsafe { msg_send![&*view, setContentMode: ASPECT_FIT] };
        set_active(&fixed(&anchor(&view, sel!(widthAnchor)), size + 4.0), true);
        set_active(&fixed(&anchor(&view, sel!(heightAnchor)), size + 4.0), true);
        return view;
    }
    let symbol = SYMBOLS
        .iter()
        .find(|(key, _)| *key == name)
        .map_or("questionmark", |(_, symbol)| symbol);
    let configuration: Retained<AnyObject> = unsafe {
        msg_send![class!(UIImageSymbolConfiguration), configurationWithPointSize: size, weight: SYMBOL_SEMIBOLD]
    };
    let image: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(UIImage), systemImageNamed: &*ns(symbol), withConfiguration: &*configuration]
    };
    let view: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(UIImageView), alloc], initWithImage: image.as_deref()]
    };
    let _: () =
        unsafe { msg_send![&*view, setTintColor: &*color_value(&item["color"], muted_text())] };
    let _: () = unsafe { msg_send![&*view, setContentMode: CONTENT_CENTER] };
    set_active(&fixed(&anchor(&view, sel!(widthAnchor)), size + 4.0), true);
    set_active(&fixed(&anchor(&view, sel!(heightAnchor)), size + 4.0), true);
    view
}

fn divider() -> Retained<AnyObject> {
    let line = new_view(class!(UIView));
    let _: () = unsafe { msg_send![&*line, setBackgroundColor: &*divider_color()] };
    let screen: Retained<AnyObject> = unsafe { msg_send![class!(UIScreen), mainScreen] };
    let scale: CGFloat = unsafe { msg_send![&*screen, scale] };
    set_active(
        &fixed(&anchor(&line, sel!(heightAnchor)), 1.0 / scale),
        true,
    );
    line
}

fn spacer(size: CGFloat) -> Retained<AnyObject> {
    let space = new_view(class!(UIView));
    set_active(&fixed(&anchor(&space, sel!(heightAnchor)), size), true);
    space
}

fn card(content: &AnyObject, item: &Value) -> Retained<AnyObject> {
    let card = new_view(class!(UIView));
    let background = if has(item, "background") {
        color_value(&item["background"], surface_color())
    } else {
        color(sel!(clearColor))
    };
    let _: () = unsafe { msg_send![&*card, setBackgroundColor: &*background] };
    set_corner_radius(&card, number(item, "radius", CORNER_RADIUS));
    if has(item, "border") {
        let layer = layer_of(&card);
        let border = color_value(&item["border"], muted_text());
        let _: () = unsafe {
            msg_send![&*layer, setBorderColor: crate::runtime::core_graphics::color_of(&border)]
        };
        let _: () =
            unsafe { msg_send![&*layer, setBorderWidth: number(item, "border_width", 1.0)] };
    }
    without_autoresizing(content);
    let _: () = unsafe { msg_send![&*card, addSubview: content] };
    pin_edges(content, &card, number(item, "padding", 12.0));
    card
}

fn apply_chrome(controller: &PluginSheet, spec: &Value) {
    let _: () = unsafe {
        msg_send![controller, setModalInPresentation: !spec_flag(spec, "dismissable", true)]
    };
    let presentation: Retained<AnyObject> =
        unsafe { msg_send![controller, sheetPresentationController] };
    let _: () = unsafe {
        msg_send![&*presentation, setPrefersGrabberVisible: spec_flag(spec, "grabber", true)]
    };
}

fn compact_detent(controller: &PluginSheet) -> Retained<AnyObject> {
    let weak = Weak::from_retained(&controller.retain());
    let resolver = RcBlock::new(move |context: NonNull<AnyObject>| -> CGFloat {
        let height = weak
            .load()
            .map_or(0.0, |controller| controller.ivars().compact_height.get());
        let height = if height == 0.0 {
            COMPACT_PLACEHOLDER_HEIGHT
        } else {
            height
        };
        let maximum: CGFloat = unsafe { msg_send![context.as_ref(), maximumDetentValue] };
        height.min(maximum)
    });
    unsafe {
        msg_send![class!(UISheetPresentationControllerDetent), customDetentWithIdentifier: &*ns("astral.compact"), resolver: &*resolver]
    }
}

fn detent(name: objc2::runtime::Sel) -> Retained<AnyObject> {
    unsafe { msg_send![class!(UISheetPresentationControllerDetent), performSelector: name] }
}

fn open(sheet: u64, spec: &Value) {
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };
    let Some(presenter) = top_controller() else {
        app::sheet_event(sheet, String::new(), String::new(), true);
        return;
    };
    let controller = PluginSheet::create(sheet, spec.clone(), marker);
    let _: () = unsafe { msg_send![&*controller, setModalPresentationStyle: PAGE_SHEET] };
    let presentation: Retained<AnyObject> =
        unsafe { msg_send![&*controller, sheetPresentationController] };
    let detents = if truthy(&spec["compact"]) {
        vec![compact_detent(&controller)]
    } else if truthy(&spec["expanded"]) {
        vec![detent(sel!(largeDetent))]
    } else {
        vec![detent(sel!(mediumDetent)), detent(sel!(largeDetent))]
    };
    let detents = NSArray::from_retained_slice(&detents);
    let _: () = unsafe { msg_send![&*presentation, setDetents: &*detents] };
    apply_chrome(&controller, spec);
    let _: () = unsafe { msg_send![&*presentation, setPreferredCornerRadius: 16.0 as CGFloat] };
    let adaptive: Retained<AnyObject> = unsafe { msg_send![&*controller, presentationController] };
    let _: () = unsafe { msg_send![&*adaptive, setDelegate: &*controller] };
    SHEETS.with_borrow_mut(|sheets| sheets.insert(sheet, controller.clone()));
    let nothing: *const AnyObject = core::ptr::null();
    let _: () = unsafe {
        msg_send![&*presenter, presentViewController: &*controller, animated: true, completion: nothing]
    };
}

fn controller(sheet: u64) -> Option<Retained<PluginSheet>> {
    SHEETS.with_borrow(|sheets| sheets.get(&sheet).cloned())
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralOpenSheet(sheet: u64, spec: &NSDictionary) -> Bool {
    let spec = json_value(spec);
    on_main(move || open(sheet, &spec));
    Bool::YES
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralUpdateSheet(sheet: u64, spec: &NSDictionary) {
    let spec = json_value(spec);
    on_main(move || {
        let Some(controller) = controller(sheet) else {
            return;
        };
        controller.ivars().spec.replace(spec.clone());
        apply_chrome(&controller, &spec);
        let loaded: bool = unsafe { msg_send![&*controller, isViewLoaded] };
        if loaded {
            controller.render();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralCloseSheet(sheet: u64) {
    on_main(move || {
        let Some(controller) = controller(sheet) else {
            return;
        };
        let closing = controller.clone();
        let completion = RcBlock::new(move || closing.finish());
        let _: () = unsafe {
            msg_send![&*controller, dismissViewControllerAnimated: true, completion: &*completion]
        };
    });
}
