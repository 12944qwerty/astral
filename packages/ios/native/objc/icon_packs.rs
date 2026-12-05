use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSCache, NSData, NSString};
use objc2_ui_kit::{UIImage, UIImageRenderingMode};

use super::bridging::{returned, text};

struct IconCache(Retained<NSCache<NSString, UIImage>>);

unsafe impl Send for IconCache {}
unsafe impl Sync for IconCache {}

fn icons() -> &'static NSCache<NSString, UIImage> {
    static ICONS: OnceLock<IconCache> = OnceLock::new();
    &ICONS.get_or_init(|| IconCache(unsafe { NSCache::new() })).0
}

fn scale(path: &str) -> CGFloat {
    if path.ends_with("@3x.png") {
        3.0
    } else if path.ends_with("@2x.png") {
        2.0
    } else {
        1.0
    }
}

fn load(path: &str) -> Option<Retained<UIImage>> {
    let key = NSString::from_str(path);
    if let Some(cached) = unsafe { icons().objectForKey(&key) } {
        return Some(cached);
    }
    let bytes = std::fs::read(path).ok()?;
    let image = UIImage::imageWithData_scale(&NSData::with_bytes(&bytes), scale(path))?
        .imageWithRenderingMode(UIImageRenderingMode::AlwaysOriginal);
    unsafe { icons().setObject_forKey(&image, &key) };
    Some(image)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralIconPackImage(name: &NSString) -> *mut UIImage {
    let path = astral_core::app::icon_path(&text(name));
    returned(if path.is_empty() { None } else { load(&path) })
}
