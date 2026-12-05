use core::cell::RefCell;
use core::ffi::c_void;
use core::time::Duration;
use std::collections::HashSet;
use std::sync::{Once, OnceLock};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::ffi::{
    class_addMethod, class_getInstanceMethod, method_getImplementation, method_getTypeEncoding,
    method_setImplementation,
};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{Message, class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSCache, NSHashTable, NSRange, NSString, NSURL};
use objc2_ui_kit::UIEdgeInsets;

use astral_core::support::crypto::{hex, sha256};

use crate::runtime::core_graphics::CGImage;
use crate::runtime::shared::Sendable;

const OVERLAY_TAG: isize = 0x5545_4D4A;
const MAX_EMOJI: usize = 64;
const MAX_FRAMES: usize = 120;
const OVERLAY_PIXELS: f64 = 96.0;
const MINIMUM_DELAY: f64 = 0.01;
const DEFAULT_DELAY: f64 = 0.05;
const DEFAULT_LINE_HEIGHT: CGFloat = 20.0;
const FIRST_EMOJI_UNIT: u16 = 0x2000;
const SHOWN_ATTEMPTS: u32 = 20;
const RETRY_DELAY: Duration = Duration::from_millis(500);
const SEARCH_DEPTH: usize = 40;
const COMPOSED_SEQUENCES: usize = 2;
const EDITED_CHARACTERS: usize = 2;
const CACHES_DIRECTORY: usize = 13;
const USER_DOMAIN: usize = 1;
const HTTP_OK: isize = 200;
const ORIENTATION_UP: isize = 0;
const COPY_NONATOMIC: usize = 3;

static HIDDEN_RANGES_KEY: u8 = 0;

type DrawGlyphs = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, NSRange, CGPoint);
type DidMoveToWindow = unsafe extern "C-unwind" fn(*mut AnyObject, Sel);

unsafe extern "C" {
    static kCGImagePropertyWebPDictionary: &'static NSString;
    static kCGImagePropertyGIFDictionary: &'static NSString;
    static kCGImagePropertyWebPUnclampedDelayTime: &'static NSString;
    static kCGImagePropertyWebPDelayTime: &'static NSString;
    static kCGImagePropertyGIFUnclampedDelayTime: &'static NSString;
    static kCGImagePropertyGIFDelayTime: &'static NSString;
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static NSString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static NSString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static NSString;
    static NSTextStorageDidProcessEditingNotification: &'static NSString;
    static UITextViewTextDidChangeNotification: &'static NSString;
    fn CGImageSourceCreateWithData(
        data: *const AnyObject,
        options: *const AnyObject,
    ) -> *mut c_void;
    fn CGImageSourceGetCount(source: *const c_void) -> usize;
    fn CGImageSourceCreateThumbnailAtIndex(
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
    fn NSSearchPathForDirectoriesInDomains(
        directory: usize,
        domains: usize,
        expand: bool,
    ) -> *mut NSArray<NSString>;
    fn objc_setAssociatedObject(
        object: *mut AnyObject,
        key: *const c_void,
        value: *mut AnyObject,
        policy: usize,
    );
    fn objc_getAssociatedObject(object: *const AnyObject, key: *const c_void) -> *mut AnyObject;
}

static ORIGINAL_DRAW_GLYPHS: OnceLock<DrawGlyphs> = OnceLock::new();
static ORIGINAL_DID_MOVE: OnceLock<DidMoveToWindow> = OnceLock::new();

thread_local! {
    static IMAGES: RefCell<Option<Retained<NSCache<NSString, AnyObject>>>> = const { RefCell::new(None) };
    static LOADING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static TEXT_VIEWS: RefCell<Option<Retained<NSHashTable<AnyObject>>>> = const { RefCell::new(None) };
}

fn hidden_key() -> *const c_void {
    core::ptr::from_ref(&HIDDEN_RANGES_KEY).cast()
}

fn cache_directory() -> String {
    let paths = unsafe {
        Retained::retain_autoreleased(NSSearchPathForDirectoriesInDomains(
            CACHES_DIRECTORY,
            USER_DOMAIN,
            true,
        ))
    };
    let caches = paths
        .and_then(|paths| paths.firstObject())
        .map(|path| path.to_string())
        .unwrap_or_default();
    format!("{caches}/astral/emoji")
}

fn cache_path(url: &str) -> String {
    let digest = sha256(url.as_bytes());
    format!("{}/{}", cache_directory(), hex(&digest[..16]))
}

fn number(object: Option<Retained<AnyObject>>) -> f64 {
    object.map_or(0.0, |number| unsafe { msg_send![&*number, doubleValue] })
}

fn frame_delay(source: *const c_void, index: usize) -> f64 {
    let properties = unsafe {
        Retained::from_raw(CGImageSourceCopyPropertiesAtIndex(
            source,
            index,
            core::ptr::null(),
        ))
    };
    let Some(properties) = properties else {
        return DEFAULT_DELAY;
    };
    let containers = unsafe {
        [
            (
                kCGImagePropertyWebPDictionary,
                [
                    kCGImagePropertyWebPUnclampedDelayTime,
                    kCGImagePropertyWebPDelayTime,
                ],
            ),
            (
                kCGImagePropertyGIFDictionary,
                [
                    kCGImagePropertyGIFUnclampedDelayTime,
                    kCGImagePropertyGIFDelayTime,
                ],
            ),
        ]
    };
    containers
        .iter()
        .filter_map(|(container, keys)| {
            let frame: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*properties, objectForKey: *container] };
            let frame = frame?;
            keys.iter()
                .map(|key| number(unsafe { msg_send![&*frame, objectForKey: *key] }))
                .find(|delay| *delay > 0.0)
        })
        .find(|delay| *delay > MINIMUM_DELAY)
        .unwrap_or(DEFAULT_DELAY)
}

