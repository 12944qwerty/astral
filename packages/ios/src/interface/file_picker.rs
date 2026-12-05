use core::cell::{Cell, RefCell};
use std::sync::{Once, OnceLock};

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, Imp, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGSize};
use objc2_foundation::{NSArray, NSRange, NSString, NSURL};
use objc2_ui_kit::{UIEdgeInsets, UIResponder, UIViewController};

use crate::phoenix::image::top_controller;
use crate::runtime::shared::Sendable;
use crate::runtime::swizzle::{self, Kind};
use crate::runtime::ui::{activate, anchor, color, equal, without_autoresizing};

const MAXIMUM_FILE: usize = 1 << 20;
const PAGE_SHEET: isize = 1;
const ALERT_STYLE: isize = 1;
const DEFAULT_ACTION: isize = 0;
const CANCEL_ITEM: isize = 1;
const SAVE_ITEM: isize = 3;
const EDITOR_RADIUS: CGFloat = 10.0;
const EDITOR_MARGIN: CGFloat = 16.0;
const EDITOR_GAP: CGFloat = 12.0;
const EDITOR_SIZE: CGSize = CGSize {
    width: 560.0,
    height: 520.0,
};
const FALLBACK_TYPES: [&str; 2] = ["public.plain-text", "public.data"];

type StartAccessing = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
type FileCompletion = RcBlock<dyn Fn(*mut AnyObject, *mut NSString)>;
type PluginCompletion = RcBlock<dyn Fn(u64, *mut NSString, *mut NSString, *mut NSString)>;
type TextCompletion = RcBlock<dyn Fn(*mut NSString)>;

unsafe extern "C" {
    static UIFontTextStyleBody: &'static NSString;
}

static ORIGINAL_START_ACCESSING: OnceLock<StartAccessing> = OnceLock::new();

thread_local! {
    static PICKER: RefCell<Option<Retained<FilePicker>>> = const { RefCell::new(None) };
}

unsafe extern "C-unwind" fn start_accessing(url: *mut AnyObject, selector: Sel) -> Bool {
    if let Some(original) = ORIGINAL_START_ACCESSING.get() {
        unsafe { original(url, selector) };
    }
    Bool::YES
}

fn install_security_scoped_compatibility() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let replacement = unsafe { core::mem::transmute::<StartAccessing, Imp>(start_accessing) };
        let selector = sel!(startAccessingSecurityScopedResource);
        if let Some(previous) =
            unsafe { swizzle::replace(class!(NSURL), &Kind::Instance, selector, replacement) }
        {
            let _ = ORIGINAL_START_ACCESSING
                .set(unsafe { core::mem::transmute::<Imp, StartAccessing>(previous) });
        }
    });
}

fn text_pointer(value: Option<&Retained<NSString>>) -> *mut NSString {
    value.map_or(core::ptr::null_mut(), |value| {
        Retained::as_ptr(value).cast_mut()
    })
}

#[derive(Default)]
struct PickerState {
    completion: RefCell<Option<FileCompletion>>,
    plugin_completion: RefCell<Option<PluginCompletion>>,
    request: Cell<u64>,
    controller: RefCell<Option<Weak<AnyObject>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralFilePicker"]
    #[thread_kind = MainThreadOnly]
    #[ivars = PickerState]
    struct FilePicker;

    impl FilePicker {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _controller: &AnyObject, urls: &NSArray<NSURL>) {
            let url = urls.firstObject();
            if self.ivars().plugin_completion.borrow().is_some() {
                self.finish_plugin_pick(url.as_deref());
                return;
            }
            self.finish_file_pick(url.as_deref());
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn was_cancelled(&self, _controller: &AnyObject) {
            let completion = self.ivars().plugin_completion.take();
            PICKER.set(None);
            if let Some(completion) = completion {
                let cancelled = NSString::from_str("cancelled");
                completion.call((self.ivars().request.get(), core::ptr::null_mut(), core::ptr::null_mut(), text_pointer(Some(&cancelled))));
            }
        }
    }
);

