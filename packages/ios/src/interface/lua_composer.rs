use core::cell::RefCell;
use std::collections::HashSet;
use std::sync::Once;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{Message, class, msg_send};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSCache, NSDictionary, NSHashTable, NSRange, NSString, NSURL};
use objc2_ui_kit::UIEdgeInsets;
use serde_json::Value;

use crate::runtime::shared::Shared;

const COMPOSER_IDENTIFIER: &str = "chat-input-container";
const ANCESTOR_LIMIT: usize = 32;
const IMAGE_RUN_TAG: isize = 0x4149_4D47;
const UNDERLINE_SINGLE: isize = 1;
const TRAIT_ITALIC: u32 = 1 << 0;
const TRAIT_BOLD: u32 = 1 << 1;
const DEFAULT_FONT_SIZE: CGFloat = 16.0;
const IMAGE_SCALE: CGFloat = 1.375;
const TINY_FONT: CGFloat = 0.01;
const BASE_ATTRIBUTES_KEY: &str = "astral.liveMarkdown.baseAttributes";
const PAINTED_KEY: &str = "astral.liveMarkdown.painted";

unsafe extern "C" {
    static NSFontAttributeName: &'static NSString;
    static NSForegroundColorAttributeName: &'static NSString;
    static NSBackgroundColorAttributeName: &'static NSString;
    static NSStrikethroughStyleAttributeName: &'static NSString;
    static NSUnderlineStyleAttributeName: &'static NSString;
    static NSKernAttributeName: &'static NSString;
    static UIFontWeightRegular: CGFloat;
    static UITextViewTextDidChangeNotification: &'static NSString;
    static UITextViewTextDidBeginEditingNotification: &'static NSString;
}

thread_local! {
    static COMPOSERS: RefCell<Option<Retained<NSHashTable<AnyObject>>>> = const { RefCell::new(None) };
    static RUN_IMAGES: RefCell<Option<Retained<NSCache<NSString, AnyObject>>>> = const { RefCell::new(None) };
    static LOADING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

struct ImageRun {
    range: NSRange,
    image: String,
}

struct StyledRun {
    range: NSRange,
    style: String,
}

fn styled_keys() -> [&'static NSString; 6] {
    unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSBackgroundColorAttributeName,
            NSStrikethroughStyleAttributeName,
            NSUnderlineStyleAttributeName,
            NSKernAttributeName,
        ]
    }
}

fn base_key() -> Retained<NSString> {
    NSString::from_str(BASE_ATTRIBUTES_KEY)
}

fn composers() -> Vec<Retained<AnyObject>> {
    COMPOSERS.with_borrow(|table| {
        table
            .as_ref()
            .map(|table| table.allObjects().to_vec())
            .unwrap_or_default()
    })
}

fn cached_image(url: &str) -> Option<Retained<AnyObject>> {
    RUN_IMAGES.with_borrow(|cache| {
        cache
            .as_ref()
            .and_then(|cache| unsafe { cache.objectForKey(&NSString::from_str(url)) })
    })
}

fn superview(view: &AnyObject) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![view, superview] }
}

fn is_composer(text_view: &AnyObject) -> bool {
    core::iter::successors(Some(text_view.retain()), |view| superview(view))
        .take(ANCESTOR_LIMIT)
        .any(|view| {
            let identifier: Option<Retained<NSString>> =
                unsafe { msg_send![&*view, accessibilityIdentifier] };
            identifier.is_some_and(|identifier| identifier.to_string() == COMPOSER_IDENTIFIER)
        })
}

fn attributes_at(
    storage: &AnyObject,
    index: usize,
    effective: *mut NSRange,
) -> Retained<NSDictionary<NSString, AnyObject>> {
    unsafe { msg_send![storage, attributesAtIndex: index, effectiveRange: effective] }
}

fn base_attributes(storage: &AnyObject, index: usize) -> Retained<AnyObject> {
    let attributes = attributes_at(storage, index, core::ptr::null_mut());
    let base: Retained<AnyObject> = unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    for key in styled_keys() {
        if let Some(value) = attributes.objectForKey(key) {
            let _: () = unsafe { msg_send![&*base, setObject: &*value, forKey: key] };
        }
    }
    base
}

fn length_of(storage: &AnyObject) -> usize {
    unsafe { msg_send![storage, length] }
}

