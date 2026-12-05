use objc2_foundation::NSString;

use crate::runtime::bridging::{non_empty, returned, text};

#[unsafe(no_mangle)]
pub extern "C" fn AstralEmojiURL(codepoints: &NSString) -> *mut NSString {
    returned(non_empty(&astral_core::app::emoji_url(&text(codepoints))))
}