fn thumbnail_options() -> Retained<AnyObject> {
    let options: Retained<AnyObject> =
        unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    let yes: Retained<AnyObject> = unsafe { msg_send![class!(NSNumber), numberWithBool: true] };
    let pixels: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNumber), numberWithDouble: OVERLAY_PIXELS] };
    unsafe {
        let _: () = msg_send![&*options, setObject: &*yes, forKey: kCGImageSourceCreateThumbnailFromImageAlways];
        let _: () =
            msg_send![&*options, setObject: &*pixels, forKey: kCGImageSourceThumbnailMaxPixelSize];
        let _: () = msg_send![&*options, setObject: &*yes, forKey: kCGImageSourceCreateThumbnailWithTransform];
    }
    options
}

fn screen_scale() -> CGFloat {
    let screen: Retained<AnyObject> = unsafe { msg_send![class!(UIScreen), mainScreen] };
    unsafe { msg_send![&*screen, scale] }
}

fn decoded_image(data: &AnyObject) -> Option<Retained<AnyObject>> {
    let source = unsafe { CGImageSourceCreateWithData(data, core::ptr::null()) };
    if source.is_null() {
        return None;
    }
    let count = unsafe { CGImageSourceGetCount(source) }.min(MAX_FRAMES);
    let options = thumbnail_options();
    let scale = screen_scale();
    let mut frames: Vec<Retained<AnyObject>> = Vec::new();
    let mut duration = 0.0;
    for index in 0..count {
        let frame = unsafe { CGImageSourceCreateThumbnailAtIndex(source, index, &*options) };
        if frame.is_null() {
            continue;
        }
        let image: Retained<AnyObject> = unsafe {
            msg_send![class!(UIImage), imageWithCGImage: frame.cast_const(), scale: scale, orientation: ORIENTATION_UP]
        };
        frames.push(image);
        unsafe { CGImageRelease(frame) };
        duration += frame_delay(source, index);
    }
    unsafe { CFRelease(source) };
    if frames.len() > 1 {
        let list = NSArray::from_retained_slice(&frames);
        return unsafe {
            msg_send![class!(UIImage), animatedImageWithImages: &*list, duration: duration]
        };
    }
    frames.into_iter().next()
}

fn cached(url: &str) -> Option<Retained<AnyObject>> {
    IMAGES.with_borrow(|images| {
        images
            .as_ref()
            .and_then(|images| unsafe { images.objectForKey(&NSString::from_str(url)) })
    })
}