fn read_limited(url: &NSURL) -> Result<Retained<AnyObject>, &'static str> {
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let handle: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSFileHandle), fileHandleForReadingFromURL: url, error: failure]
    };
    let data: Option<Retained<AnyObject>> = handle
        .as_ref()
        .and_then(|handle| unsafe { msg_send![&**handle, readDataOfLength: MAXIMUM_FILE + 1] });
    if let Some(handle) = &handle {
        let _: () = unsafe { msg_send![&**handle, closeFile] };
    }
    let data = data.ok_or("file_unreadable")?;
    let length: usize = unsafe { msg_send![&*data, length] };
    if length > MAXIMUM_FILE {
        return Err("file_too_large");
    }
    Ok(data)
}

impl FilePicker {
    fn create(marker: MainThreadMarker, state: PickerState) -> Retained<Self> {
        unsafe { msg_send![super(Self::alloc(marker).set_ivars(state)), init] }
    }

    fn finish_file_pick(&self, url: Option<&NSURL>) {
        let data = url.map(|url| {
            let scoped: bool = unsafe { msg_send![url, startAccessingSecurityScopedResource] };
            let data = read_limited(url).ok();
            if scoped {
                let _: () = unsafe { msg_send![url, stopAccessingSecurityScopedResource] };
            }
            data
        });
        let name = url.and_then(NSURL::lastPathComponent);
        let completion = self.ivars().completion.take();
        PICKER.set(None);
        if let Some(completion) = completion {
            let data = data.flatten();
            let data_pointer = data.as_ref().map_or(core::ptr::null_mut(), |data| {
                Retained::as_ptr(data).cast_mut()
            });
            completion.call((data_pointer, text_pointer(name.as_ref())));
        }
    }

    fn finish_plugin_pick(&self, url: Option<&NSURL>) {
        let completion = self.ivars().plugin_completion.take();
        let request = self.ivars().request.get();
        PICKER.set(None);
        let Some(completion) = completion else {
            return;
        };
        let Some(url) = url.filter(|url| url.isFileURL()) else {
            let unavailable = NSString::from_str("file_unavailable");
            completion.call((
                request,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                text_pointer(Some(&unavailable)),
            ));
            return;
        };
        let scoped: bool = unsafe { msg_send![url, startAccessingSecurityScopedResource] };
        let path = url.path();
        let name = url.lastPathComponent();
        completion.call((
            request,
            text_pointer(path.as_ref()),
            text_pointer(name.as_ref()),
            core::ptr::null_mut(),
        ));
        if scoped {
            let _: () = unsafe { msg_send![url, stopAccessingSecurityScopedResource] };
        }
    }
}

fn content_types(extensions: &[String], always_fallback: bool) -> Retained<NSArray<AnyObject>> {
    let mut types: Vec<Retained<AnyObject>> = extensions
        .iter()
        .filter_map(|extension| unsafe {
            msg_send![class!(UTType), typeWithFilenameExtension: &*NSString::from_str(extension)]
        })
        .collect();
    if always_fallback || types.is_empty() {
        types.extend(FALLBACK_TYPES.iter().filter_map(|identifier| unsafe {
            msg_send![class!(UTType), typeWithIdentifier: &*NSString::from_str(identifier)]
        }));
    }
    NSArray::from_retained_slice(&types)
}

fn present_picker(top: &AnyObject, delegate: &FilePicker, types: &NSArray<AnyObject>) {
    let picker: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(UIDocumentPickerViewController), alloc], initForOpeningContentTypes: types]
    };
    let _: () = unsafe { msg_send![&*picker, setDelegate: delegate] };
    delegate
        .ivars()
        .controller
        .replace(Some(Weak::from_retained(&picker)));
    let nothing: *const AnyObject = core::ptr::null();
    let _: () = unsafe {
        msg_send![top, presentViewController: &*picker, animated: true, completion: nothing]
    };
}

