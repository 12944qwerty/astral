use core::time::Duration;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, OnceLock};
use std::time::Instant;

use block2::{DynBlock, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString, NSURL};

use crate::runtime::shared::Shared;
use crate::runtime::swizzle::{Kind, replace};

const OFFER_LIFETIME: Duration = Duration::from_secs(20);
const ANSWER_DELAY: Duration = Duration::from_millis(200);
const OFFER_DIRECTORY: &str = "astral-offer";

type Present =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool, *mut DynBlock<dyn Fn()>);

unsafe extern "C" {
    static UIImagePickerControllerMediaType: &'static NSString;
    static UIImagePickerControllerImageURL: &'static NSString;
    static UIImagePickerControllerOriginalImage: &'static NSString;
    static UIImagePickerControllerEditedImage: &'static NSString;
}

static OFFER: Mutex<Option<(PathBuf, Instant)>> = Mutex::new(None);
static ORIGINAL_PRESENT: OnceLock<Present> = OnceLock::new();

fn take_offer() -> Option<PathBuf> {
    let (path, until) = OFFER.lock().ok()?.take()?;
    (Instant::now() < until).then_some(path)
}

fn is_kind(object: &AnyObject, name: &core::ffi::CStr) -> bool {
    AnyClass::get(name).is_some_and(|class| {
        let matches: bool = unsafe { msg_send![object, isKindOfClass: class] };
        matches
    })
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn answer_image_picker(picker: &AnyObject, file: &Path) -> bool {
    let image: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(UIImage), imageWithContentsOfFile: &*NSString::from_str(&file.to_string_lossy())]
    };
    let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![picker, delegate] };
    let selector = sel!(imagePickerController:didFinishPickingMediaWithInfo:);
    let (Some(image), Some(delegate)) = (image, delegate) else {
        return false;
    };
    let responds: bool = unsafe { msg_send![&*delegate, respondsToSelector: selector] };
    if !responds {
        return false;
    }
    let url: Retained<AnyObject> = file_url(file).into_super().into();
    let media: Retained<AnyObject> = NSString::from_str("public.image").into_super().into();
    let keys = unsafe {
        [
            UIImagePickerControllerMediaType,
            UIImagePickerControllerImageURL,
            UIImagePickerControllerOriginalImage,
            UIImagePickerControllerEditedImage,
        ]
    };
    let values = [media, url, image.clone(), image];
    let info = NSDictionary::from_retained_objects(&keys, &values);
    let _: () = unsafe {
        msg_send![&*delegate, imagePickerController: picker, didFinishPickingMediaWithInfo: &*info]
    };
    true
}

fn answer_photo_picker(picker: &AnyObject, file: &Path) -> bool {
    let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![picker, delegate] };
    let Some(delegate) = delegate else {
        return false;
    };
    let result_class = class!(PHPickerResult);
    let make = sel!(_initWithItemProvider:itemIdentifier:);
    let responds: bool = unsafe { msg_send![result_class, instancesRespondToSelector: make] };
    if !responds {
        return false;
    }
    let provider: Option<Retained<AnyObject>> = unsafe {
        msg_send![msg_send![class!(NSItemProvider), alloc], initWithContentsOfURL: &*file_url(file)]
    };
    let Some(provider) = provider else {
        return false;
    };
    let stem = file
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let _: () = unsafe { msg_send![&*provider, setSuggestedName: &*NSString::from_str(&stem)] };
    let identity: Retained<AnyObject> = unsafe { msg_send![class!(NSUUID), UUID] };
    let identifier: Retained<NSString> = unsafe { msg_send![&*identity, UUIDString] };
    let result: Option<Retained<AnyObject>> = unsafe {
        msg_send![msg_send![result_class, alloc], _initWithItemProvider: &*provider, itemIdentifier: &*identifier]
    };
    let Some(result) = result else {
        return false;
    };
    let results = NSArray::from_retained_slice(&[result]);
    let _: () = unsafe { msg_send![&*delegate, picker: picker, didFinishPicking: &*results] };
    true
}

fn set_alpha(controller: &AnyObject, alpha: CGFloat) {
    let view: Retained<AnyObject> = unsafe { msg_send![controller, view] };
    let _: () = unsafe { msg_send![&*view, setAlpha: alpha] };
}

fn answer(presented: &AnyObject, offered: &Path) {
    let answered = if is_kind(presented, c"UIImagePickerController") {
        answer_image_picker(presented, offered)
    } else {
        answer_photo_picker(presented, offered)
    };
    if !answered {
        set_alpha(presented, 1.0);
    }
}

fn is_picker(presented: &AnyObject) -> bool {
    is_kind(presented, c"UIImagePickerController") || is_kind(presented, c"PHPickerViewController")
}

unsafe extern "C-unwind" fn present(
    this: *mut AnyObject,
    selector: Sel,
    presented: *mut AnyObject,
    animated: Bool,
    completion: *mut DynBlock<dyn Fn()>,
) {
    let Some(original) = ORIGINAL_PRESENT.get() else {
        return;
    };
    let offered = unsafe { presented.as_ref() }
        .filter(|presented| is_picker(presented))
        .and_then(|_| take_offer());
    let (Some(offered), Some(controller)) = (offered, unsafe { Retained::retain(presented) })
    else {
        unsafe { original(this, selector, presented, animated, completion) };
        return;
    };
    set_alpha(&controller, 0.0);
    let caller = unsafe { completion.as_ref() }.map(DynBlock::copy);
    let controller = Shared(controller);
    let finished = RcBlock::new(move || {
        if let Some(caller) = &caller {
            caller.call(());
        }
        let controller = Shared(controller.0.clone());
        let offered = offered.clone();
        let later = DispatchTime::try_from(ANSWER_DELAY).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(later, move || answer(controller.get(), &offered));
    });
    unsafe {
        original(
            this,
            selector,
            presented,
            Bool::NO,
            RcBlock::as_ptr(&finished),
        )
    };
}

fn install_present_hook() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let replacement: Present = present;
        let replacement: Imp = unsafe { core::mem::transmute::<Present, Imp>(replacement) };
        let selector = sel!(presentViewController:animated:completion:);
        if let Some(original) = unsafe {
            replace(
                class!(UIViewController),
                &Kind::Instance,
                selector,
                replacement,
            )
        } {
            let _ = ORIGINAL_PRESENT.set(unsafe { core::mem::transmute::<Imp, Present>(original) });
        }
    });
}

fn write_offer(data: &NSData, name: &str) -> Option<PathBuf> {
    let directory = std::env::temp_dir().join(OFFER_DIRECTORY);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).ok()?;
    let file = directory.join(name);
    std::fs::write(&file, data.to_vec()).ok()?;
    Some(file)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralOfferPick(data: &NSData, name: &NSString) -> Bool {
    let Some(file) = write_offer(data, &name.to_string()) else {
        return Bool::NO;
    };
    install_present_hook();
    if let Ok(mut offer) = OFFER.lock() {
        *offer = Some((file, Instant::now() + OFFER_LIFETIME));
    }
    Bool::YES
}
