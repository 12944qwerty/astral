use core::cell::{Cell, RefCell};
use std::path::PathBuf;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AllocAnyThread, DefinedClass, Message, class, define_class, msg_send};
use objc2_foundation::{NSString, NSURL};

use crate::phoenix::image::top_controller;
use crate::runtime::shared::Sendable;

const CREATE_COPY: isize = 2;
const FALLBACK_EXTENSION: &str = "png";

type Completion = RcBlock<dyn Fn(Bool)>;

#[derive(Default)]
struct Editing {
    file: RefCell<Option<Retained<NSURL>>>,
    completion: RefCell<Option<Completion>>,
    saving: Cell<bool>,
}

thread_local! {
    static EDITOR: RefCell<Option<Retained<MediaEditor>>> = const { RefCell::new(None) };
}

fn remove(url: &NSURL) {
    if let Some(path) = url.path() {
        let _ = std::fs::remove_file(path.to_string());
    }
}

fn finish(editor: &MediaEditor, saved: bool) {
    let completion = editor.ivars().completion.take();
    if let Some(file) = editor.ivars().file.borrow().as_deref() {
        remove(file);
    }
    EDITOR.with_borrow_mut(|current| {
        if current
            .as_deref()
            .is_some_and(|current| core::ptr::eq(current, editor))
        {
            *current = None;
        }
    });
    if let Some(completion) = completion {
        completion.call((Bool::new(saved),));
    }
}

fn save_to_photos(edited: Retained<NSURL>, editor: Retained<MediaEditor>) {
    let source = edited.clone();
    let change = RcBlock::new(move || {
        let _: Option<Retained<AnyObject>> = unsafe {
            msg_send![class!(PHAssetChangeRequest), creationRequestForAssetFromImageAtFileURL: &*source]
        };
    });
    let edited = Sendable((edited, editor));
    let done = RcBlock::new(move |success: Bool, _: *mut AnyObject| {
        let (edited, editor) = (edited.0.0.clone(), edited.0.1.clone());
        let finished = Sendable((edited, editor));
        DispatchQueue::main().exec_async(move || {
            let (edited, editor) = finished.into_inner();
            remove(&edited);
            finish(&editor, success.as_bool());
        });
    });
    let library: Retained<AnyObject> =
        unsafe { msg_send![class!(PHPhotoLibrary), sharedPhotoLibrary] };
    let _: () =
        unsafe { msg_send![&*library, performChanges: &*change, completionHandler: &*done] };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralMediaEditor"]
    #[ivars = Editing]
    struct MediaEditor;

    impl MediaEditor {
        #[unsafe(method(numberOfPreviewItemsInPreviewController:))]
        fn number_of_items(&self, _controller: &AnyObject) -> isize {
            1
        }

        #[unsafe(method_id(previewController:previewItemAtIndex:))]
        fn item(&self, _controller: &AnyObject, _index: isize) -> Option<Retained<NSURL>> {
            self.ivars().file.borrow().clone()
        }

        #[unsafe(method(previewController:editingModeForPreviewItem:))]
        fn editing_mode(&self, _controller: &AnyObject, _item: &AnyObject) -> isize {
            CREATE_COPY
        }

        #[unsafe(method(previewController:didSaveEditedCopyOfPreviewItem:atURL:))]
        fn did_save(&self, _controller: &AnyObject, _item: &AnyObject, edited: &NSURL) {
            self.ivars().saving.set(true);
            let editor = EDITOR.with_borrow(|current| {
                current.clone().filter(|current| core::ptr::eq(&**current, self))
            });
            if let Some(editor) = editor {
                save_to_photos(edited.retain(), editor);
            }
        }

        #[unsafe(method(previewControllerDidDismiss:))]
        fn did_dismiss(&self, _controller: &AnyObject) {
            if !self.ivars().saving.get() {
                finish(self, false);
            }
        }
    }
);

fn local_copy(downloaded: &NSURL, response: Option<&AnyObject>) -> Option<PathBuf> {
    let source = downloaded.path()?.to_string();
    let remote: Option<Retained<NSURL>> =
        response.and_then(|response| unsafe { msg_send![response, URL] });
    let extension = remote
        .and_then(|url| url.pathExtension())
        .map(|extension| extension.to_string())
        .filter(|extension| !extension.is_empty())
        .unwrap_or_else(|| FALLBACK_EXTENSION.to_owned());
    let identity: Retained<AnyObject> = unsafe { msg_send![class!(NSUUID), UUID] };
    let identifier: Retained<NSString> = unsafe { msg_send![&*identity, UUIDString] };
    let target = std::env::temp_dir().join(format!("astral-edit-{identifier}.{extension}"));
    std::fs::rename(&source, &target).ok().map(|()| target)
}

fn present(file: Option<PathBuf>, completion: Completion) {
    let presenter = top_controller();
    let busy = EDITOR.with_borrow(Option::is_some);
    let (Some(file), Some(presenter), false) = (file.clone(), presenter, busy) else {
        if let Some(file) = file {
            let _ = std::fs::remove_file(file);
        }
        completion.call((Bool::NO,));
        return;
    };
    let editing = Editing::default();
    editing
        .file
        .replace(Some(NSURL::fileURLWithPath(&NSString::from_str(
            &file.to_string_lossy(),
        ))));
    editing.completion.replace(Some(completion));
    let editor: Retained<MediaEditor> =
        unsafe { msg_send![super(MediaEditor::alloc().set_ivars(editing)), init] };
    EDITOR.with_borrow_mut(|current| *current = Some(editor.clone()));
    let preview: Retained<AnyObject> = unsafe { msg_send![class!(QLPreviewController), new] };
    let nothing: *mut AnyObject = core::ptr::null_mut();
    unsafe {
        let _: () = msg_send![&*preview, setDataSource: &*editor];
        let _: () = msg_send![&*preview, setDelegate: &*editor];
        let _: () = msg_send![&*presenter, presentViewController: &*preview, animated: true, completion: nothing];
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralEditMedia(url: &NSURL, completion: &DynBlock<dyn Fn(Bool)>) {
    let completion = Sendable(completion.copy());
    let handler = RcBlock::new(
        move |downloaded: *mut NSURL, response: *mut AnyObject, error: *mut AnyObject| {
            let file = if error.is_null() {
                unsafe { downloaded.as_ref() }
                    .and_then(|downloaded| local_copy(downloaded, unsafe { response.as_ref() }))
            } else {
                None
            };
            let completion = Sendable(completion.0.clone());
            DispatchQueue::main().exec_async(move || present(file, completion.into_inner()));
        },
    );
    let session: Retained<AnyObject> = unsafe { msg_send![class!(NSURLSession), sharedSession] };
    let task: Retained<AnyObject> =
        unsafe { msg_send![&*session, downloadTaskWithURL: url, completionHandler: &*handler] };
    let _: () = unsafe { msg_send![&*task, resume] };
}