fn download(url: &str) {
    let Some(link) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return;
    };
    LOADING.with_borrow_mut(|loading| loading.insert(url.to_owned()));
    let address = url.to_owned();
    let handler = RcBlock::new(
        move |body: *mut AnyObject, response: *mut AnyObject, error: *mut AnyObject| {
            let status = unsafe { response.as_ref() }
                .filter(|response| unsafe {
                    msg_send![*response, isKindOfClass: class!(NSHTTPURLResponse)]
                })
                .map_or(0, |response| unsafe { msg_send![response, statusCode] });
            let length: usize =
                unsafe { body.as_ref() }.map_or(0, |body| unsafe { msg_send![body, length] });
            if error.is_null() && status == HTTP_OK && length > 0 {
                let _ = std::fs::create_dir_all(cache_directory());
                let path = NSString::from_str(&cache_path(&address));
                let _: bool = unsafe { msg_send![body, writeToFile: &*path, atomically: true] };
            }
            let address = address.clone();
            DispatchQueue::main().exec_async(move || {
                LOADING.with_borrow_mut(|loading| loading.remove(&address));
                AstralRepaintEmojiComposers();
            });
        },
    );
    let session: Retained<AnyObject> = unsafe { msg_send![class!(NSURLSession), sharedSession] };
    let task: Retained<AnyObject> =
        unsafe { msg_send![&*session, dataTaskWithURL: &*link, completionHandler: &*handler] };
    let _: () = unsafe { msg_send![&*task, resume] };
}

fn image_for(url: &str) -> Option<Retained<AnyObject>> {
    if let Some(image) = cached(url) {
        return Some(image);
    }
    let path = NSString::from_str(&cache_path(url));
    let data: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(NSData), dataWithContentsOfFile: &*path] };
    if let Some(image) = data.and_then(|data| decoded_image(&data)) {
        IMAGES.with_borrow(|images| {
            if let Some(images) = images {
                unsafe { images.setObject_forKey(&image, &NSString::from_str(url)) };
            }
        });
        return Some(image);
    }
    if !LOADING.with_borrow(|loading| loading.contains(url)) {
        download(url);
    }
    None
}

fn codepoints(sequence: &str) -> String {
    sequence
        .chars()
        .map(|character| format!("{:x}", u32::from(character)))
        .collect::<Vec<_>>()
        .join("-")
}

fn remove_overlays(text_view: &AnyObject) {
    let subviews: Retained<NSArray<AnyObject>> = unsafe { msg_send![text_view, subviews] };
    for view in subviews.iter() {
        let tag: isize = unsafe { msg_send![&*view, tag] };
        if tag == OVERLAY_TAG {
            let _: () = unsafe { msg_send![&*view, removeFromSuperview] };
        }
    }
}

fn hidden_ranges(layout: *const AnyObject) -> Vec<NSRange> {
    let ranges = unsafe { objc_getAssociatedObject(layout, hidden_key()) };
    let Some(ranges) = (unsafe { ranges.as_ref() }) else {
        return Vec::new();
    };
    let ranges: &NSArray<AnyObject> = unsafe { &*core::ptr::from_ref(ranges).cast() };
    ranges
        .iter()
        .map(|value| unsafe { msg_send![&*value, rangeValue] })
        .collect()
}

fn intersection(first: NSRange, second: NSRange) -> NSRange {
    let start = first.location.max(second.location);
    let end = first.end().min(second.end());
    if end <= start {
        NSRange::new(start, 0)
    } else {
        NSRange::new(start, end - start)
    }
}

unsafe extern "C-unwind" fn draw_glyphs(
    layout: *mut AnyObject,
    selector: Sel,
    glyphs: NSRange,
    origin: CGPoint,
) {
    let Some(original) = ORIGINAL_DRAW_GLYPHS.get() else {
        return;
    };
    let hidden = hidden_ranges(layout);
    let Some(manager) = (unsafe { layout.as_ref() }).filter(|_| !hidden.is_empty()) else {
        return unsafe { original(layout, selector, glyphs, origin) };
    };
    let storage: Option<Retained<AnyObject>> = unsafe { msg_send![manager, textStorage] };
    let length: usize = storage.map_or(0, |storage| unsafe { msg_send![&*storage, length] });
    let mut cursor = glyphs.location;
    for range in hidden.into_iter().filter(|range| range.end() <= length) {
        let nothing: *mut NSRange = core::ptr::null_mut();
        let glyph_range: NSRange = unsafe {
            msg_send![manager, glyphRangeForCharacterRange: range, actualCharacterRange: nothing]
        };
        let skip = intersection(glyph_range, glyphs);
        if skip.length == 0 || skip.location < cursor {
            continue;
        }
        if skip.location > cursor {
            unsafe {
                original(
                    layout,
                    selector,
                    NSRange::new(cursor, skip.location - cursor),
                    origin,
                )
            };
        }
        cursor = skip.end();
    }
    if cursor < glyphs.end() {
        unsafe {
            original(
                layout,
                selector,
                NSRange::new(cursor, glyphs.end() - cursor),
                origin,
            )
        };
    }
}