fn restore_base_attributes(storage: &AnyObject) {
    let length = length_of(storage);
    if length == 0 {
        return;
    }
    let saved: RefCell<Vec<(NSRange, Retained<AnyObject>)>> = RefCell::new(Vec::new());
    let collect = RcBlock::new(|base: *mut AnyObject, range: NSRange, _: *mut Bool| {
        if let Some(base) = unsafe { base.as_ref() } {
            saved.borrow_mut().push((range, base.retain()));
        }
    });
    let key = base_key();
    let _: () = unsafe {
        msg_send![storage, enumerateAttribute: &*key, inRange: NSRange::new(0, length), options: 0usize, usingBlock: &*collect]
    };
    let _: () = unsafe { msg_send![storage, beginEditing] };
    for (range, base) in saved.take() {
        let base: &NSDictionary<NSString, AnyObject> =
            unsafe { &*core::ptr::from_ref(&*base).cast() };
        for attribute in styled_keys() {
            match base.objectForKey(attribute) {
                Some(value) => {
                    let _: () = unsafe {
                        msg_send![storage, addAttribute: attribute, value: &*value, range: range]
                    };
                }
                None => {
                    let _: () =
                        unsafe { msg_send![storage, removeAttribute: attribute, range: range] };
                }
            }
        }
        let _: () = unsafe { msg_send![storage, removeAttribute: &*key, range: range] };
    }
    let _: () = unsafe { msg_send![storage, endEditing] };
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

fn store_base_attributes(storage: &AnyObject, range: NSRange) {
    let key = base_key();
    let mut cursor = range.location;
    while cursor < range.end() {
        let mut effective = NSRange::new(0, 0);
        let attributes = attributes_at(storage, cursor, &mut effective);
        let subrange = intersection(effective, range);
        if attributes.objectForKey(&key).is_none() {
            let base = base_attributes(storage, cursor);
            let _: () =
                unsafe { msg_send![storage, addAttribute: &*key, value: &*base, range: subrange] };
        }
        cursor = subrange.end().max(cursor + 1);
    }
}

fn styled_font(base: &AnyObject, style: &str) -> Option<Retained<AnyObject>> {
    let size: CGFloat = unsafe { msg_send![base, pointSize] };
    if style == "code" {
        return unsafe {
            msg_send![class!(UIFont), monospacedSystemFontOfSize: size * 0.9, weight: UIFontWeightRegular]
        };
    }
    let traits = match style {
        "bold" => TRAIT_BOLD,
        "italic" => TRAIT_ITALIC,
        _ => 0,
    };
    let scale = match style {
        "heading1" => 1.45,
        "heading2" => 1.3,
        "heading3" => 1.15,
        "subtext" => 0.85,
        _ => 1.0,
    };
    let mut descriptor: Retained<AnyObject> = unsafe { msg_send![base, fontDescriptor] };
    if traits != 0 {
        let traited: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*descriptor, fontDescriptorWithSymbolicTraits: traits] };
        if let Some(traited) = traited {
            descriptor = traited;
        }
    }
    unsafe { msg_send![class!(UIFont), fontWithDescriptor: &*descriptor, size: size * scale] }
}

fn attribute_at(storage: &AnyObject, name: &NSString, index: usize) -> Option<Retained<AnyObject>> {
    let nothing: *mut NSRange = core::ptr::null_mut();
    unsafe { msg_send![storage, attribute: name, atIndex: index, effectiveRange: nothing] }
}

fn add(storage: &AnyObject, name: &NSString, value: &AnyObject, range: NSRange) {
    let _: () = unsafe { msg_send![storage, addAttribute: name, value: value, range: range] };
}

fn faded(color: &AnyObject, alpha: CGFloat) -> Retained<AnyObject> {
    unsafe { msg_send![color, colorWithAlphaComponent: alpha] }
}

fn gray(white: CGFloat, alpha: CGFloat) -> Retained<AnyObject> {
    unsafe { msg_send![class!(UIColor), colorWithWhite: white, alpha: alpha] }
}

fn number(value: isize) -> Retained<AnyObject> {
    unsafe { msg_send![class!(NSNumber), numberWithInteger: value] }
}

