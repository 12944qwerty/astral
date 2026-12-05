use std::collections::HashMap;
use std::ffi::CStr;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

use block2::RcBlock;
use objc2::ffi::{class_addMethod, class_getInstanceMethod, method_setImplementation};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSArray, NSString, NSURL};

type OpenUrlHandler = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut AnyObject,
    *mut NSURL,
    *mut AnyObject,
) -> Bool;
type OpenContextsHandler =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);

unsafe extern "C" {
    static UISceneWillConnectNotification: &'static NSString;
    static UIApplicationDidFinishLaunchingNotification: &'static NSString;
}

static ORIGINALS: OnceLock<Mutex<HashMap<String, Option<Imp>>>> = OnceLock::new();

fn originals() -> &'static Mutex<HashMap<String, Option<Imp>>> {
    ORIGINALS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key(class: &AnyClass, selector: Sel) -> String {
    format!(
        "{} {}",
        class.name().to_string_lossy(),
        selector.name().to_string_lossy()
    )
}

fn opened_by_astral(url: Option<&NSURL>) -> bool {
    url.and_then(NSURL::absoluteString)
        .is_some_and(|link| astral_core::app::links::open(&link.to_string()))
}

fn original_for(object: &AnyObject, selector: Sel) -> Option<Imp> {
    let originals = originals().lock().ok()?;
    let mut class = Some(object.class());
    while let Some(current) = class {
        if let Some(original) = originals.get(&key(current, selector)) {
            return *original;
        }
        class = current.superclass();
    }
    None
}

unsafe extern "C-unwind" fn open_url(
    this: *mut AnyObject,
    selector: Sel,
    application: *mut AnyObject,
    url: *mut NSURL,
    options: *mut AnyObject,
) -> Bool {
    if opened_by_astral(unsafe { url.as_ref() }) {
        return Bool::YES;
    }
    let Some(original) =
        (unsafe { this.as_ref() }).and_then(|object| original_for(object, selector))
    else {
        return Bool::NO;
    };
    let original: OpenUrlHandler = unsafe { core::mem::transmute(original) };
    unsafe { original(this, selector, application, url, options) }
}

fn unopened(contexts: &AnyObject) -> Vec<Retained<AnyObject>> {
    let all: Retained<NSArray<AnyObject>> = unsafe { msg_send![contexts, allObjects] };
    all.iter()
        .filter(|context| {
            let url: Option<Retained<NSURL>> = unsafe { msg_send![&**context, URL] };
            !opened_by_astral(url.as_deref())
        })
        .collect()
}

unsafe extern "C-unwind" fn open_contexts(
    this: *mut AnyObject,
    selector: Sel,
    scene: *mut AnyObject,
    contexts: *mut AnyObject,
) {
    let Some(contexts) = (unsafe { contexts.as_ref() }) else {
        return;
    };
    let remaining = unopened(contexts);
    let Some(original) =
        (unsafe { this.as_ref() }).and_then(|object| original_for(object, selector))
    else {
        return;
    };
    if remaining.is_empty() {
        return;
    }
    let list = NSArray::from_retained_slice(&remaining);
    let set: Retained<AnyObject> = unsafe { msg_send![class!(NSSet), setWithArray: &*list] };
    let original: OpenContextsHandler = unsafe { core::mem::transmute(original) };
    unsafe { original(this, selector, scene, Retained::as_ptr(&set).cast_mut()) };
}

fn defines(class: &AnyClass, selector: Sel) -> bool {
    class
        .instance_methods()
        .iter()
        .any(|method| method.name() == selector)
}

fn definer(class: &'static AnyClass, selector: Sel) -> Option<&'static AnyClass> {
    let mut current = Some(class);
    while let Some(candidate) = current {
        if defines(candidate, selector) {
            return Some(candidate);
        }
        current = candidate.superclass();
    }
    None
}

fn route(class: &'static AnyClass, selector: Sel, replacement: Imp, types: &CStr) {
    let owner = definer(class, selector);
    let Ok(mut originals) = originals().lock() else {
        return;
    };
    let entry = key(owner.unwrap_or(class), selector);
    if originals.contains_key(&entry) {
        return;
    }
    let original = match owner {
        Some(owner) => unsafe {
            method_setImplementation(
                class_getInstanceMethod(owner, selector).cast_mut(),
                replacement,
            )
        },
        None => {
            unsafe {
                class_addMethod(
                    core::ptr::from_ref(class).cast_mut(),
                    selector,
                    replacement,
                    types.as_ptr(),
                )
            };
            None
        }
    };
    originals.insert(entry, original);
}

fn conforms(object: &AnyObject, protocol: &CStr) -> bool {
    AnyProtocol::get(protocol).is_some_and(|protocol| {
        let conforms: bool = unsafe { msg_send![object, conformsToProtocol: protocol] };
        conforms
    })
}

fn route_delegate(delegate: Option<Retained<AnyObject>>) {
    let Some(delegate) = delegate else {
        return;
    };
    let class = delegate.class();
    if conforms(&delegate, c"UISceneDelegate") {
        let replacement: OpenContextsHandler = open_contexts;
        route(
            class,
            sel!(scene:openURLContexts:),
            unsafe { core::mem::transmute::<OpenContextsHandler, Imp>(replacement) },
            c"v@:@@",
        );
    }
    if conforms(&delegate, c"UIApplicationDelegate") {
        let replacement: OpenUrlHandler = open_url;
        route(
            class,
            sel!(application:openURL:options:),
            unsafe { core::mem::transmute::<OpenUrlHandler, Imp>(replacement) },
            c"B@:@@@",
        );
    }
}

fn route_scene(scene: &AnyObject) {
    route_delegate(unsafe { msg_send![scene, delegate] });
}

fn route_launched() {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    route_delegate(unsafe { msg_send![&*application, delegate] });
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    scenes.iter().for_each(|scene| route_scene(&scene));
}

fn observe(name: &NSString, handler: &RcBlock<dyn Fn(NonNull<AnyObject>)>) {
    let center: Retained<AnyObject> =
        unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let _: Option<Retained<AnyObject>> = unsafe {
        msg_send![&*center, addObserverForName: name, object: nothing, queue: nothing, usingBlock: &**handler]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRouteIncomingLinks() {
    originals();
    observe(
        unsafe { UISceneWillConnectNotification },
        &RcBlock::new(|notification: NonNull<AnyObject>| {
            let scene: Option<Retained<AnyObject>> =
                unsafe { msg_send![notification.as_ref(), object] };
            if let Some(scene) = scene {
                route_scene(&scene);
            }
        }),
    );
    observe(
        unsafe { UIApplicationDidFinishLaunchingNotification },
        &RcBlock::new(|_: NonNull<AnyObject>| route_launched()),
    );
}
