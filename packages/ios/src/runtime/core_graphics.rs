use objc2::encode::{Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::{CGFloat, CGPoint};

#[repr(C)]
pub struct CGPath {
    opaque: [u8; 0],
}

unsafe impl RefEncode for CGPath {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGPath", &[]));
}

#[repr(C)]
pub struct CGColor {
    opaque: [u8; 0],
}

unsafe impl RefEncode for CGColor {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

pub fn path_of(bezier: &AnyObject) -> *const CGPath {
    unsafe { msg_send![bezier, CGPath] }
}

pub fn color_of(color: &AnyObject) -> *const CGColor {
    unsafe { msg_send![color, CGColor] }
}

pub fn rgb(red: u8, green: u8, blue: u8) -> Retained<AnyObject> {
    let channel = |value: u8| CGFloat::from(value) / 255.0;
    unsafe {
        msg_send![class!(UIColor), colorWithRed: channel(red), green: channel(green), blue: channel(blue), alpha: 1.0 as CGFloat]
    }
}

pub fn shape_layer(path: &AnyObject, fill: &AnyObject) -> Retained<AnyObject> {
    let layer: Retained<AnyObject> = unsafe { msg_send![class!(CAShapeLayer), layer] };
    let _: () = unsafe { msg_send![&*layer, setPath: path_of(path)] };
    let _: () = unsafe { msg_send![&*layer, setFillColor: color_of(fill)] };
    layer
}

pub struct Bezier(pub Retained<AnyObject>);

impl Bezier {
    pub fn new() -> Self {
        Self(unsafe { msg_send![class!(UIBezierPath), bezierPath] })
    }

    pub fn move_to(&self, x: CGFloat, y: CGFloat) {
        let _: () = unsafe { msg_send![&*self.0, moveToPoint: CGPoint::new(x, y)] };
    }

    pub fn line_to(&self, x: CGFloat, y: CGFloat) {
        let _: () = unsafe { msg_send![&*self.0, addLineToPoint: CGPoint::new(x, y)] };
    }

    pub fn arc(&self, center: CGPoint, radius: CGFloat, start: CGFloat, end: CGFloat) {
        let _: () = unsafe {
            msg_send![&*self.0, addArcWithCenter: center, radius: radius, startAngle: start, endAngle: end, clockwise: true]
        };
    }

    pub fn close(&self) {
        let _: () = unsafe { msg_send![&*self.0, closePath] };
    }
}

#[repr(C)]
pub struct CGImage {
    opaque: [u8; 0],
}

unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}