fn apply_style(storage: &AnyObject, text_view: &AnyObject, style: &str, range: NSRange) {
    if range.length == 0 || range.end() > length_of(storage) {
        return;
    }
    store_base_attributes(storage, range);
    let index = range.location;
    let color = attribute_at(storage, unsafe { NSForegroundColorAttributeName }, index)
        .or_else(|| unsafe { msg_send![text_view, textColor] });
    let font = attribute_at(storage, unsafe { NSFontAttributeName }, index)
        .or_else(|| unsafe { msg_send![text_view, font] });
    let foreground = unsafe { NSForegroundColorAttributeName };
    match style {
        "marker" => {
            if let Some(color) = &color {
                add(storage, foreground, &faded(color, 0.4), range);
            }
            return;
        }
        "quote" | "subtext" => {
            let alpha = if style == "quote" { 0.75 } else { 0.65 };
            if let Some(color) = &color {
                add(storage, foreground, &faded(color, alpha), range);
            }
        }
        "strike" => {
            return add(
                storage,
                unsafe { NSStrikethroughStyleAttributeName },
                &number(UNDERLINE_SINGLE),
                range,
            );
        }
        "underline" => {
            return add(
                storage,
                unsafe { NSUnderlineStyleAttributeName },
                &number(UNDERLINE_SINGLE),
                range,
            );
        }
        "spoiler" => {
            return add(
                storage,
                unsafe { NSBackgroundColorAttributeName },
                &gray(0.0, 0.35),
                range,
            );
        }
        "code" => add(
            storage,
            unsafe { NSBackgroundColorAttributeName },
            &gray(0.5, 0.2),
            range,
        ),
        _ => {}
    }
    if let Some(styled) = font.as_ref().and_then(|font| styled_font(font, style)) {
        add(storage, unsafe { NSFontAttributeName }, &styled, range);
    }
}

fn image_side(text_view: &AnyObject) -> CGFloat {
    let font: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, font] };
    let size: CGFloat = font.map_or(DEFAULT_FONT_SIZE, |font| unsafe {
        msg_send![&*font, pointSize]
    });
    (size * IMAGE_SCALE).round()
}

fn hide_run(storage: &AnyObject, text_view: &AnyObject, range: NSRange) {
    if range.length == 0 || range.end() > length_of(storage) {
        return;
    }
    store_base_attributes(storage, range);
    let tiny: Retained<AnyObject> =
        unsafe { msg_send![class!(UIFont), systemFontOfSize: TINY_FONT] };
    let side = image_side(text_view);
    let string: Retained<NSString> = unsafe { msg_send![storage, string] };
    let hidden: Retained<NSString> = unsafe { msg_send![&*string, substringWithRange: range] };
    let attributes = NSDictionary::from_retained_objects(
        &[unsafe { NSFontAttributeName }],
        std::slice::from_ref(&tiny),
    );
    let glyphs: CGSize = unsafe { msg_send![&*hidden, sizeWithAttributes: &*attributes] };
    let clear: Retained<AnyObject> = unsafe { msg_send![class!(UIColor), clearColor] };
    add(
        storage,
        unsafe { NSForegroundColorAttributeName },
        &clear,
        range,
    );
    add(storage, unsafe { NSFontAttributeName }, &tiny, range);
    let kern: Retained<AnyObject> = unsafe {
        msg_send![class!(NSNumber), numberWithDouble: (side + 2.0 - glyphs.width).max(0.0)]
    };
    add(
        storage,
        unsafe { NSKernAttributeName },
        &kern,
        NSRange::new(range.end() - 1, 1),
    );
}

fn load_run_image(url: &str) {
    if cached_image(url).is_some() || LOADING.with_borrow(|loading| loading.contains(url)) {
        return;
    }
    let Some(link) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return;
    };
    LOADING.with_borrow_mut(|loading| loading.insert(url.to_owned()));
    let address = url.to_owned();
    let handler = RcBlock::new(
        move |data: *mut AnyObject, _: *mut AnyObject, _: *mut AnyObject| {
            let image: Option<Retained<AnyObject>> = unsafe { data.as_ref() }
                .and_then(|data| unsafe { msg_send![class!(UIImage), imageWithData: data] });
            let image = image.map(Shared);
            let address = address.clone();
            DispatchQueue::main().exec_async(move || {
                LOADING.with_borrow_mut(|loading| loading.remove(&address));
                let Some(image) = image else {
                    return;
                };
                RUN_IMAGES.with_borrow(|cache| {
                    if let Some(cache) = cache {
                        unsafe {
                            cache.setObject_forKey(image.get(), &NSString::from_str(&address))
                        };
                    }
                });
                for text_view in composers() {
                    set_painted(&text_view, None);
                    paint(&text_view);
                }
            });
        },
    );
    let session: Retained<AnyObject> = unsafe { msg_send![class!(NSURLSession), sharedSession] };
    let task: Retained<AnyObject> =
        unsafe { msg_send![&*session, dataTaskWithURL: &*link, completionHandler: &*handler] };
    let _: () = unsafe { msg_send![&*task, resume] };
}

