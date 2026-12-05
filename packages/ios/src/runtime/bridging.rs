use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSData, NSDictionary, NSJSONReadingOptions, NSJSONSerialization, NSString};

pub fn text(value: &NSString) -> String {
    value.to_string()
}

pub fn returned<T: objc2::Message>(value: Option<Retained<T>>) -> *mut T {
    value.map_or(core::ptr::null_mut(), Retained::autorelease_return)
}

pub fn non_empty(value: &str) -> Option<Retained<NSString>> {
    (!value.is_empty()).then(|| NSString::from_str(value))
}

pub fn json_object(json: &str) -> Option<Retained<AnyObject>> {
    if json.is_empty() {
        return None;
    }
    let data = NSData::with_bytes(json.as_bytes());
    NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions::empty()).ok()
}

pub fn returned_dictionary(json: &str) -> *mut NSDictionary {
    let dictionary = json_object(json)
        .and_then(|object| object.downcast::<NSDictionary>().ok())
        .unwrap_or_default();
    Retained::autorelease_return(dictionary)
}

pub fn json_value(object: &AnyObject) -> serde_json::Value {
    let valid = unsafe { NSJSONSerialization::isValidJSONObject(object) };
    if !valid {
        return serde_json::Value::Null;
    }
    unsafe {
        NSJSONSerialization::dataWithJSONObject_options_error(
            object,
            objc2_foundation::NSJSONWritingOptions::empty(),
        )
    }
    .ok()
    .and_then(|data| serde_json::from_slice(&data.to_vec()).ok())
    .unwrap_or(serde_json::Value::Null)
}
