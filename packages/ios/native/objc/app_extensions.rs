use core::cell::Cell;
use std::path::Path;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSString};
use serde_json::Value;

use super::shared::Sendable;

const MANIFEST: &str = "AstralExtensions.json";
const SCHEME: &str = "astral";
const DEFAULT_EXTENSIONS: [&str; 2] = ["OpenInAstral.appex", "Share.appex"];
const TITLE: &str = "Your installer removed some features";

unsafe extern "C" {
    static NSFileSystemFileNumber: &'static NSString;
    static NSFileCreationDate: &'static NSString;
    fn AstralShowAlertWithPresentation(
        title: &NSString,
        message: &NSString,
        completion: Option<&DynBlock<dyn Fn(Bool)>>,
    );
}

thread_local! {
    static PRESENTING: Cell<bool> = const { Cell::new(false) };
}

fn unreadable() -> Vec<String> {
    vec![MANIFEST.to_owned()]
}

fn validated(extensions: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for item in extensions {
        let Some(name) = item.as_str() else {
            return unreadable();
        };
        if !name.ends_with(".appex")
            || name.contains('/')
            || names.iter().any(|known| known == name)
        {
            return unreadable();
        }
        names.push(name.to_owned());
    }
    names
}

fn from_manifest(path: &str) -> Vec<String> {
    let parsed: Option<Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    match parsed
        .as_ref()
        .and_then(|manifest| manifest.get("extensions"))
        .and_then(Value::as_array)
    {
        Some(extensions) => validated(extensions),
        None => unreadable(),
    }
}

fn info_value(key: &str) -> Option<Retained<AnyObject>> {
    let info: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*NSBundle::mainBundle(), infoDictionary] };
    info.and_then(|info| unsafe { msg_send![&*info, objectForKey: &*NSString::from_str(key)] })
}

fn registers_astral_scheme() -> bool {
    let Some(types) = info_value("CFBundleURLTypes") else {
        return false;
    };
    let Ok(types) = types.downcast::<NSArray>() else {
        return false;
    };
    let scheme = NSString::from_str(SCHEME);
    types.iter().any(|entry| {
        let schemes: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*entry, objectForKey: &*NSString::from_str("CFBundleURLSchemes")] };
        schemes.is_some_and(|schemes| unsafe { msg_send![&*schemes, containsObject: &*scheme] })
    })
}

fn expected_extensions() -> Vec<String> {
    let manifest: Option<Retained<NSString>> = unsafe {
        msg_send![&*NSBundle::mainBundle(), pathForResource: &*NSString::from_str("AstralExtensions"), ofType: &*NSString::from_str("json")]
    };
    if let Some(manifest) = manifest {
        return from_manifest(&manifest.to_string());
    }
    if registers_astral_scheme() {
        return DEFAULT_EXTENSIONS
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
    }
    Vec::new()
}

fn missing_extensions() -> Vec<String> {
    let expected = expected_extensions();
    if expected.is_empty() {
        return expected;
    }
    let plugins: Option<Retained<NSString>> =
        unsafe { msg_send![&*NSBundle::mainBundle(), builtInPlugInsPath] };
    let plugins = plugins.map(|path| path.to_string());
    expected
        .into_iter()
        .filter(|extension| {
            plugins
                .as_ref()
                .is_none_or(|plugins| !Path::new(plugins).join(extension).exists())
        })
        .collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralMissingAppExtensions() -> *mut NSArray<NSString> {
    let names: Vec<Retained<NSString>> = missing_extensions()
        .iter()
        .map(|name| NSString::from_str(name))
        .collect();
    Retained::autorelease_return(NSArray::from_retained_slice(&names))
}

fn install_identity(bundle: &NSBundle) -> Retained<AnyObject> {
    let bundle_path = bundle.bundlePath();
    let executable = bundle
        .executablePath()
        .unwrap_or_else(|| bundle_path.clone());
    let manager: Retained<AnyObject> = unsafe { msg_send![class!(NSFileManager), defaultManager] };
    let failure: *mut *mut AnyObject = core::ptr::null_mut();
    let file: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*manager, attributesOfItemAtPath: &*executable, error: failure] };
    let attribute = |key: &NSString| -> Option<Retained<AnyObject>> {
        file.as_deref()
            .and_then(|file| unsafe { msg_send![file, objectForKey: key] })
    };
    let build =
        info_value("CFBundleVersion").unwrap_or_else(|| NSString::new().into_super().into());
    let inode = attribute(unsafe { NSFileSystemFileNumber })
        .unwrap_or_else(|| unsafe { msg_send![class!(NSNumber), numberWithInt: 0i32] });
    let created = attribute(unsafe { NSFileCreationDate }).unwrap_or_else(|| unsafe {
        msg_send![class!(NSDate), dateWithTimeIntervalSince1970: 0.0f64]
    });
    let identity: Retained<AnyObject> =
        unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    for (key, value) in [
        (
            "path",
            Retained::into_super(Retained::into_super(bundle_path)),
        ),
        ("build", build),
        ("inode", inode),
        ("created", created),
    ] {
        let _: () =
            unsafe { msg_send![&*identity, setObject: &*value, forKey: &*NSString::from_str(key)] };
    }
    identity
}

fn missing_message(missing: &[String]) -> String {
    if missing.iter().any(|name| name == MANIFEST) {
        return "This installation has an unreadable app extension list. Reinstall the IPA with extensions enabled.".to_owned();
    }
    let names: Vec<&str> = missing
        .iter()
        .map(|name| name.trim_end_matches(".appex"))
        .collect();
    format!(
        "This installation is missing the following app extensions.\n\n{}\n\nTo restore them, reinstall the IPA with extensions enabled.",
        names.join("\n")
    )
}

fn present(key: Retained<NSString>, install: Retained<AnyObject>, missing: &[String]) {
    let defaults: Retained<AnyObject> =
        unsafe { msg_send![class!(NSUserDefaults), standardUserDefaults] };
    let stored: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*defaults, dictionaryForKey: &*key] };
    let seen =
        stored.is_some_and(|stored| unsafe { msg_send![&*stored, isEqualToDictionary: &*install] });
    if PRESENTING.get() || seen {
        return;
    }
    PRESENTING.set(true);
    let done = RcBlock::new(move |shown: Bool| {
        if shown.as_bool() {
            let _: () = unsafe { msg_send![&*defaults, setObject: &*install, forKey: &*key] };
        }
        PRESENTING.set(false);
    });
    let title = NSString::from_str(TITLE);
    let message = NSString::from_str(&missing_message(missing));
    unsafe { AstralShowAlertWithPresentation(&title, &message, Some(&done)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralReportMissingAppExtensions() {
    let missing = missing_extensions();
    if missing.is_empty() {
        return;
    }
    let bundle = NSBundle::mainBundle();
    let identifier = bundle
        .bundleIdentifier()
        .map_or_else(|| "unknown".to_owned(), |identifier| identifier.to_string());
    let key = NSString::from_str(&format!("app.astral.missing-extensions.{identifier}"));
    let pending = Sendable((key, install_identity(&bundle), missing));
    DispatchQueue::main().exec_async(move || {
        let (key, install, missing) = pending.into_inner();
        present(key, install, &missing);
    });
}
