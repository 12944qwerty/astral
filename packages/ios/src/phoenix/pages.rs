use objc2_foundation::{NSDictionary, NSString};

use crate::runtime::bridging::{returned, returned_dictionary, text};

#[unsafe(no_mangle)]
pub extern "C" fn AstralSettingsPageModel(route: &NSString) -> *mut NSDictionary {
    returned_dictionary(&astral_core::app::page_model(&text(route)))
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralSettingsPageAction(route: &NSString, key: &NSString) -> *mut NSString {
    returned(
        astral_core::app::page_action(&text(route), &text(key))
            .map(|action| NSString::from_str(&action)),
    )
}