fn place_run_images(text_view: &AnyObject, images: &[ImageRun]) {
    let subviews: Retained<NSArray<AnyObject>> = unsafe { msg_send![text_view, subviews] };
    for view in subviews.iter() {
        let tag: isize = unsafe { msg_send![&*view, tag] };
        if tag == IMAGE_RUN_TAG {
            let _: () = unsafe { msg_send![&*view, removeFromSuperview] };
        }
    }
    if images.is_empty() {
        return;
    }
    let layout: Retained<AnyObject> = unsafe { msg_send![text_view, layoutManager] };
    let container: Retained<AnyObject> = unsafe { msg_send![text_view, textContainer] };
    let _: () = unsafe { msg_send![&*layout, ensureLayoutForTextContainer: &*container] };
    let side = image_side(text_view);
    let inset: UIEdgeInsets = unsafe { msg_send![text_view, textContainerInset] };
    for run in images {
        let Some(image) = cached_image(&run.image) else {
            load_run_image(&run.image);
            continue;
        };
        let nothing: *mut NSRange = core::ptr::null_mut();
        let glyphs: NSRange = unsafe {
            msg_send![&*layout, glyphRangeForCharacterRange: run.range, actualCharacterRange: nothing]
        };
        if glyphs.length == 0 {
            continue;
        }
        let bounds: CGRect = unsafe {
            msg_send![&*layout, boundingRectForGlyphRange: glyphs, inTextContainer: &*container]
        };
        let line: CGRect = unsafe {
            msg_send![&*layout, lineFragmentRectForGlyphAtIndex: glyphs.location, effectiveRange: nothing]
        };
        let view: Retained<AnyObject> =
            unsafe { msg_send![msg_send![class!(UIImageView), alloc], initWithImage: &*image] };
        let _: () = unsafe { msg_send![&*view, setTag: IMAGE_RUN_TAG] };
        let _: () = unsafe { msg_send![&*view, setContentMode: crate::runtime::ui::ASPECT_FIT] };
        let _: () = unsafe { msg_send![&*view, setUserInteractionEnabled: false] };
        let middle = line.origin.y + line.size.height / 2.0;
        let frame = CGRect::new(
            CGPoint::new(
                inset.left + bounds.origin.x + 1.0,
                inset.top + middle - side / 2.0,
            ),
            CGSize::new(side, side),
        );
        let _: () = unsafe { msg_send![&*view, setFrame: frame] };
        let _: () = unsafe { msg_send![text_view, addSubview: &*view] };
    }
}

fn painted(text_view: &AnyObject) -> Option<String> {
    let key = NSString::from_str(PAINTED_KEY);
    let layer: Retained<AnyObject> = unsafe { msg_send![text_view, layer] };
    let value: Option<Retained<NSString>> = unsafe { msg_send![&*layer, valueForKey: &*key] };
    value.map(|value| value.to_string())
}

fn set_painted(text_view: &AnyObject, signature: Option<&str>) {
    let key = NSString::from_str(PAINTED_KEY);
    let layer: Retained<AnyObject> = unsafe { msg_send![text_view, layer] };
    let value = signature.map(NSString::from_str);
    let _: () = unsafe { msg_send![&*layer, setValue: value.as_deref(), forKey: &*key] };
}

fn runs(text: &str, length: usize) -> (Vec<StyledRun>, Vec<ImageRun>) {
    let styles = astral_core::lua::host::events::composer_styles(text.as_bytes());
    let mut styled = Vec::new();
    let mut images = Vec::new();
    for run in styles.as_array().into_iter().flatten() {
        let first = run.get("from").and_then(Value::as_u64).unwrap_or(0) as usize;
        let end = run.get("to").and_then(Value::as_u64).unwrap_or(0) as usize;
        let Some(style) = run.get("style").and_then(Value::as_str) else {
            continue;
        };
        if end <= first || end > length {
            continue;
        }
        let range = NSRange::new(first, end - first);
        match run
            .get("image")
            .and_then(Value::as_str)
            .filter(|image| style == "image" && !image.is_empty())
        {
            Some(image) => images.push(ImageRun {
                range,
                image: image.to_owned(),
            }),
            None => styled.push(StyledRun {
                range,
                style: style.to_owned(),
            }),
        }
    }
    (styled, images)
}

fn signature(text: &str, styled: &[StyledRun], images: &[ImageRun]) -> String {
    let styled: Vec<String> = styled
        .iter()
        .map(|run| format!("{}:{}:{}", run.range.location, run.range.length, run.style))
        .collect();
    let images: Vec<String> = images
        .iter()
        .map(|run| {
            format!(
                "{}:{}:{}:{}",
                run.range.location,
                run.range.length,
                run.image,
                cached_image(&run.image).is_some()
            )
        })
        .collect();
    format!("{text}\n{}\n{}", styled.join(","), images.join(","))
}