fn hide_ranges(text_view: &AnyObject, mut ranges: Vec<NSRange>) {
    let layout: Retained<AnyObject> = unsafe { msg_send![text_view, layoutManager] };
    if hidden_ranges(&*layout).is_empty() && ranges.is_empty() {
        return;
    }
    ranges.sort_by_key(|range| range.location);
    let values: Vec<Retained<AnyObject>> = ranges
        .iter()
        .map(|range| unsafe { msg_send![class!(NSValue), valueWithRange: *range] })
        .collect();
    let list = (!values.is_empty()).then(|| NSArray::from_retained_slice(&values));
    let pointer = list.as_ref().map_or(core::ptr::null_mut(), |list| {
        Retained::as_ptr(list).cast_mut().cast()
    });
    unsafe {
        objc_setAssociatedObject(
            Retained::as_ptr(&layout).cast_mut(),
            hidden_key(),
            pointer,
            COPY_NONATOMIC,
        )
    };
    let storage: Retained<AnyObject> = unsafe { msg_send![text_view, textStorage] };
    let length: usize = unsafe { msg_send![&*storage, length] };
    let _: () =
        unsafe { msg_send![&*layout, invalidateDisplayForCharacterRange: NSRange::new(0, length)] };
}

fn overlay_frame(text_view: &AnyObject, characters: NSRange, side: CGFloat) -> Option<CGRect> {
    let layout: Retained<AnyObject> = unsafe { msg_send![text_view, layoutManager] };
    let container: Retained<AnyObject> = unsafe { msg_send![text_view, textContainer] };
    let _: () = unsafe { msg_send![&*layout, ensureLayoutForTextContainer: &*container] };
    let nothing: *mut NSRange = core::ptr::null_mut();
    let glyphs: NSRange = unsafe {
        msg_send![&*layout, glyphRangeForCharacterRange: characters, actualCharacterRange: nothing]
    };
    if glyphs.length == 0 {
        return None;
    }
    let line: CGRect = unsafe {
        msg_send![&*layout, lineFragmentUsedRectForGlyphAtIndex: glyphs.location, effectiveRange: nothing]
    };
    let at: CGRect = unsafe {
        msg_send![&*layout, boundingRectForGlyphRange: glyphs, inTextContainer: &*container]
    };
    let inset: UIEdgeInsets = unsafe { msg_send![text_view, textContainerInset] };
    if line.size.height <= 0.0 || at.size.width <= 0.0 {
        return None;
    }
    let size = side.min(at.size.width.max(side * 0.8));
    Some(CGRect::new(
        CGPoint::new(
            at.origin.x + inset.left + (at.size.width - size) / 2.0,
            line.origin.y + inset.top + (line.size.height - size) / 2.0,
        ),
        CGSize::new(size, size),
    ))
}

fn paint_when_shown(text_view: &AnyObject, attempts: u32) {
    if attempts == 0 {
        return;
    }
    let target = Sendable(Weak::from_retained(&text_view.retain()));
    let later = DispatchTime::try_from(RETRY_DELAY).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(later, move || {
        let Some(text_view) = target.into_inner().load() else {
            return;
        };
        let window: Option<Retained<AnyObject>> = unsafe { msg_send![&*text_view, window] };
        if window.is_some() {
            paint(&text_view);
        } else {
            paint_when_shown(&text_view, attempts - 1);
        }
    });
}

fn emoji_runs(text: &NSString) -> Vec<(NSRange, Retained<AnyObject>)> {
    let runs: RefCell<Vec<(NSRange, Retained<AnyObject>)>> = RefCell::new(Vec::new());
    let visit = RcBlock::new(
        |sequence: *mut NSString, range: NSRange, _: NSRange, stop: *mut Bool| {
            if runs.borrow().len() >= MAX_EMOJI {
                unsafe { *stop = Bool::YES };
                return;
            }
            let Some(sequence) = (unsafe { sequence.as_ref() }) else {
                return;
            };
            let first: u16 = if range.length > 0 {
                unsafe { msg_send![sequence, characterAtIndex: 0usize] }
            } else {
                0
            };
            if first < FIRST_EMOJI_UNIT {
                return;
            }
            let url = astral_core::app::emoji_url(&codepoints(&sequence.to_string()));
            if let Some(image) = (!url.is_empty()).then(|| image_for(&url)).flatten() {
                runs.borrow_mut().push((range, image));
            }
        },
    );
    let _: () = unsafe {
        msg_send![text, enumerateSubstringsInRange: NSRange::new(0, text.length()), options: COMPOSED_SEQUENCES, usingBlock: &*visit]
    };
    runs.take()
}