fn strings(values: &NSArray<NSString>) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPickFile(
    extensions: &NSArray<NSString>,
    completion: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>,
) {
    install_security_scoped_compatibility();
    let extensions = strings(extensions);
    let completion = Sendable(completion.copy());
    DispatchQueue::main().exec_async(move || {
        let completion = completion.into_inner();
        let Some(marker) = MainThreadMarker::new() else {
            return;
        };
        let busy = PICKER.with_borrow(Option::is_some);
        let Some(top) = top_controller().filter(|_| !busy) else {
            completion.call((core::ptr::null_mut(), core::ptr::null_mut()));
            return;
        };
        let delegate = FilePicker::create(
            marker,
            PickerState {
                completion: RefCell::new(Some(completion)),
                ..PickerState::default()
            },
        );
        PICKER.set(Some(delegate.clone()));
        present_picker(&top, &delegate, &content_types(&extensions, true));
    });
}

fn plugin_failure(completion: &PluginCompletion, request: u64, error: &str) {
    let error = NSString::from_str(error);
    completion.call((
        request,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        text_pointer(Some(&error)),
    ));
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPickPluginFile(
    request: u64,
    extensions: &NSArray<NSString>,
    completion: &DynBlock<dyn Fn(u64, *mut NSString, *mut NSString, *mut NSString)>,
) -> Bool {
    install_security_scoped_compatibility();
    let extensions = strings(extensions);
    let completion = Sendable(completion.copy());
    DispatchQueue::main().exec_async(move || {
        let completion = completion.into_inner();
        let Some(marker) = MainThreadMarker::new() else {
            return;
        };
        if PICKER.with_borrow(Option::is_some) {
            plugin_failure(&completion, request, "picker_busy");
            return;
        }
        let Some(top) = top_controller() else {
            plugin_failure(&completion, request, "picker_unavailable");
            return;
        };
        let state = PickerState {
            plugin_completion: RefCell::new(Some(completion)),
            request: Cell::new(request),
            ..PickerState::default()
        };
        let delegate = FilePicker::create(marker, state);
        PICKER.set(Some(delegate.clone()));
        present_picker(&top, &delegate, &content_types(&extensions, false));
    });
    Bool::YES
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralCancelPluginFile(request: u64) {
    DispatchQueue::main().exec_async(move || {
        let Some(picker) = PICKER
            .with_borrow(Clone::clone)
            .filter(|picker| picker.ivars().request.get() == request)
        else {
            return;
        };
        PICKER.set(None);
        picker.ivars().plugin_completion.take();
        let controller = picker
            .ivars()
            .controller
            .borrow()
            .as_ref()
            .and_then(Weak::load);
        if let Some(controller) = controller {
            let nothing: *const AnyObject = core::ptr::null();
            let _: () = unsafe {
                msg_send![&*controller, dismissViewControllerAnimated: false, completion: nothing]
            };
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralShowAlert(title: &NSString, message: &NSString) {
    AstralShowAlertWithPresentation(title, message, None);
}

pub fn show_alert(title: &str, message: &str, completion: Option<RcBlock<dyn Fn(Bool)>>) {
    let Some(top) = top_controller() else {
        if let Some(completion) = completion {
            completion.call((Bool::NO,));
        }
        return;
    };
    let alert: Retained<AnyObject> = unsafe {
        msg_send![class!(UIAlertController), alertControllerWithTitle: &*NSString::from_str(title), message: &*NSString::from_str(message), preferredStyle: ALERT_STYLE]
    };
    let nothing: *const AnyObject = core::ptr::null();
    let action: Retained<AnyObject> = unsafe {
        msg_send![class!(UIAlertAction), actionWithTitle: &*NSString::from_str("OK"), style: DEFAULT_ACTION, handler: nothing]
    };
    let _: () = unsafe { msg_send![&*alert, addAction: &*action] };
    let presented = RcBlock::new(move || {
        if let Some(completion) = &completion {
            completion.call((Bool::YES,));
        }
    });
    let _: () = unsafe {
        msg_send![&*top, presentViewController: &*alert, animated: true, completion: &*presented]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralShowAlertWithPresentation(
    title: &NSString,
    message: &NSString,
    completion: Option<&DynBlock<dyn Fn(Bool)>>,
) {
    let title = title.to_string();
    let message = message.to_string();
    let completion = Sendable(completion.map(DynBlock::copy));
    DispatchQueue::main().exec_async(move || show_alert(&title, &message, completion.into_inner()));
}

#[derive(Default)]
struct EditorState {
    title: RefCell<String>,
    initial: RefCell<String>,
    maximum_length: Cell<usize>,
    text_view: RefCell<Option<Retained<AnyObject>>>,
    completion: RefCell<Option<TextCompletion>>,
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "AstralTextEditorController"]
    #[thread_kind = MainThreadOnly]
    #[ivars = EditorState]
    struct TextEditor;

    impl TextEditor {
        #[unsafe(method(viewDidLoad))]
        fn view_did_load(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            self.build();
        }

        #[unsafe(method(textView:shouldChangeTextInRange:replacementText:))]
        fn should_change(&self, text_view: &AnyObject, range: NSRange, text: &NSString) -> bool {
            let current: Retained<NSString> = unsafe { msg_send![text_view, text] };
            let updated: Retained<NSString> = unsafe { msg_send![&*current, stringByReplacingCharactersInRange: range, withString: text] };
            updated.to_string().len() <= self.ivars().maximum_length.get()
        }

        #[unsafe(method(cancel))]
        fn cancel(&self) {
            self.finish(None);
        }

        #[unsafe(method(save))]
        fn save(&self) {
            let text_view = self.ivars().text_view.borrow().clone();
            let value: Option<Retained<NSString>> = text_view.and_then(|view| unsafe { msg_send![&*view, text] });
            self.finish(Some(&value.unwrap_or_else(|| NSString::from_str(""))));
        }
    }
);

impl TextEditor {
    fn bar_item(&self, system_item: isize, action: Sel) -> Retained<AnyObject> {
        unsafe {
            msg_send![msg_send![class!(UIBarButtonItem), alloc], initWithBarButtonSystemItem: system_item, target: self, action: action]
        }
    }

    fn build(&self) {
        let view: Retained<AnyObject> = unsafe { msg_send![self, view] };
        let _: () =
            unsafe { msg_send![&*view, setBackgroundColor: &*color(sel!(systemBackgroundColor))] };
        let bar: Retained<AnyObject> = unsafe { msg_send![class!(UINavigationBar), new] };
        let title = NSString::from_str(&self.ivars().title.borrow());
        let item: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(UINavigationItem), alloc], initWithTitle: &*title]
        };
        let _: () = unsafe {
            msg_send![&*item, setLeftBarButtonItem: &*self.bar_item(CANCEL_ITEM, sel!(cancel))]
        };
        let _: () = unsafe {
            msg_send![&*item, setRightBarButtonItem: &*self.bar_item(SAVE_ITEM, sel!(save))]
        };
        let _: () = unsafe { msg_send![&*bar, setItems: &*NSArray::from_retained_slice(&[item])] };
        let text_view: Retained<AnyObject> = unsafe { msg_send![class!(UITextView), new] };
        let _: () = unsafe { msg_send![&*text_view, setDelegate: self] };
        let _: () = unsafe {
            msg_send![&*text_view, setText: &*NSString::from_str(&self.ivars().initial.borrow())]
        };
        let font: Retained<AnyObject> =
            unsafe { msg_send![class!(UIFont), preferredFontForTextStyle: UIFontTextStyleBody] };
        let _: () = unsafe { msg_send![&*text_view, setFont: &*font] };
        let _: () = unsafe {
            msg_send![&*text_view, setBackgroundColor: &*color(sel!(secondarySystemBackgroundColor))]
        };
        let layer: Retained<AnyObject> = unsafe { msg_send![&*text_view, layer] };
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: EDITOR_RADIUS] };
        let inset = UIEdgeInsets {
            top: 12.0,
            left: 10.0,
            bottom: 12.0,
            right: 10.0,
        };
        let _: () = unsafe { msg_send![&*text_view, setTextContainerInset: inset] };
        let _: () = unsafe { msg_send![&*view, addSubview: &*bar] };
        let _: () = unsafe { msg_send![&*view, addSubview: &*text_view] };
        without_autoresizing(&bar);
        without_autoresizing(&text_view);
        let safe: Retained<AnyObject> = unsafe { msg_send![&*view, safeAreaLayoutGuide] };
        activate(&[
            equal(
                &anchor(&bar, sel!(topAnchor)),
                &anchor(&safe, sel!(topAnchor)),
                0.0,
            ),
            equal(
                &anchor(&bar, sel!(leadingAnchor)),
                &anchor(&view, sel!(leadingAnchor)),
                0.0,
            ),
            equal(
                &anchor(&bar, sel!(trailingAnchor)),
                &anchor(&view, sel!(trailingAnchor)),
                0.0,
            ),
            equal(
                &anchor(&text_view, sel!(topAnchor)),
                &anchor(&bar, sel!(bottomAnchor)),
                EDITOR_GAP,
            ),
            equal(
                &anchor(&text_view, sel!(leadingAnchor)),
                &anchor(&safe, sel!(leadingAnchor)),
                EDITOR_MARGIN,
            ),
            equal(
                &anchor(&text_view, sel!(trailingAnchor)),
                &anchor(&safe, sel!(trailingAnchor)),
                -EDITOR_MARGIN,
            ),
            equal(
                &anchor(&text_view, sel!(bottomAnchor)),
                &anchor(&safe, sel!(bottomAnchor)),
                -EDITOR_MARGIN,
            ),
        ]);
        let _: () = unsafe { msg_send![self, setPreferredContentSize: EDITOR_SIZE] };
        self.ivars().text_view.replace(Some(text_view));
    }

    fn finish(&self, value: Option<&Retained<NSString>>) {
        if let Some(completion) = self.ivars().completion.take() {
            completion.call((text_pointer(value),));
        }
        let nothing: *const AnyObject = core::ptr::null();
        let _: () =
            unsafe { msg_send![self, dismissViewControllerAnimated: true, completion: nothing] };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralEditText(
    title: &NSString,
    value: &NSString,
    maximum_length: usize,
    completion: &DynBlock<dyn Fn(*mut NSString)>,
) {
    let title = title.to_string();
    let value = value.to_string();
    let completion = Sendable(completion.copy());
    DispatchQueue::main().exec_async(move || {
        let completion = completion.into_inner();
        let (Some(marker), Some(top)) = (MainThreadMarker::new(), top_controller()) else {
            completion.call((core::ptr::null_mut(),));
            return;
        };
        let state = EditorState {
            title: RefCell::new(title),
            initial: RefCell::new(value),
            maximum_length: Cell::new(maximum_length),
            text_view: RefCell::new(None),
            completion: RefCell::new(Some(completion)),
        };
        let editor: Retained<TextEditor> =
            unsafe { msg_send![super(TextEditor::alloc(marker).set_ivars(state)), init] };
        let _: () = unsafe { msg_send![&*editor, setModalPresentationStyle: PAGE_SHEET] };
        let nothing: *const AnyObject = core::ptr::null();
        let _: () = unsafe {
            msg_send![&*top, presentViewController: &*editor, animated: true, completion: nothing]
        };
    });
}
