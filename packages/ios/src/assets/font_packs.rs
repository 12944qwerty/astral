use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::sel;
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSString, NSURL};

use crate::runtime::bridging::text;
use crate::runtime::swizzle::{Kind, class, replace};

const PROCESS_SCOPE: u32 = 1;
const DISCORD_FONT_PREFIX: &str = "ggsans-";

type FontWithNameSize =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSString, CGFloat) -> *mut AnyObject;

static ORIGINAL: OnceLock<FontWithNameSize> = OnceLock::new();
static REGISTERED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontManagerRegisterFontsForURL(
        url: *const NSURL,
        scope: u32,
        error: *mut *mut AnyObject,
    ) -> bool;
}

fn register_once(file: &str) {
    let fresh = REGISTERED
        .lock()
        .map(|mut registered| {
            registered
                .get_or_insert_with(HashSet::new)
                .insert(file.to_owned())
        })
        .unwrap_or(false);
    if fresh {
        let url = NSURL::fileURLWithPath(&NSString::from_str(file));
        unsafe {
            CTFontManagerRegisterFontsForURL(&raw const *url, PROCESS_SCOPE, core::ptr::null_mut())
        };
    }
}

fn replacement_name(name: &str) -> Option<String> {
    if !name.starts_with(DISCORD_FONT_PREFIX) {
        return None;
    }
    let found = astral_core::app::fonts::replacement(name)?;
    if found.face.name.is_empty() {
        return None;
    }
    if !found.face.file.is_empty() {
        register_once(&found.face.file);
    }
    Some(found.face.name)
}

unsafe extern "C-unwind" fn font_with_name_size(
    font_class: *mut AnyObject,
    selector: Sel,
    name: *mut NSString,
    size: CGFloat,
) -> *mut AnyObject {
    let Some(original) = ORIGINAL.get() else {
        return core::ptr::null_mut();
    };
    let replacement = unsafe { name.as_ref() }.and_then(|name| replacement_name(&text(name)));
    if let Some(replacement) = replacement {
        let replaced = NSString::from_str(&replacement);
        let font = unsafe {
            original(
                font_class,
                selector,
                objc2::rc::Retained::as_ptr(&replaced).cast_mut(),
                size,
            )
        };
        if !font.is_null() {
            return font;
        }
    }
    unsafe { original(font_class, selector, name, size) }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallFontPacks() {
    let Some(font) = class(c"UIFont") else {
        return;
    };
    if ORIGINAL.get().is_some() {
        return;
    }
    let replacement = unsafe { core::mem::transmute::<FontWithNameSize, Imp>(font_with_name_size) };
    if let Some(original) =
        unsafe { replace(font, &Kind::Class, sel!(fontWithName:size:), replacement) }
    {
        let _ = ORIGINAL.set(unsafe { core::mem::transmute::<Imp, FontWithNameSize>(original) });
    }
}
