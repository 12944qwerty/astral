use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGSize};
use objc2_foundation::{NSArray, NSString};

pub const CENTER_ALIGNMENT: isize = 1;
pub const NATURAL_ALIGNMENT: isize = 4;
pub const ASPECT_FIT: isize = 1;
pub const VERTICAL_AXIS: isize = 1;
pub const STACK_CENTER: isize = 3;
pub const FILL_EQUALLY: isize = 1;
pub const TOUCH_UP_INSIDE: usize = 1 << 6;

unsafe extern "C" {
    pub static UIFontWeightRegular: CGFloat;
    pub static UIFontWeightMedium: CGFloat;
    pub static UIFontWeightSemibold: CGFloat;
    pub static UIFontWeightBold: CGFloat;
    pub static kCACornerCurveContinuous: &'static NSString;
}

pub fn discord_font(size: CGFloat, weight: CGFloat) -> Retained<AnyObject> {
    let name = if weight >= unsafe { UIFontWeightBold } {
        "ggsans-Bold"
    } else if weight >= unsafe { UIFontWeightSemibold } {
        "ggsans-Semibold"
    } else {
        "ggsans-Normal"
    };
    let named: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(UIFont), fontWithName: &*NSString::from_str(name), size: size] };
    named.unwrap_or_else(|| unsafe {
        msg_send![class!(UIFont), systemFontOfSize: size, weight: weight]
    })
}

pub fn color(name: Sel) -> Retained<AnyObject> {
    unsafe { msg_send![class!(UIColor), performSelector: name] }
}

pub fn rgb(red: u8, green: u8, blue: u8) -> Retained<AnyObject> {
    crate::runtime::core_graphics::rgb(red, green, blue)
}

pub fn label(text: &str, font: &AnyObject, color: &AnyObject) -> Retained<AnyObject> {
    let label: Retained<AnyObject> = unsafe { msg_send![class!(UILabel), new] };
    let _: () = unsafe { msg_send![&*label, setText: &*NSString::from_str(text)] };
    let _: () = unsafe { msg_send![&*label, setFont: font] };
    let _: () = unsafe { msg_send![&*label, setTextColor: color] };
    let _: () = unsafe { msg_send![&*label, setNumberOfLines: 0isize] };
    let _: () = unsafe { msg_send![&*label, setTextAlignment: CENTER_ALIGNMENT] };
    label
}

pub fn anchor(view: &AnyObject, name: Sel) -> Retained<AnyObject> {
    unsafe { msg_send![view, performSelector: name] }
}

pub fn equal(first: &AnyObject, second: &AnyObject, constant: CGFloat) -> Retained<AnyObject> {
    unsafe { msg_send![first, constraintEqualToAnchor: second, constant: constant] }
}

pub fn fixed(dimension: &AnyObject, constant: CGFloat) -> Retained<AnyObject> {
    unsafe { msg_send![dimension, constraintEqualToConstant: constant] }
}

pub fn activate(constraints: &[Retained<AnyObject>]) {
    let list = NSArray::from_retained_slice(constraints);
    let _: () = unsafe { msg_send![class!(NSLayoutConstraint), activateConstraints: &*list] };
}

pub fn size_to(view: &AnyObject, size: CGSize) {
    activate(&[
        fixed(&anchor(view, sel!(widthAnchor)), size.width),
        fixed(&anchor(view, sel!(heightAnchor)), size.height),
    ]);
}

pub fn rounded(view: &AnyObject, radius: CGFloat) {
    let layer: Retained<AnyObject> = unsafe { msg_send![view, layer] };
    let _: () = unsafe { msg_send![&*layer, setCornerRadius: radius] };
    let _: () = unsafe { msg_send![&*layer, setCornerCurve: kCACornerCurveContinuous] };
}

pub fn stack(views: &[Retained<AnyObject>]) -> Retained<AnyObject> {
    let list = NSArray::from_retained_slice(views);
    unsafe { msg_send![msg_send![class!(UIStackView), alloc], initWithArrangedSubviews: &*list] }
}

pub fn image_view(image: Option<&AnyObject>) -> Retained<AnyObject> {
    let view: Retained<AnyObject> =
        unsafe { msg_send![msg_send![class!(UIImageView), alloc], initWithImage: image] };
    let _: () = unsafe { msg_send![&*view, setContentMode: ASPECT_FIT] };
    view
}

pub fn without_autoresizing(view: &AnyObject) {
    let _: () = unsafe { msg_send![view, setTranslatesAutoresizingMaskIntoConstraints: false] };
}