fn paint(text_view: &AnyObject) {
    let window: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, window] };
    let marked: Option<Retained<AnyObject>> = unsafe { msg_send![text_view, markedTextRange] };
    if window.is_none() || marked.is_some() || !is_composer(text_view) {
        return;
    }
    let text: Option<Retained<NSString>> = unsafe { msg_send![text_view, text] };
    let text = text.map(|text| text.to_string()).unwrap_or_default();
    let storage: Retained<AnyObject> = unsafe { msg_send![text_view, textStorage] };
    let (styled, images) = runs(&text, length_of(&storage));
    let signature = signature(&text, &styled, &images);
    if painted(text_view).as_deref() == Some(signature.as_str()) {
        return;
    }
    restore_base_attributes(&storage);
    let _: () = unsafe { msg_send![&*storage, beginEditing] };
    for run in &styled {
        apply_style(&storage, text_view, &run.style, run.range);
    }
    for run in images
        .iter()
        .filter(|run| cached_image(&run.image).is_some())
    {
        hide_run(&storage, text_view, run.range);
    }
    let _: () = unsafe { msg_send![&*storage, endEditing] };
    place_run_images(text_view, &images);
    set_painted(text_view, Some(&signature));
    let _: () = unsafe { msg_send![text_view, setNeedsDisplay] };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRepaintLuaComposers() {
    for text_view in composers() {
        paint(&text_view);
    }
}

fn observe_composer_edits(center: &AnyObject, name: &NSString) {
    let main: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
    let handler = RcBlock::new(|notification: core::ptr::NonNull<AnyObject>| {
        let text_view: Option<Retained<AnyObject>> =
            unsafe { msg_send![notification.as_ref(), object] };
        let Some(text_view) = text_view else {
            return;
        };
        let is_text_view: bool =
            unsafe { msg_send![&*text_view, isKindOfClass: class!(UITextView)] };
        if !is_text_view || !is_composer(&text_view) {
            return;
        }
        COMPOSERS.with_borrow(|table| {
            if let Some(table) = table {
                table.addObject(Some(&text_view));
            }
        });
        paint(&text_view);
    });
    let nothing: *const AnyObject = core::ptr::null();
    let _: Retained<AnyObject> = unsafe {
        msg_send![center, addObserverForName: name, object: nothing, queue: &*main, usingBlock: &*handler]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallLuaComposer() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        COMPOSERS.set(Some(NSHashTable::weakObjectsHashTable()));
        RUN_IMAGES.set(Some(unsafe { NSCache::new() }));
        let center: Retained<AnyObject> =
            unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
        observe_composer_edits(&center, unsafe { UITextViewTextDidChangeNotification });
        observe_composer_edits(&center, unsafe {
            UITextViewTextDidBeginEditingNotification
        });
    });
}

fn find_composer(view: &AnyObject) -> Option<Retained<AnyObject>> {
    let is_text_view: bool = unsafe { msg_send![view, isKindOfClass: class!(UITextView)] };
    let hidden: bool = unsafe { msg_send![view, isHidden] };
    if is_text_view && !hidden && is_composer(view) {
        return Some(view.retain());
    }
    let children: Retained<NSArray<AnyObject>> = unsafe { msg_send![view, subviews] };
    children.iter().find_map(|child| find_composer(&child))
}

fn visible_composer() -> Option<Retained<AnyObject>> {
    let tracked = composers().into_iter().rev().find(|text_view| {
        let window: Option<Retained<AnyObject>> = unsafe { msg_send![&**text_view, window] };
        window.is_some() && is_composer(text_view)
    });
    if tracked.is_some() {
        return tracked;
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
            windows.iter().find_map(|window| find_composer(&window))
        })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInsertComposerText(text: &NSString, replace: Bool) -> Bool {
    let Some(composer) = visible_composer() else {
        return Bool::NO;
    };
    let focused: bool = unsafe { msg_send![&*composer, isFirstResponder] };
    if !focused {
        let _: bool = unsafe { msg_send![&*composer, becomeFirstResponder] };
    }
    let current: Retained<NSString> = unsafe { msg_send![&*composer, text] };
    if replace.as_bool() {
        let _: () =
            unsafe { msg_send![&*composer, setSelectedRange: NSRange::new(0, current.length())] };
    }
    if text.length() > 0 {
        let _: () = unsafe { msg_send![&*composer, insertText: text] };
    } else if replace.as_bool() && current.length() > 0 {
        let _: () = unsafe { msg_send![&*composer, deleteBackward] };
    }
    Bool::YES
}