fn paint(text_view: &AnyObject) {
    let window: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, window] };
    if window.is_none() {
        paint_when_shown(text_view, SHOWN_ATTEMPTS);
        return;
    }
    let marked: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, markedTextRange] };
    if marked.is_some() {
        return;
    }
    remove_overlays(text_view);
    let text: Option<Retained<NSString>> = unsafe { msg_send![text_view, text] };
    let Some(text) = text.filter(|text| text.length() > 0 && astral_core::app::custom_emoji_pack())
    else {
        hide_ranges(text_view, Vec::new());
        return;
    };
    let font: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, font] };
    let line_height: CGFloat = font.map_or(0.0, |font| unsafe { msg_send![&*font, lineHeight] });
    let side = if line_height > 0.0 {
        line_height
    } else {
        DEFAULT_LINE_HEIGHT
    }
    .ceil();
    let mut hidden = Vec::new();
    for (range, image) in emoji_runs(&text) {
        let Some(frame) = overlay_frame(text_view, range, side) else {
            continue;
        };
        let overlay: Retained<AnyObject> =
            unsafe { msg_send![msg_send![class!(UIImageView), alloc], initWithFrame: frame] };
        let _: () = unsafe { msg_send![&*overlay, setImage: &*image] };
        let _: () = unsafe { msg_send![&*overlay, setContentMode: crate::runtime::ui::ASPECT_FIT] };
        let _: () = unsafe { msg_send![&*overlay, setUserInteractionEnabled: false] };
        let _: () = unsafe { msg_send![&*overlay, setTag: OVERLAY_TAG] };
        let _: () = unsafe { msg_send![text_view, addSubview: &*overlay] };
        hidden.push(range);
    }
    hide_ranges(text_view, hidden);
}

fn track(text_view: &AnyObject) {
    TEXT_VIEWS.with_borrow(|views| {
        if let Some(views) = views {
            views.addObject(Some(text_view));
        }
    });
}

fn tracked() -> Vec<Retained<AnyObject>> {
    TEXT_VIEWS.with_borrow(|views| {
        views
            .as_ref()
            .map(|views| views.allObjects().to_vec())
            .unwrap_or_default()
    })
}

fn find_in(view: &AnyObject, storage: &AnyObject, depth: usize) -> Option<Retained<AnyObject>> {
    let is_text_view: bool = unsafe { msg_send![view, isKindOfClass: class!(UITextView)] };
    if is_text_view {
        let own: Retained<AnyObject> = unsafe { msg_send![view, textStorage] };
        if core::ptr::eq(&*own, storage) {
            return Some(view.retain());
        }
    }
    if depth > SEARCH_DEPTH {
        return None;
    }
    let children: Retained<NSArray<AnyObject>> = unsafe { msg_send![view, subviews] };
    children
        .iter()
        .find_map(|child| find_in(&child, storage, depth + 1))
}

fn text_view_for(storage: &AnyObject) -> Option<Retained<AnyObject>> {
    let known = tracked().into_iter().find(|text_view| {
        let own: Retained<AnyObject> = unsafe { msg_send![&**text_view, textStorage] };
        core::ptr::eq(&*own, storage)
    });
    if known.is_some() {
        return known;
    }
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    scenes
        .iter()
        .filter(|scene| unsafe { msg_send![&**scene, isKindOfClass: class!(UIWindowScene)] })
        .find_map(|scene| {
            let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
            windows
                .iter()
                .find_map(|window| find_in(&window, storage, 0))
        })
}

