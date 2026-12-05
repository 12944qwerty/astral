use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, Message, class, msg_send, sel};
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSArray, NSBundle, NSCache, NSData, NSString};

use crate::assets::icon_packs::AstralIconPackImage;
use crate::runtime::shared::Shared;
use crate::runtime::swizzle::{Kind, replace};

const ASSET_PREFIX: &str = "astral_";
const TINTED_PREFIX: &str = "astral_tinted_";
const RESOURCE_SCHEME: &str = "res://";
const ICON_POINTS: CGFloat = 24.0;
const ASSET_SCALE: CGFloat = 3.0;
const LIGHT_STYLE: isize = 1;
const ORIENTATION_UP: isize = 0;
const ALWAYS_ORIGINAL: isize = 1;
const ALWAYS_TEMPLATE: isize = 2;

type NamedImage = unsafe extern "C-unwind" fn(
    *mut AnyObject,
    Sel,
    *mut NSString,
    *mut AnyObject,
    *mut AnyObject,
) -> *mut AnyObject;

unsafe extern "C" {
    fn CGImageGetWidth(image: *const AnyObject) -> usize;
}

static IMAGES: OnceLock<Shared<NSCache<NSString, AnyObject>>> = OnceLock::new();
static APP_TRAITS: Mutex<Option<Shared<AnyObject>>> = Mutex::new(None);
static ORIGINAL_WITH_TRAITS: OnceLock<NamedImage> = OnceLock::new();
static ORIGINAL_WITH_CONFIGURATION: OnceLock<NamedImage> = OnceLock::new();
static SHARED_IMAGE_PATHS: OnceLock<HashMap<String, String>> = OnceLock::new();

fn key_window_traits() -> Option<Retained<AnyObject>> {
    let application: Retained<AnyObject> =
        unsafe { msg_send![class!(UIApplication), sharedApplication] };
    let scenes: Retained<AnyObject> = unsafe { msg_send![&*application, connectedScenes] };
    let scenes: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scenes, allObjects] };
    let window_scene = class!(UIWindowScene);
    let mut chosen = None;
    for scene in &scenes {
        let is_window_scene: bool = unsafe { msg_send![&*scene, isKindOfClass: window_scene] };
        if !is_window_scene {
            continue;
        }
        let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*scene, windows] };
        for window in &windows {
            let key: bool = unsafe { msg_send![&*window, isKeyWindow] };
            if key || chosen.is_none() {
                chosen = Some(unsafe { msg_send![&*window, traitCollection] });
            }
        }
    }
    chosen
}

fn is_dark() -> bool {
    let Ok(mut stored) = APP_TRAITS.lock() else {
        return true;
    };
    if MainThreadMarker::new().is_some()
        && let Some(traits) = key_window_traits()
    {
        *stored = Some(Shared(traits));
    }
    stored.as_ref().is_none_or(|traits| {
        let style: isize = unsafe { msg_send![traits.get(), userInterfaceStyle] };
        style != LIGHT_STYLE
    })
}

fn rendered_asset(name: &str) -> Option<Retained<AnyObject>> {
    use astral_core::render::image_assets;
    let pixels = (ICON_POINTS * ASSET_SCALE).ceil() as u32;
    let asset = image_assets::assets_directory()
        .and_then(|assets| image_assets::image(name, &assets, pixels, is_dark()))?;
    let data = NSData::with_bytes(&asset.png);
    let decoded: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(UIImage), imageWithData: &*data] };
    let decoded = decoded?;
    let picture: *const AnyObject = unsafe { msg_send![&*decoded, CGImage] };
    if picture.is_null() {
        return None;
    }
    let scale = (unsafe { CGImageGetWidth(picture) } as CGFloat / ICON_POINTS).max(1.0);
    let image: Retained<AnyObject> = unsafe {
        msg_send![class!(UIImage), imageWithCGImage: picture, scale: scale, orientation: ORIENTATION_UP]
    };
    let mode = if asset.keeps_colors {
        ALWAYS_ORIGINAL
    } else {
        ALWAYS_TEMPLATE
    };
    unsafe { msg_send![&*image, imageWithRenderingMode: mode] }
}

fn icon_pack_image(name: &NSString) -> Option<Retained<AnyObject>> {
    unsafe { Retained::retain(AstralIconPackImage(name).cast::<AnyObject>()) }
}

fn images() -> Option<&'static NSCache<NSString, AnyObject>> {
    IMAGES.get().map(Shared::get)
}

fn astral_image(name: &NSString) -> Option<Retained<AnyObject>> {
    let text = name.to_string();
    if !text.starts_with(ASSET_PREFIX) {
        return icon_pack_image(name);
    }
    if !text.starts_with(TINTED_PREFIX)
        && let Some(packed) = icon_pack_image(name)
    {
        return Some(packed);
    }
    let cache = images()?;
    if let Some(cached) = unsafe { cache.objectForKey(name) } {
        return Some(cached);
    }
    let image = rendered_asset(&text)?;
    unsafe { cache.setObject_forKey(&image, name) };
    Some(image)
}

