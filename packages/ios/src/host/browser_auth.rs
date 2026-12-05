use core::cell::{Cell, RefCell};
use std::collections::HashMap;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, class, define_class, msg_send, sel,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_ui_kit::{UIResponder, UIViewController};
use serde_json::{Value, json};

use crate::phoenix::image::window as phoenix_window;
use crate::runtime::shared::Sendable;

const CANCELLED: &str = "cancelled";
const UNAVAILABLE: &str = "unavailable";
const TITLE: &str = "Authorize";
const CANCEL_ITEM: isize = 1;
const PAGE_SHEET: isize = 1;
const POLICY_CANCEL: isize = 0;
const POLICY_ALLOW: isize = 1;

type Completion = RcBlock<dyn Fn(u64, *mut NSString, *mut NSString, *mut NSString)>;

#[derive(Default)]
struct WebAuthState {
    request: Cell<u64>,
    web_view: RefCell<Option<Retained<AnyObject>>>,
    completion: RefCell<Option<Completion>>,
    completed: Cell<bool>,
}

thread_local! {
    static WEB_AUTHS: RefCell<HashMap<u64, Retained<WebAuthController>>> = RefCell::new(HashMap::new());
}

fn optional_text(value: Option<&str>) -> Option<Retained<NSString>> {
    value.map(NSString::from_str)
}

fn pointer(value: Option<&Retained<NSString>>) -> *mut NSString {
    value.map_or(core::ptr::null_mut(), |value| {
        Retained::as_ptr(value).cast_mut()
    })
}

fn cookies_json(cookies: &NSArray<AnyObject>) -> String {
    let field = |cookie: &AnyObject, name: &str| -> String {
        let value: Option<Retained<NSString>> = match name {
            "name" => unsafe { msg_send![cookie, name] },
            "value" => unsafe { msg_send![cookie, value] },
            "domain" => unsafe { msg_send![cookie, domain] },
            _ => unsafe { msg_send![cookie, path] },
        };
        value.map(|value| value.to_string()).unwrap_or_default()
    };
    let plain: Vec<Value> = cookies
        .iter()
        .map(|cookie| {
            json!({
                "name": field(&cookie, "name"),
                "value": field(&cookie, "value"),
                "domain": field(&cookie, "domain"),
                "path": field(&cookie, "path"),
            })
        })
        .collect();
    Value::Array(plain).to_string()
}

fn cookie_store(web_view: &AnyObject) -> Retained<AnyObject> {
    let configuration: Retained<AnyObject> = unsafe { msg_send![web_view, configuration] };
    let store: Retained<AnyObject> = unsafe { msg_send![&*configuration, websiteDataStore] };
    unsafe { msg_send![&*store, httpCookieStore] }
}

fn with_all_cookies(web_view: &AnyObject, then: impl Fn(String) + 'static) {
    let handler = RcBlock::new(move |cookies: core::ptr::NonNull<NSArray<AnyObject>>| {
        then(cookies_json(unsafe { cookies.as_ref() }))
    });
    let _: () = unsafe { msg_send![&*cookie_store(web_view), getAllCookies: &*handler] };
}

fn anchor(view: &AnyObject, name: objc2::runtime::Sel) -> Retained<AnyObject> {
    unsafe { msg_send![view, performSelector: name] }
}

fn pin_to_safe_area(web_view: &AnyObject, view: &AnyObject) {
    let guide: Retained<AnyObject> = unsafe { msg_send![view, safeAreaLayoutGuide] };
    let constraints: [Retained<AnyObject>; 4] = unsafe {
        [
            msg_send![&*anchor(web_view, sel!(topAnchor)), constraintEqualToAnchor: &*anchor(&guide, sel!(topAnchor))],
            msg_send![&*anchor(web_view, sel!(bottomAnchor)), constraintEqualToAnchor: &*anchor(&guide, sel!(bottomAnchor))],
            msg_send![&*anchor(web_view, sel!(leadingAnchor)), constraintEqualToAnchor: &*anchor(view, sel!(leadingAnchor))],
            msg_send![&*anchor(web_view, sel!(trailingAnchor)), constraintEqualToAnchor: &*anchor(view, sel!(trailingAnchor))],
        ]
    };
    let list = NSArray::from_retained_slice(&constraints);
    let _: () = unsafe { msg_send![class!(NSLayoutConstraint), activateConstraints: &*list] };
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "AstralWebAuthController"]
    #[thread_kind = MainThreadOnly]
    #[ivars = WebAuthState]
    struct WebAuthController;

    impl WebAuthController {
        #[unsafe(method(viewDidLoad))]
        fn view_did_load(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            self.build_view();
        }

        #[unsafe(method(viewDidAppear:))]
        fn view_did_appear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            let navigation: Option<Retained<AnyObject>> = unsafe { msg_send![self, navigationController] };
            if let Some(navigation) = navigation {
                let presentation: Option<Retained<AnyObject>> = unsafe { msg_send![&*navigation, presentationController] };
                if let Some(presentation) = presentation {
                    let _: () = unsafe { msg_send![&*presentation, setDelegate: self] };
                }
            }
        }

        #[unsafe(method(cancel))]
        fn cancel(&self) {
            self.cancel_auth();
        }

        #[unsafe(method(presentationControllerDidDismiss:))]
        fn presentation_did_dismiss(&self, _presentation: &AnyObject) {
            self.finish(None, None, Some(CANCELLED), false);
        }

        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(&self, _web_view: &AnyObject, action: &AnyObject, decision: &DynBlock<dyn Fn(isize)>) {
            let request: Retained<AnyObject> = unsafe { msg_send![action, request] };
            let url: Option<Retained<NSURL>> = unsafe { msg_send![&*request, URL] };
            let frame: Option<Retained<AnyObject>> = unsafe { msg_send![action, targetFrame] };
            let main_frame = frame.is_some_and(|frame| unsafe { msg_send![&*frame, isMainFrame] });
            let callback = url.filter(|url| {
                main_frame
                    && url.absoluteString().is_some_and(|link| astral_core::app::web_auth::is_callback(self.ivars().request.get(), &link.to_string()))
            });
            match callback {
                Some(url) => {
                    decision.call((POLICY_CANCEL,));
                    self.complete_callback(&url);
                }
                None => decision.call((POLICY_ALLOW,)),
            }
        }
    }
);

