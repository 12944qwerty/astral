use std::sync::OnceLock;

use objc2::ffi::{class_getInstanceMethod, method_setImplementation};
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSString;
use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime, WKWebViewConfiguration};

type WebViewInit = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    CGRect,
    *mut WKWebViewConfiguration,
) -> *mut AnyObject;

static ORIGINAL_INIT: OnceLock<WebViewInit> = OnceLock::new();

fn add_document_script(configuration: &WKWebViewConfiguration) {
    let source = astral_core::lua::host::web_scripts::running_document_script();
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };
    if source.is_empty() {
        return;
    }
    let script = unsafe {
        WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
            marker.alloc(),
            &NSString::from_str(&source),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
        )
    };
    unsafe { configuration.userContentController().addUserScript(&script) };
}

unsafe extern "C-unwind" fn init_with_scripts(
    view: *mut AnyObject,
    selector: Sel,
    frame: CGRect,
    configuration: *mut WKWebViewConfiguration,
) -> *mut AnyObject {
    if let Some(configuration) = unsafe { configuration.as_ref() } {
        add_document_script(configuration);
    }
    match ORIGINAL_INIT.get() {
        Some(original) => unsafe { original(view, selector, frame, configuration) },
        None => view,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallWebScripts() {
    let Some(web_view) = AnyClass::get(c"WKWebView") else {
        return;
    };
    let method = unsafe { class_getInstanceMethod(web_view, sel!(initWithFrame:configuration:)) };
    if method.is_null() {
        return;
    }
    let replacement: Imp = unsafe { core::mem::transmute::<WebViewInit, Imp>(init_with_scripts) };
    let original = unsafe { method_setImplementation(method.cast_mut(), replacement) };
    if let Some(original) = original {
        let _ = ORIGINAL_INIT.set(unsafe { core::mem::transmute::<Imp, WebViewInit>(original) });
    }
}
