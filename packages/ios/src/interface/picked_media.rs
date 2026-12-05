use core::time::Duration;
use std::sync::mpsc;

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSRange, NSString, NSURL};
use serde_json::{Value, json};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const READ_WRITE: isize = 2;
const AUTHORIZED: isize = 3;
const LIMITED: isize = 4;
const IMAGE: isize = 1;
const VIDEO: isize = 2;
const AUDIO: isize = 3;
const PHOTO_RESOURCE: isize = 1;
const VIDEO_RESOURCE: isize = 2;
const CURRENT_VERSION: isize = 0;
const NOT_FOUND: usize = isize::MAX as usize;

fn type_name(kind: isize) -> &'static str {
    match kind {
        IMAGE => "image",
        VIDEO => "video",
        AUDIO => "audio",
        _ => "unknown",
    }
}

fn file_size(asset: &AnyObject) -> i64 {
    let resources: Retained<NSArray<AnyObject>> =
        unsafe { msg_send![class!(PHAssetResource), assetResourcesForAsset: asset] };
    let number = AnyClass::get(c"NSNumber");
    resources
        .iter()
        .filter(|resource| {
            let kind: isize = unsafe { msg_send![&**resource, type] };
            kind == PHOTO_RESOURCE || kind == VIDEO_RESOURCE
        })
        .find_map(|resource| {
            let value: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*resource, valueForKey: &*NSString::from_str("fileSize")] };
            value.filter(|value| {
                number.is_some_and(|number| unsafe { msg_send![&**value, isKindOfClass: number] })
            })
        })
        .map_or(-1, |value| unsafe { msg_send![&*value, longLongValue] })
}

fn library_readable() -> bool {
    let status: isize =
        unsafe { msg_send![class!(PHPhotoLibrary), authorizationStatusForAccessLevel: READ_WRITE] };
    status == AUTHORIZED || status == LIMITED
}

fn entry(asset: &AnyObject) -> Value {
    let duration: f64 = unsafe { msg_send![asset, duration] };
    let kind: isize = unsafe { msg_send![asset, mediaType] };
    let source: Option<Retained<NSString>> = unsafe { msg_send![asset, localIdentifier] };
    json!({
        "size": file_size(asset),
        "duration": duration,
        "type": type_name(kind),
        "source": source.map(|source| source.to_string()).unwrap_or_default(),
    })
}

fn fetch_entries(limit: usize) -> Vec<Value> {
    let options: Retained<AnyObject> = unsafe { msg_send![class!(PHFetchOptions), new] };
    let newest_first: Retained<AnyObject> = unsafe {
        msg_send![class!(NSSortDescriptor), sortDescriptorWithKey: &*NSString::from_str("creationDate"), ascending: false]
    };
    let sorting = NSArray::from_retained_slice(&[newest_first]);
    unsafe {
        let _: () = msg_send![&*options, setSortDescriptors: &*sorting];
        let _: () = msg_send![&*options, setFetchLimit: limit];
    }
    let assets: Retained<AnyObject> =
        unsafe { msg_send![class!(PHAsset), fetchAssetsWithOptions: &*options] };
    let count: usize = unsafe { msg_send![&*assets, count] };
    (0..count)
        .map(|index| {
            let asset: Retained<AnyObject> = unsafe { msg_send![&*assets, objectAtIndex: index] };
            entry(&asset)
        })
        .collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralFetchPickedMedia(limit: usize) {
    let utility = DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::Utility,
    ));
    utility.exec_async(move || {
        autoreleasepool(|_| {
            let entries = if library_readable() {
                fetch_entries(limit)
            } else {
                Vec::new()
            };
            astral_core::app::picked_media_fetched(&Value::Array(entries).to_string());
        });
    });
}

fn video_asset(identifier: &str) -> Option<Retained<AnyObject>> {
    let identifiers = NSArray::from_retained_slice(&[NSString::from_str(identifier)]);
    let nothing: *mut AnyObject = core::ptr::null_mut();
    let assets: Retained<AnyObject> = unsafe {
        msg_send![class!(PHAsset), fetchAssetsWithLocalIdentifiers: &*identifiers, options: nothing]
    };
    let asset: Option<Retained<AnyObject>> = unsafe { msg_send![&*assets, firstObject] };
    asset.filter(|asset| {
        let kind: isize = unsafe { msg_send![&**asset, mediaType] };
        kind == VIDEO
    })
}

fn local_path(video: Option<&AnyObject>) -> Option<String> {
    let video = video?;
    let url_asset = AnyClass::get(c"AVURLAsset")?;
    let matches: bool = unsafe { msg_send![video, isKindOfClass: url_asset] };
    if !matches {
        return None;
    }
    let url: Retained<NSURL> = unsafe { msg_send![video, URL] };
    if !url.isFileURL() {
        return None;
    }
    url.path().map(|path| path.to_string())
}

fn request_video_file(identifier: &str) -> Option<String> {
    let asset = video_asset(identifier)?;
    let options: Retained<AnyObject> = unsafe { msg_send![class!(PHVideoRequestOptions), new] };
    unsafe {
        let _: () = msg_send![&*options, setNetworkAccessAllowed: false];
        let _: () = msg_send![&*options, setVersion: CURRENT_VERSION];
    }
    let (sender, receiver) = mpsc::channel();
    let handler = RcBlock::new(
        move |video: *mut AnyObject, _: *mut AnyObject, _: *mut AnyObject| {
            let _ = sender.send(local_path(unsafe { video.as_ref() }));
        },
    );
    let manager: Retained<AnyObject> = unsafe { msg_send![class!(PHImageManager), defaultManager] };
    let _: i32 = unsafe {
        msg_send![&*manager, requestAVAssetForVideo: &*asset, options: &*options, resultHandler: &*handler]
    };
    receiver.recv_timeout(REQUEST_TIMEOUT).ok().flatten()
}

fn absolute(url: &NSURL) -> String {
    url.absoluteString()
        .map(|text| text.to_string())
        .unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralIsPickedVideoURL(url: Option<&NSURL>) -> Bool {
    Bool::new(url.is_some_and(|url| astral_core::app::picked_media::is_video_url(&absolute(url))))
}

fn picked_video_path(url: &NSURL) -> Option<String> {
    use astral_core::app::picked_media::{VideoFile, remember_video_file, video_file};
    let address = absolute(url);
    let identifier = match video_file(&address) {
        VideoFile::Cached(file) => return Some(file),
        VideoFile::Source(source) => source,
        _ => return None,
    };
    let file = autoreleasepool(|_| request_video_file(&identifier))?;
    remember_video_file(&address, &file);
    Some(file)
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralPickedVideoFile(url: &NSURL) -> *mut NSURL {
    picked_video_path(url).map_or(core::ptr::null_mut(), |path| {
        Retained::autorelease_return(NSURL::fileURLWithPath(&NSString::from_str(&path)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralByteRange(header: Option<&NSString>, length: usize) -> NSRange {
    header
        .and_then(|header| {
            astral_core::app::picked_media::byte_range(&header.to_string(), length as u64)
        })
        .map_or(NSRange::new(NOT_FOUND, 0), |(start, count)| {
            NSRange::new(start as usize, count as usize)
        })
}