impl WebAuthController {
    fn create(request: u64, completion: Completion, marker: MainThreadMarker) -> Retained<Self> {
        let state = WebAuthState::default();
        state.request.set(request);
        state.completion.replace(Some(completion));
        let allocated = Self::alloc(marker).set_ivars(state);
        unsafe { msg_send![super(allocated), init] }
    }

    fn build_view(&self) {
        let view: Retained<AnyObject> = unsafe { msg_send![self, view] };
        let background: Retained<AnyObject> =
            unsafe { msg_send![class!(UIColor), systemBackgroundColor] };
        let _: () = unsafe { msg_send![&*view, setBackgroundColor: &*background] };
        let _: () = unsafe { msg_send![self, setTitle: &*NSString::from_str(TITLE)] };
        let cancel: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(UIBarButtonItem), alloc], initWithBarButtonSystemItem: CANCEL_ITEM, target: self, action: sel!(cancel)]
        };
        let item: Retained<AnyObject> = unsafe { msg_send![self, navigationItem] };
        let _: () = unsafe { msg_send![&*item, setLeftBarButtonItem: &*cancel] };
        let configuration: Retained<AnyObject> =
            unsafe { msg_send![class!(WKWebViewConfiguration), new] };
        let store: Retained<AnyObject> =
            unsafe { msg_send![class!(WKWebsiteDataStore), defaultDataStore] };
        let _: () = unsafe { msg_send![&*configuration, setWebsiteDataStore: &*store] };
        let web_view: Retained<AnyObject> = unsafe {
            msg_send![msg_send![class!(WKWebView), alloc], initWithFrame: CGRect::default(), configuration: &*configuration]
        };
        unsafe {
            let _: () = msg_send![&*web_view, setNavigationDelegate: self];
            let _: () = msg_send![&*web_view, setTranslatesAutoresizingMaskIntoConstraints: false];
            let _: () = msg_send![&*view, addSubview: &*web_view];
        }
        pin_to_safe_area(&web_view, &view);
        self.ivars().web_view.replace(Some(web_view));
    }

    fn cancel_auth(&self) {
        self.finish(None, None, Some(CANCELLED), true);
    }

    fn web_view(&self) -> Option<Retained<AnyObject>> {
        self.ivars().web_view.borrow().clone()
    }

    fn finish(&self, url: Option<&str>, cookies: Option<&str>, error: Option<&str>, dismiss: bool) {
        let state = self.ivars();
        if state.completed.replace(true) {
            return;
        }
        if let Some(web_view) = self.web_view() {
            let _: () = unsafe { msg_send![&*web_view, stopLoading] };
        }
        let request = state.request.get();
        let completion = state.completion.take();
        WEB_AUTHS.with_borrow_mut(|auths| auths.remove(&request));
        let (url, cookies, error) = (
            optional_text(url),
            optional_text(cookies),
            optional_text(error),
        );
        let deliver = RcBlock::new(move || {
            if let Some(completion) = &completion {
                completion.call((
                    request,
                    pointer(url.as_ref()),
                    pointer(cookies.as_ref()),
                    pointer(error.as_ref()),
                ));
            }
        });
        let navigation: Option<Retained<AnyObject>> =
            unsafe { msg_send![self, navigationController] };
        let presenting =
            navigation
                .as_ref()
                .and_then(|navigation| -> Option<Retained<AnyObject>> {
                    unsafe { msg_send![&**navigation, presentingViewController] }
                });
        match (dismiss, navigation, presenting) {
            (true, Some(navigation), Some(_)) => {
                let _: () = unsafe {
                    msg_send![&*navigation, dismissViewControllerAnimated: true, completion: &*deliver]
                };
            }
            _ => deliver.call(()),
        }
    }

    fn complete_callback(&self, url: &NSURL) {
        let Some(web_view) = self.web_view() else {
            return;
        };
        let request = self.ivars().request.get();
        let link = url
            .absoluteString()
            .map(|link| link.to_string())
            .unwrap_or_default();
        let controller = Sendable(self.retain());
        with_all_cookies(&web_view, move |cookies| {
            use astral_core::app::web_auth::{cookie_header, new_cookies};
            let values = new_cookies(request, &cookie_header(&cookies, &link));
            let link = link.clone();
            let controller = Sendable(controller.0.clone());
            DispatchQueue::main().exec_async(move || {
                controller
                    .into_inner()
                    .finish(Some(&link), Some(&values), None, true)
            });
        });
    }
}