fn phoenix_bundle() -> Option<Retained<NSBundle>> {
    let frameworks = NSBundle::mainBundle().privateFrameworksPath()?;
    NSBundle::bundleWithPath(
        &frameworks
            .stringByAppendingPathComponent(&NSString::from_str("PhoenixFatClient.framework")),
    )
}

fn read_shared_image_paths() -> HashMap<String, String> {
    let index: Option<Retained<NSString>> = phoenix_bundle().and_then(|bundle| unsafe {
        msg_send![&*bundle, pathForResource: &*NSString::from_str("rn_shared_images"), ofType: &*NSString::from_str("txt")]
    });
    let text = index
        .and_then(|index| std::fs::read_to_string(index.to_string()).ok())
        .unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some((fields.next()?.to_owned(), fields.next()?.to_owned()))
        })
        .collect()
}

fn image_named(name: &NSString) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![class!(UIImage), imageNamed: name] }
}

fn shared_image(name: &str) -> Option<Retained<AnyObject>> {
    let relative = SHARED_IMAGE_PATHS
        .get_or_init(read_shared_image_paths)
        .get(name)?;
    image_named(&NSString::from_str(
        &astral_core::render::image_assets::catalog_name(relative),
    ))
}

pub fn discord_icon(uri: &str) -> Option<Retained<AnyObject>> {
    let name = uri.strip_prefix(RESOURCE_SCHEME).unwrap_or(uri);
    if name.is_empty() {
        return None;
    }
    let symbol = NSString::from_str(name);
    astral_image(&symbol)
        .or_else(|| image_named(&symbol))
        .or_else(|| shared_image(name))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralDiscordIcon(uri: &NSString) -> *mut AnyObject {
    discord_icon(&uri.to_string()).map_or(core::ptr::null_mut(), Retained::autorelease_return)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralRegisterIconSVG(name: &NSString, svg: &NSString) -> *mut NSString {
    let (uri, changed) =
        astral_core::render::image_assets::register_svg(&name.to_string(), &svg.to_string());
    if changed && let (Some(asset), Some(cache)) = (uri.strip_prefix(RESOURCE_SCHEME), images()) {
        unsafe { cache.removeObjectForKey(&NSString::from_str(asset)) };
    }
    Retained::autorelease_return(NSString::from_str(&uri))
}

fn without_generation(name: *mut NSString) -> Option<Retained<NSString>> {
    let name = unsafe { name.as_ref() }?;
    let text = name.to_string();
    Some(match text.split_once('#') {
        Some((base, _)) => NSString::from_str(base),
        None => name.retain(),
    })
}

fn named(
    original: Option<&NamedImage>,
    this: *mut AnyObject,
    selector: Sel,
    name: *mut NSString,
    bundle: *mut AnyObject,
    extra: *mut AnyObject,
) -> *mut AnyObject {
    let name = without_generation(name);
    if let Some(image) = name.as_deref().and_then(astral_image) {
        return Retained::autorelease_return(image);
    }
    let pointer = name.as_ref().map_or(core::ptr::null_mut(), |name| {
        Retained::as_ptr(name).cast_mut()
    });
    original.map_or(core::ptr::null_mut(), |original| unsafe {
        original(this, selector, pointer, bundle, extra)
    })
}

unsafe extern "C-unwind" fn named_with_traits(
    this: *mut AnyObject,
    selector: Sel,
    name: *mut NSString,
    bundle: *mut AnyObject,
    traits: *mut AnyObject,
) -> *mut AnyObject {
    named(
        ORIGINAL_WITH_TRAITS.get(),
        this,
        selector,
        name,
        bundle,
        traits,
    )
}

unsafe extern "C-unwind" fn named_with_configuration(
    this: *mut AnyObject,
    selector: Sel,
    name: *mut NSString,
    bundle: *mut AnyObject,
    configuration: *mut AnyObject,
) -> *mut AnyObject {
    named(
        ORIGINAL_WITH_CONFIGURATION.get(),
        this,
        selector,
        name,
        bundle,
        configuration,
    )
}

fn hook(image: &AnyClass, selector: Sel, replacement: NamedImage, original: &OnceLock<NamedImage>) {
    let replacement = unsafe { core::mem::transmute::<NamedImage, Imp>(replacement) };
    if let Some(previous) = unsafe { replace(image, &Kind::Class, selector, replacement) } {
        let _ = original.set(unsafe { core::mem::transmute::<Imp, NamedImage>(previous) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralInstallImageAssets() {
    if IMAGES.set(Shared(unsafe { NSCache::new() })).is_err() {
        return;
    }
    let image = class!(UIImage);
    hook(
        image,
        sel!(imageNamed:inBundle:compatibleWithTraitCollection:),
        named_with_traits,
        &ORIGINAL_WITH_TRAITS,
    );
    hook(
        image,
        sel!(imageNamed:inBundle:withConfiguration:),
        named_with_configuration,
        &ORIGINAL_WITH_CONFIGURATION,
    );
}