fn paint_storage(storage: Weak<AnyObject>, attempts: u32) {
    let delay = if attempts == SHOWN_ATTEMPTS {
        Duration::ZERO
    } else {
        RETRY_DELAY
    };
    let later = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let storage = Sendable(storage);
    let _ = DispatchQueue::main().after(later, move || {
        let storage = storage.into_inner();
        let Some(strong) = storage.load() else {
            return;
        };
        let Some(text_view) = text_view_for(&strong) else {
            if attempts > 1 {
                paint_storage(storage, attempts - 1);
            }
            return;
        };
        track(&text_view);
        paint(&text_view);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRepaintEmojiComposers() {
    for text_view in tracked() {
        paint(&text_view);
    }
}

unsafe extern "C-unwind" fn did_move_to_window(view: *mut AnyObject, selector: Sel) {
    if let Some(original) = ORIGINAL_DID_MOVE.get() {
        unsafe { original(view, selector) };
    }
    let Some(text_view) = (unsafe { view.as_ref() }) else {
        return;
    };
    let window: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, window] };
    let text: Option<Retained<NSString>> = unsafe { msg_send![text_view, text] };
    if window.is_none() || text.is_none_or(|text| text.length() == 0) {
        return;
    }
    track(text_view);
    let target = Sendable(Weak::from_retained(&text_view.retain()));
    DispatchQueue::main().exec_async(move || {
        if let Some(text_view) = target.into_inner().load() {
            paint(&text_view);
        }
    });
}

fn hook_glyph_drawing() {
    let method = unsafe {
        class_getInstanceMethod(
            class!(NSLayoutManager),
            sel!(drawGlyphsForGlyphRange:atPoint:),
        )
    };
    if method.is_null() {
        return;
    }
    let replacement = unsafe { core::mem::transmute::<DrawGlyphs, Imp>(draw_glyphs) };
    if let Some(previous) = unsafe { method_setImplementation(method.cast_mut(), replacement) } {
        let _ =
            ORIGINAL_DRAW_GLYPHS.set(unsafe { core::mem::transmute::<Imp, DrawGlyphs>(previous) });
    }
}

fn hook_window_moves() {
    let text_view = class!(UITextView);
    let selector = sel!(didMoveToWindow);
    let method = unsafe { class_getInstanceMethod(text_view, selector) };
    if method.is_null() {
        return;
    }
    let replacement = unsafe { core::mem::transmute::<DidMoveToWindow, Imp>(did_move_to_window) };
    let inherited = unsafe { method_getImplementation(method) };
    let added = unsafe {
        class_addMethod(
            core::ptr::from_ref(text_view).cast_mut(),
            selector,
            replacement,
            method_getTypeEncoding(method),
        )
    };
    let previous = if added.as_bool() {
        inherited
    } else {
        unsafe { method_setImplementation(method.cast_mut(), replacement) }
    };
    if let Some(previous) = previous {
        let _ = ORIGINAL_DID_MOVE
            .set(unsafe { core::mem::transmute::<Imp, DidMoveToWindow>(previous) });
    }
}

fn observe(
    name: &NSString,
    queue: Option<&AnyObject>,
    handler: &block2::DynBlock<dyn Fn(core::ptr::NonNull<AnyObject>)>,
) {
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let nothing: *const AnyObject = core::ptr::null();
    let _: Retained<AnyObject> = unsafe {
        msg_send![&*center, addObserverForName: name, object: nothing, queue: queue, usingBlock: handler]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallEmojiComposer() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        hook_window_moves();
        hook_glyph_drawing();
        IMAGES.set(Some(unsafe { NSCache::new() }));
        TEXT_VIEWS.set(Some(NSHashTable::weakObjectsHashTable()));
        let edited = RcBlock::new(|notification: core::ptr::NonNull<AnyObject>| {
            let storage: Option<Retained<AnyObject>> =
                unsafe { msg_send![notification.as_ref(), object] };
            let Some(storage) = storage.filter(|storage| unsafe {
                msg_send![&**storage, isKindOfClass: class!(NSTextStorage)]
            }) else {
                return;
            };
            let mask: usize = unsafe { msg_send![&*storage, editedMask] };
            if mask & EDITED_CHARACTERS != 0 {
                paint_storage(Weak::from_retained(&storage), SHOWN_ATTEMPTS);
            }
        });
        observe(
            unsafe { NSTextStorageDidProcessEditingNotification },
            None,
            &edited,
        );
        let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
        let changed = RcBlock::new(|notification: core::ptr::NonNull<AnyObject>| {
            let text_view: Option<Retained<AnyObject>> =
                unsafe { msg_send![notification.as_ref(), object] };
            let Some(text_view) = text_view
                .filter(|view| unsafe { msg_send![&**view, isKindOfClass: class!(UITextView)] })
            else {
                return;
            };
            track(&text_view);
            paint(&text_view);
        });
        observe(
            unsafe { UITextViewTextDidChangeNotification },
            Some(&main),
            &changed,
        );
    });
}