fn top_controller() -> Option<Retained<AnyObject>> {
    let mut controller: Retained<AnyObject> =
        unsafe { msg_send![&*phoenix_window()?, rootViewController] };
    loop {
        let presented: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*controller, presentedViewController] };
        match presented {
            Some(presented) => controller = presented,
            None => return Some(controller),
        }
    }
}

fn present(
    navigation: &Retained<AnyObject>,
    controller: &Retained<WebAuthController>,
    url: String,
) {
    if controller.ivars().completed.get() {
        return;
    }
    let Some(presenter) = top_controller() else {
        controller.finish(None, None, Some(UNAVAILABLE), false);
        return;
    };
    let shown = navigation.clone();
    let delegate = controller.clone();
    let loaded = RcBlock::new(move || {
        let presentation: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*shown, presentationController] };
        if let Some(presentation) = presentation {
            let _: () = unsafe { msg_send![&*presentation, setDelegate: &*delegate] };
        }
        let target = NSURL::URLWithString(&NSString::from_str(&url));
        if let (Some(web_view), Some(target)) = (delegate.web_view(), target) {
            let load: Retained<AnyObject> =
                unsafe { msg_send![class!(NSURLRequest), requestWithURL: &*target] };
            let _: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*web_view, loadRequest: &*load] };
        }
    });
    let _: () = unsafe {
        msg_send![&*presenter, presentViewController: &**navigation, animated: true, completion: &*loaded]
    };
}

fn open(
    request: u64,
    url: String,
    callback: String,
    completion: Completion,
    marker: MainThreadMarker,
) {
    if top_controller().is_none() {
        let error = NSString::from_str(UNAVAILABLE);
        completion.call((
            request,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            Retained::as_ptr(&error).cast_mut(),
        ));
        return;
    }
    let controller = WebAuthController::create(request, completion, marker);
    let _: () = unsafe { msg_send![&*controller, loadViewIfNeeded] };
    let navigation: Retained<AnyObject> = unsafe {
        msg_send![msg_send![class!(UINavigationController), alloc], initWithRootViewController: &*controller]
    };
    let _: () = unsafe { msg_send![&*navigation, setModalPresentationStyle: PAGE_SHEET] };
    WEB_AUTHS.with_borrow_mut(|auths| auths.insert(request, controller.clone()));
    let Some(web_view) = controller.web_view() else {
        return;
    };
    let pending = Sendable((navigation, controller));
    with_all_cookies(&web_view, move |cookies| {
        use astral_core::app::web_auth::{cookie_header, note_initial_cookies};
        note_initial_cookies(request, &cookie_header(&cookies, &callback));
        let (navigation, controller) = (pending.0.0.clone(), pending.0.1.clone());
        let ready = Sendable((navigation, controller, url.clone()));
        DispatchQueue::main().exec_async(move || {
            let (navigation, controller, url) = ready.into_inner();
            present(&navigation, &controller, url);
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralOpenPluginWebAuth(
    request: u64,
    url: &NSString,
    callback: &NSString,
    completion: &DynBlock<dyn Fn(u64, *mut NSString, *mut NSString, *mut NSString)>,
) -> bool {
    let pending = Sendable((url.to_string(), callback.to_string(), completion.copy()));
    DispatchQueue::main().exec_async(move || {
        let (url, callback, completion) = pending.into_inner();
        if let Some(marker) = MainThreadMarker::new() {
            open(request, url, callback, completion, marker);
        }
    });
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralCancelPluginWebAuth(request: u64) {
    DispatchQueue::main().exec_async(move || {
        let controller = WEB_AUTHS.with_borrow(|auths| auths.get(&request).cloned());
        if let Some(controller) = controller {
            controller.cancel_auth();
        }
    });
}
