use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AllocAnyThread, Message, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSData, NSString, NSURL, NSUserDefaults};

use crate::phoenix::image::top_controller;

const BOOKMARK_KEY: &str = "astral.sync.folder";
const FILE_NAME: &str = "astral-sync.toml";
const UTF8: usize = 4;
const NO_OPTIONS: usize = 0;
const WRITING_FOR_REPLACING: usize = 8;

thread_local! {
    static PICKER: RefCell<Option<Retained<SyncPicker>>> = const { RefCell::new(None) };
}

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn bookmark_of(folder: &NSURL) -> Option<Retained<NSData>> {
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    unsafe {
        msg_send![folder, bookmarkDataWithOptions: NO_OPTIONS, includingResourceValuesForKeys: nothing, relativeToURL: nothing, error: failure]
    }
}

fn store_bookmark(bookmark: &NSData) {
    let _: () = unsafe {
        msg_send![&*defaults(), setObject: bookmark, forKey: &*NSString::from_str(BOOKMARK_KEY)]
    };
}

fn resolved_folder() -> Option<Retained<NSURL>> {
    let bookmark: Option<Retained<NSData>> =
        unsafe { msg_send![&*defaults(), dataForKey: &*NSString::from_str(BOOKMARK_KEY)] };
    let bookmark = bookmark?;
    let mut stale = Bool::NO;
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let folder: Option<Retained<NSURL>> = unsafe {
        msg_send![class!(NSURL), URLByResolvingBookmarkData: &*bookmark, options: NO_OPTIONS, relativeToURL: nothing, bookmarkDataIsStale: &mut stale, error: failure]
    };
    if let Some(folder) = folder.as_deref().filter(|_| stale.as_bool())
        && let Some(fresh) = bookmark_of(folder)
    {
        store_bookmark(&fresh);
    }
    folder
}

fn with_folder<T>(work: impl FnOnce(&NSURL) -> Option<T>) -> Option<T> {
    let folder = resolved_folder()?;
    let scoped: bool = unsafe { msg_send![&*folder, startAccessingSecurityScopedResource] };
    let file = folder.URLByAppendingPathComponent(&NSString::from_str(FILE_NAME));
    let result = file.and_then(|file| work(&file));
    if scoped {
        let _: () = unsafe { msg_send![&*folder, stopAccessingSecurityScopedResource] };
    }
    result
}

fn forget_picker() {
    PICKER.with_borrow_mut(|picker| picker.take());
}

fn remember_choice(folder: &NSURL) {
    let scoped: bool = unsafe { msg_send![folder, startAccessingSecurityScopedResource] };
    let bookmark = bookmark_of(folder);
    if scoped {
        let _: () = unsafe { msg_send![folder, stopAccessingSecurityScopedResource] };
    }
    forget_picker();
    let Some(bookmark) = bookmark else {
        return;
    };
    store_bookmark(&bookmark);
    astral_core::app::sync::chosen();
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralSyncPicker"]
    struct SyncPicker;

    impl SyncPicker {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _controller: &AnyObject, urls: &NSArray<NSURL>) {
            match urls.firstObject() {
                Some(folder) => remember_choice(&folder),
                None => forget_picker(),
            }
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn was_cancelled(&self, _controller: &AnyObject) {
            forget_picker();
        }
    }
);

#[unsafe(no_mangle)]
pub extern "C" fn AstralSyncFolderName() -> *mut NSString {
    resolved_folder()
        .and_then(|folder| folder.lastPathComponent())
        .map_or(core::ptr::null_mut(), Retained::autorelease_return)
}

fn present_picker() {
    let (Some(kind), Some(top)) = (AnyClass::get(c"UTType"), top_controller()) else {
        return;
    };
    let folder_type: Option<Retained<AnyObject>> =
        unsafe { msg_send![kind, typeWithIdentifier: &*NSString::from_str("public.folder")] };
    let Some(folder_type) = folder_type else {
        return;
    };
    let types = NSArray::from_retained_slice(&[folder_type]);
    let picker: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(UIDocumentPickerViewController), alloc], initForOpeningContentTypes: &*types]
    };
    let delegate: Retained<SyncPicker> = unsafe { msg_send![SyncPicker::alloc(), init] };
    let _: () = unsafe { msg_send![&*picker, setDelegate: &*delegate] };
    PICKER.with_borrow_mut(|stored| *stored = Some(delegate));
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let _: () = unsafe {
        msg_send![&*top, presentViewController: &*picker, animated: true, completion: nothing]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralChooseSyncFolder() {
    DispatchQueue::main().exec_async(present_picker);
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralForgetSyncFolder() {
    let _: () =
        unsafe { msg_send![&*defaults(), removeObjectForKey: &*NSString::from_str(BOOKMARK_KEY)] };
}

fn coordinator() -> Retained<AnyObject> {
    let nothing: *mut AnyObject = core::ptr::null_mut();
    unsafe {
        msg_send![msg_send![class!(NSFileCoordinator), alloc], initWithFilePresenter: nothing]
    }
}

fn read_coordinated(file: &NSURL) -> Option<Retained<NSString>> {
    let text = std::rc::Rc::new(RefCell::new(None));
    let sink = text.clone();
    let accessor = RcBlock::new(move |url: NonNull<NSURL>| {
        let failure: *mut *mut AnyObject = core::ptr::null_mut();
        let contents: Option<Retained<NSString>> = unsafe {
            msg_send![msg_send![class!(NSString), alloc], initWithContentsOfURL: url.as_ref(), encoding: UTF8, error: failure]
        };
        sink.replace(contents);
    });
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let _: () = unsafe {
        msg_send![&*coordinator(), coordinateReadingItemAtURL: file, options: NO_OPTIONS, error: failure, byAccessor: &*accessor]
    };
    text.take()
}

fn write_coordinated(file: &NSURL, contents: &NSString) -> bool {
    let done = std::rc::Rc::new(core::cell::Cell::new(false));
    let sink = done.clone();
    let contents = contents.retain();
    let accessor = RcBlock::new(move |url: NonNull<NSURL>| {
        let failure: *mut *mut AnyObject = core::ptr::null_mut();
        let written: Bool = unsafe {
            msg_send![&*contents, writeToURL: url.as_ref(), atomically: true, encoding: UTF8, error: failure]
        };
        sink.set(written.as_bool());
    });
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let _: () = unsafe {
        msg_send![&*coordinator(), coordinateWritingItemAtURL: file, options: WRITING_FOR_REPLACING, error: failure, byAccessor: &*accessor]
    };
    done.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralReadSyncFile() -> *mut NSString {
    with_folder(read_coordinated).map_or(core::ptr::null_mut(), Retained::autorelease_return)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralWriteSyncFile(contents: &NSString) -> Bool {
    Bool::new(with_folder(|file| Some(write_coordinated(file, contents))).unwrap_or(false))
}
