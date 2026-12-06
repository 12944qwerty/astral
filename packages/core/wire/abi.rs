use core::ffi::{CStr, c_char, c_int};
use std::sync::atomic::{AtomicPtr, Ordering};

pub struct Callback(AtomicPtr<()>);

impl Callback {
    pub const fn new() -> Self {
        Callback(AtomicPtr::new(core::ptr::null_mut()))
    }

    pub fn set<F: Copy>(&self, function: Option<F>) {
        assert_eq!(core::mem::size_of::<F>(), core::mem::size_of::<*mut ()>());
        let raw = function.map_or(core::ptr::null_mut(), |function| unsafe {
            core::mem::transmute_copy::<F, *mut ()>(&function)
        });
        self.0.store(raw, Ordering::Release);
    }

    pub fn get<F: Copy>(&self) -> Option<F> {
        assert_eq!(core::mem::size_of::<F>(), core::mem::size_of::<*mut ()>());
        let raw = self.0.load(Ordering::Acquire);
        (!raw.is_null()).then(|| unsafe { core::mem::transmute_copy::<*mut (), F>(&raw) })
    }
}

impl Default for Callback {
    fn default() -> Self {
        Callback::new()
    }
}

#[repr(C)]
pub struct AstralMentionContext {
    pub message_id: u64,
    pub channel_id: u64,
    pub text: *const c_char,
    pub index: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AstralMentionDecoration {
    pub image: [c_char; 512],
    pub round: c_int,
    pub hide_at: c_int,
    pub after: c_int,
    pub color: u32,
    pub still: c_int,
}

impl Default for AstralMentionDecoration {
    fn default() -> Self {
        AstralMentionDecoration {
            image: [0; 512],
            round: 0,
            hide_at: 0,
            after: 0,
            color: 0,
            still: 0,
        }
    }
}

impl AstralMentionDecoration {
    pub fn image(&self) -> &[u8] {
        let mut image = self.image;
        image[511] = 0;
        let length = image.iter().position(|byte| *byte == 0).unwrap_or(0);
        unsafe { core::slice::from_raw_parts(self.image.as_ptr().cast::<u8>(), length) }
    }
}

pub const NAME_AVATAR: c_int = 0;
pub const NAME_HEADER: c_int = 1;
pub const NAME_VOTER: c_int = 2;
pub const NAME_TYPING: c_int = 3;

#[repr(C)]
pub struct AstralNameContext {
    pub kind: c_int,
    pub text: *const c_char,
    pub user_id: u64,
    pub channel_id: u64,
    pub within: *const c_char,
    pub in_list: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tracked {
    pub id: i32,
    pub kind: u8,
    pub value: u64,
}

pub const LABEL_AUTHOR: c_int = 0;
pub const LABEL_REPLY: c_int = 1;
pub const LABEL_CHANNEL: c_int = 2;
pub const LABEL_MEMBER: c_int = 3;
pub const LABEL_COMPOSER: c_int = 4;
pub const LABEL_PROFILE: c_int = 5;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AstralLabelContext {
    pub kind: c_int,
    pub message_id: u64,
    pub channel_id: u64,
    pub target_id: u64,
}

pub const PATCH_BACKGROUND: u32 = 1 << 0;
pub const PATCH_RADIUS: u32 = 1 << 1;
pub const PATCH_OPACITY: u32 = 1 << 2;
pub const PATCH_PADDING: u32 = 1 << 3;
pub const PATCH_MARGIN: u32 = 1 << 4;
pub const PATCH_BORDER: u32 = 1 << 5;
pub const PATCH_TEXT_COLOR: u32 = 1 << 6;
pub const PATCH_HIDDEN: u32 = 1 << 7;
pub const PATCH_TEXT_SCALE: u32 = 1 << 8;
pub const PATCH_GRADIENT: u32 = 1 << 9;
pub const PATCH_SEE_THROUGH: u32 = 1 << 10;
pub const PATCH_SELECTABLE: u32 = 1 << 11;
pub const PATCH_LABEL_TEXT: u32 = 1 << 12;
pub const PATCH_LABEL_COLOR: u32 = 1 << 13;
pub const PATCH_LABEL_TINT: u32 = 1 << 14;
pub const PATCH_SIZE_SCALE: u32 = 1 << 15;
pub const PATCH_REVERSE: u32 = 1 << 16;
pub const PATCH_LABEL_CAPACITY: usize = 32;
pub const PATCH_GRADIENT_STOPS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct AstralNodePatch {
    pub fields: u32,
    pub background: u32,
    pub radius: f64,
    pub opacity: f64,
    pub padding: [f32; 4],
    pub margin: [f32; 4],
    pub border_color: u32,
    pub border_width: f64,
    pub text_color: u32,
    pub text_scale: f64,
    pub gradient_angle: f64,
    pub gradient_stops: [u32; PATCH_GRADIENT_STOPS],
    pub gradient_count: u32,
    pub label_text: [c_char; PATCH_LABEL_CAPACITY],
    pub label_color: u32,
    pub label_tint: u32,
    pub size_scale: f64,
}

#[repr(C)]
pub struct AstralPatchTarget {
    pub identifier: *const c_char,
    pub kind: *const c_char,
    pub key: usize,
    pub message_id: u64,
    pub author_id: u64,
    pub channel_id: u64,
    pub parent: *const c_char,
    pub node: i32,
    pub checked: c_int,
    pub label: *const c_char,
}

pub fn tracked_author(id: i32) -> Option<u64> {
    super::decorate::tracked_value(id, super::decorate::TRACK_AUTHOR)
}

pub use super::decorate::{wire_message_author, wire_row_message};

pub use super::ids::{avatar_user, current_channel};

pub fn prefixed(text: &[u8], prefix: &CStr) -> Option<u64> {
    super::ids::prefixed(text, prefix.to_bytes())
}
