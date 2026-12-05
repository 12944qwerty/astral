use core::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, DispatchTime, GlobalQueueIdentifier};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSString};

const RECENT_WINDOW_SECONDS: f64 = 15.0;
const FIRST_LOOK: Duration = Duration::from_millis(600);
const LOOK_INTERVAL: Duration = Duration::from_millis(500);
const LOOKS: u32 = 12;
const ALBUM_TYPE: isize = 1;
const REGULAR_ALBUM: isize = 2;
const READ_WRITE: isize = 2;
const AUTHORIZED: isize = 3;
const LIMITED: isize = 4;

fn existing_album(title: &str) -> Option<Retained<AnyObject>> {
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let albums: Retained<AnyObject> = unsafe {
        msg_send![class!(PHAssetCollection), fetchAssetCollectionsWithType: ALBUM_TYPE, subtype: REGULAR_ALBUM, options: nothing]
    };
    let count: usize = unsafe { msg_send![&*albums, count] };
    (0..count)
        .map(|index| -> Retained<AnyObject> {
            unsafe { msg_send![&*albums, objectAtIndex: index] }
        })
        .find(|album| {
            let name: Option<Retained<NSString>> = unsafe { msg_send![&**album, localizedTitle] };
            name.is_some_and(|name| name.to_string() == title)
        })
}

fn perform_changes(change: &RcBlock<dyn Fn()>) -> bool {
    let library: Retained<AnyObject> =
        unsafe { msg_send![class!(PHPhotoLibrary), sharedPhotoLibrary] };
    let nothing: *mut *mut AnyObject = core::ptr::null_mut();
    let done: Bool =
        unsafe { msg_send![&*library, performChangesAndWait: &**change, error: nothing] };
    done.as_bool()
}

fn album_named(title: &str) -> Option<Retained<AnyObject>> {
    if let Some(existing) = existing_album(title) {
        return Some(existing);
    }
    let name = NSString::from_str(title);
    perform_changes(&RcBlock::new(move || {
        let _: Retained<AnyObject> = unsafe {
            msg_send![class!(PHAssetCollectionChangeRequest), creationRequestForAssetCollectionWithTitle: &*name]
        };
    }));
    existing_album(title)
}

fn since_epoch(date: &AnyObject) -> f64 {
    unsafe { msg_send![date, timeIntervalSince1970] }
}

fn newest_asset(since: f64) -> Option<Retained<AnyObject>> {
    let options: Retained<AnyObject> = unsafe { msg_send![class!(PHFetchOptions), new] };
    let newest_first: Retained<AnyObject> = unsafe {
        msg_send![class!(NSSortDescriptor), sortDescriptorWithKey: &*NSString::from_str("creationDate"), ascending: false]
    };
    let sorting = NSArray::from_retained_slice(&[newest_first]);
    unsafe {
        let _: () = msg_send![&*options, setSortDescriptors: &*sorting];
        let _: () = msg_send![&*options, setFetchLimit: 1usize];
    }
    let assets: Retained<AnyObject> =
        unsafe { msg_send![class!(PHAsset), fetchAssetsWithOptions: &*options] };
    let asset: Option<Retained<AnyObject>> = unsafe { msg_send![&*assets, firstObject] };
    asset.filter(|asset| {
        let created: Option<Retained<AnyObject>> = unsafe { msg_send![&**asset, creationDate] };
        created.is_some_and(|created| since_epoch(&created) >= since - RECENT_WINDOW_SECONDS)
    })
}

fn album_holds(album: &AnyObject, asset: &AnyObject) -> bool {
    let identifier: Retained<NSString> = unsafe { msg_send![asset, localIdentifier] };
    let arguments = NSArray::from_retained_slice(&[identifier]);
    let predicate: Retained<AnyObject> = unsafe {
        msg_send![class!(NSPredicate), predicateWithFormat: &*NSString::from_str("localIdentifier == %@"), argumentArray: &*arguments]
    };
    let options: Retained<AnyObject> = unsafe { msg_send![class!(PHFetchOptions), new] };
    let _: () = unsafe { msg_send![&*options, setPredicate: &*predicate] };
    let held: Retained<AnyObject> = unsafe {
        msg_send![class!(PHAsset), fetchAssetsInAssetCollection: album, options: &*options]
    };
    let count: usize = unsafe { msg_send![&*held, count] };
    count > 0
}

fn file_asset(asset: Retained<AnyObject>, title: &str) -> bool {
    let Some(album) = album_named(title) else {
        return false;
    };
    if album_holds(&album, &asset) {
        return true;
    }
    perform_changes(&RcBlock::new(move || {
        let request: Option<Retained<AnyObject>> = unsafe {
            msg_send![class!(PHAssetCollectionChangeRequest), changeRequestForAssetCollection: &*album]
        };
        let added = NSArray::from_retained_slice(core::slice::from_ref(&asset));
        if let Some(request) = request {
            let _: () = unsafe { msg_send![&*request, addAssets: &*added] };
        }
    }))
}

fn warn(title: &str, reason: &str) {
    astral_core::support::log::log(
        astral_core::support::log::WARNING,
        astral_core::support::log::DEFAULT_CATEGORY,
        &format!("Failed to file saved media into album {title}: {reason}"),
    );
}

fn look_later(delay: Duration, title: String, since: f64, remaining: u32) {
    let later = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let utility = DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::Utility,
    ));
    let _ = utility.after(later, move || look(title, since, remaining));
}

fn look(title: String, since: f64, remaining: u32) {
    if newest_asset(since).is_some_and(|asset| file_asset(asset, &title)) {
        return;
    }
    if remaining <= 1 {
        warn(&title, "found no newly saved item");
        return;
    }
    look_later(LOOK_INTERVAL, title, since, remaining - 1);
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralFileSavedMedia(album: &NSString, since: &AnyObject) {
    let title = album.to_string();
    let since = since_epoch(since);
    let handler = RcBlock::new(move |status: isize| {
        if status != AUTHORIZED && status != LIMITED {
            warn(&title, "Photos access was not granted");
            return;
        }
        look_later(FIRST_LOOK, title.clone(), since, LOOKS);
    });
    let _: () = unsafe {
        msg_send![class!(PHPhotoLibrary), requestAuthorizationForAccessLevel: READ_WRITE, handler: &*handler]
    };
}
