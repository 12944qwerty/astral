use core::cell::RefCell;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, class, define_class, msg_send, sel,
};
use objc2_core_foundation::{CGFloat, CGSize};
use objc2_foundation::{NSDictionary, NSString, NSURL};
use objc2_ui_kit::{UIEdgeInsets, UIResponder, UIViewController};
use serde_json::Value;

use crate::assets::image_assets::discord_icon;
use crate::phoenix::image::top_controller;
use crate::runtime::bridging::json_value;
use crate::runtime::shared::{Sendable, Shared};
use crate::runtime::ui::{
    FILL_EQUALLY, NATURAL_ALIGNMENT, STACK_CENTER, TOUCH_UP_INSIDE, UIFontWeightBold,
    UIFontWeightMedium, UIFontWeightRegular, VERTICAL_AXIS, activate, anchor, color, discord_font,
    equal, image_view, label, rgb, rounded, size_to, stack, without_autoresizing,
};

const IMAGE_SIDE: CGFloat = 160.0;
const SPACING: CGFloat = 16.0;
const ICON_TILE: CGFloat = 64.0;
const ICON_GLYPH: CGFloat = 34.0;
const DETAIL_ICON: CGFloat = 20.0;
const BUTTON_HEIGHT: CGFloat = 48.0;
const TILE_RADIUS: CGFloat = 18.0;
const CARD_RADIUS: CGFloat = 16.0;
const ROW_SPACING: CGFloat = 12.0;
const SUBTITLE_SPACING: CGFloat = 4.0;
const CAPSULE: isize = 4;
const PAGE_SHEET: isize = 1;
const ALWAYS_TEMPLATE: isize = 2;
const REQUIRED_PRIORITY: f32 = 1000.0;
const FITTING_PRIORITY: f32 = 50.0;

type Completion = RcBlock<dyn Fn(Bool)>;

#[derive(Default)]
struct SheetState {
    spec: RefCell<Value>,
    completion: RefCell<Option<Completion>>,
    stack: RefCell<Option<Retained<AnyObject>>>,
}

fn spec_text(spec: &Value, key: &str) -> String {
    spec.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn asset_image(uri: &str) -> Option<Retained<AnyObject>> {
    discord_icon(uri)
        .map(|image| unsafe { msg_send![&*image, imageWithRenderingMode: ALWAYS_TEMPLATE] })
}

fn image_loading(address: &str) -> Retained<AnyObject> {
    let view = image_view(None);
    size_to(&view, CGSize::new(IMAGE_SIDE, IMAGE_SIDE));
    let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) else {
        return view;
    };
    let target = Shared(view.clone());
    let handler = RcBlock::new(
        move |data: *mut AnyObject, _: *mut AnyObject, _: *mut AnyObject| {
            let Some(data) = (unsafe { data.as_ref() }) else {
                return;
            };
            let image: Option<Retained<AnyObject>> =
                unsafe { msg_send![class!(UIImage), imageWithData: data] };
            let Some(image) = image else {
                return;
            };
            let image = Shared(image);
            let target = Shared(target.get().retain());
            DispatchQueue::main().exec_async(move || {
                let _: () = unsafe { msg_send![target.get(), setImage: image.get()] };
            });
        },
    );
    let session: Retained<AnyObject> = unsafe { msg_send![class!(NSURLSession), sharedSession] };
    let task: Retained<AnyObject> =
        unsafe { msg_send![&*session, dataTaskWithURL: &*url, completionHandler: &*handler] };
    let _: () = unsafe { msg_send![&*task, resume] };
    view
}

fn icon_tile(uri: &str) -> Retained<AnyObject> {
    let tile: Retained<AnyObject> = unsafe { msg_send![class!(UIView), new] };
    let _: () =
        unsafe { msg_send![&*tile, setBackgroundColor: &*color(sel!(tertiarySystemFillColor))] };
    rounded(&tile, TILE_RADIUS);
    size_to(&tile, CGSize::new(ICON_TILE, ICON_TILE));
    let glyph = image_view(asset_image(uri).as_deref());
    let _: () = unsafe { msg_send![&*glyph, setTintColor: &*color(sel!(labelColor))] };
    without_autoresizing(&glyph);
    let _: () = unsafe { msg_send![&*tile, addSubview: &*glyph] };
    activate(&[
        equal(
            &anchor(&glyph, sel!(centerXAnchor)),
            &anchor(&tile, sel!(centerXAnchor)),
            0.0,
        ),
        equal(
            &anchor(&glyph, sel!(centerYAnchor)),
            &anchor(&tile, sel!(centerYAnchor)),
            0.0,
        ),
    ]);
    size_to(&glyph, CGSize::new(ICON_GLYPH, ICON_GLYPH));
    tile
}

fn details_card(details: &[Value]) -> Retained<AnyObject> {
    let rows = stack(&[]);
    let _: () = unsafe { msg_send![&*rows, setAxis: VERTICAL_AXIS] };
    let _: () = unsafe { msg_send![&*rows, setSpacing: ROW_SPACING] };
    let margins = UIEdgeInsets {
        top: 14.0,
        left: 16.0,
        bottom: 14.0,
        right: 16.0,
    };
    let _: () = unsafe { msg_send![&*rows, setLayoutMargins: margins] };
    let _: () = unsafe { msg_send![&*rows, setLayoutMarginsRelativeArrangement: true] };
    let _: () =
        unsafe { msg_send![&*rows, setBackgroundColor: &*color(sel!(tertiarySystemFillColor))] };
    rounded(&rows, CARD_RADIUS);
    for detail in details {
        let Some(text) = detail.get("text").and_then(Value::as_str) else {
            continue;
        };
        let icon = image_view(
            asset_image(
                detail
                    .get("icon")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
            .as_deref(),
        );
        let _: () = unsafe { msg_send![&*icon, setTintColor: &*color(sel!(secondaryLabelColor))] };
        size_to(&icon, CGSize::new(DETAIL_ICON, DETAIL_ICON));
        let line = label(
            text,
            &discord_font(15.0, unsafe { UIFontWeightMedium }),
            &color(sel!(labelColor)),
        );
        let _: () = unsafe { msg_send![&*line, setTextAlignment: NATURAL_ALIGNMENT] };
        let row = stack(&[icon, line]);
        let _: () = unsafe { msg_send![&*row, setSpacing: ROW_SPACING] };
        let _: () = unsafe { msg_send![&*row, setAlignment: STACK_CENTER] };
        let _: () = unsafe { msg_send![&*rows, addArrangedSubview: &*row] };
    }
    rows
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "AstralConfirmSheet"]
    #[thread_kind = MainThreadOnly]
    #[ivars = SheetState]
    struct ConfirmSheet;

    impl ConfirmSheet {
        #[unsafe(method(viewDidLoad))]
        fn view_did_load(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            self.build();
        }

        #[unsafe(method(confirmPressed))]
        fn confirm_pressed(&self) {
            self.close(true);
        }

        #[unsafe(method(cancelPressed))]
        fn cancel_pressed(&self) {
            self.close(false);
        }

        #[unsafe(method(presentationControllerDidDismiss:))]
        fn presentation_did_dismiss(&self, _presentation: &AnyObject) {
            self.finish(false);
        }
    }
);

impl ConfirmSheet {
    fn create(spec: Value, completion: Completion, marker: MainThreadMarker) -> Retained<Self> {
        let sheet = Self::alloc(marker).set_ivars(SheetState {
            spec: RefCell::new(spec),
            completion: RefCell::new(Some(completion)),
            stack: RefCell::new(None),
        });
        unsafe { msg_send![super(sheet), init] }
    }

    fn finish(&self, accepted: bool) {
        if let Some(completion) = self.ivars().completion.take() {
            completion.call((Bool::new(accepted),));
        }
    }

    fn close(&self, accepted: bool) {
        let nothing: *const AnyObject = core::ptr::null();
        let _: () =
            unsafe { msg_send![self, dismissViewControllerAnimated: true, completion: nothing] };
        self.finish(accepted);
    }

    fn button(
        &self,
        title: &str,
        filled: bool,
        action: objc2::runtime::Sel,
    ) -> Retained<AnyObject> {
        let configuration: Retained<AnyObject> = if filled {
            unsafe { msg_send![class!(UIButtonConfiguration), filledButtonConfiguration] }
        } else {
            unsafe { msg_send![class!(UIButtonConfiguration), grayButtonConfiguration] }
        };
        let _: () = unsafe { msg_send![&*configuration, setTitle: &*NSString::from_str(title)] };
        let _: () = unsafe { msg_send![&*configuration, setCornerStyle: CAPSULE] };
        if filled {
            let destructive = self
                .ivars()
                .spec
                .borrow()
                .get("destructive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let background = if destructive {
                color(sel!(systemRedColor))
            } else {
                rgb(0x58, 0x65, 0xF2)
            };
            let _: () = unsafe { msg_send![&*configuration, setBaseBackgroundColor: &*background] };
            let _: () = unsafe {
                msg_send![&*configuration, setBaseForegroundColor: &*color(sel!(whiteColor))]
            };
        }
        let nothing: *const AnyObject = core::ptr::null();
        let button: Retained<AnyObject> = unsafe {
            msg_send![class!(UIButton), buttonWithConfiguration: &*configuration, primaryAction: nothing]
        };
        let _: () = unsafe {
            msg_send![&*button, addTarget: self, action: action, forControlEvents: TOUCH_UP_INSIDE]
        };
        activate(&[crate::runtime::ui::fixed(
            &anchor(&button, sel!(heightAnchor)),
            BUTTON_HEIGHT,
        )]);
        button
    }

    fn build(&self) {
        let spec = self.ivars().spec.borrow().clone();
        let view: Retained<AnyObject> = unsafe { msg_send![self, view] };
        let _: () =
            unsafe { msg_send![&*view, setBackgroundColor: &*color(sel!(systemBackgroundColor))] };
        let content = stack(&[]);
        let _: () = unsafe { msg_send![&*content, setAxis: VERTICAL_AXIS] };
        let _: () = unsafe { msg_send![&*content, setAlignment: STACK_CENTER] };
        let _: () = unsafe { msg_send![&*content, setSpacing: SPACING] };
        without_autoresizing(&content);
        let add = |child: &AnyObject| {
            let _: () = unsafe { msg_send![&*content, addArrangedSubview: child] };
        };
        let image = spec_text(&spec, "image");
        if !image.is_empty() {
            add(&image_loading(&image));
        }
        let icon = spec_text(&spec, "icon");
        if !icon.is_empty() {
            add(&icon_tile(&icon));
        }
        let title = label(
            &spec_text(&spec, "title"),
            &discord_font(20.0, unsafe { UIFontWeightBold }),
            &color(sel!(labelColor)),
        );
        add(&title);
        let subtitle = spec_text(&spec, "subtitle");
        if !subtitle.is_empty() {
            add(&label(
                &subtitle,
                &discord_font(13.0, unsafe { UIFontWeightMedium }),
                &color(sel!(secondaryLabelColor)),
            ));
            let _: () = unsafe {
                msg_send![&*content, setCustomSpacing: SUBTITLE_SPACING, afterView: &*title]
            };
        }
        let message = spec_text(&spec, "message");
        if !message.is_empty() {
            add(&label(
                &message,
                &discord_font(15.0, unsafe { UIFontWeightRegular }),
                &color(sel!(secondaryLabelColor)),
            ));
        }
        let details = spec
            .get("details")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let card = (!details.is_empty()).then(|| details_card(&details));
        if let Some(card) = &card {
            add(card);
        }
        let buttons = stack(&[
            self.button(&spec_text(&spec, "cancel"), false, sel!(cancelPressed)),
            self.button(&spec_text(&spec, "confirm"), true, sel!(confirmPressed)),
        ]);
        let _: () = unsafe { msg_send![&*buttons, setSpacing: ROW_SPACING] };
        let _: () = unsafe { msg_send![&*buttons, setDistribution: FILL_EQUALLY] };
        add(&buttons);
        let _: () = unsafe { msg_send![&*view, addSubview: &*content] };
        let safe: Retained<AnyObject> = unsafe { msg_send![&*view, safeAreaLayoutGuide] };
        let mut constraints = vec![
            equal(
                &anchor(&content, sel!(topAnchor)),
                &anchor(&safe, sel!(topAnchor)),
                SPACING * 2.0,
            ),
            equal(
                &anchor(&content, sel!(leadingAnchor)),
                &anchor(&safe, sel!(leadingAnchor)),
                SPACING,
            ),
            equal(
                &anchor(&content, sel!(trailingAnchor)),
                &anchor(&safe, sel!(trailingAnchor)),
                -SPACING,
            ),
            equal(
                &anchor(&buttons, sel!(widthAnchor)),
                &anchor(&content, sel!(widthAnchor)),
                0.0,
            ),
        ];
        if let Some(card) = &card {
            constraints.push(equal(
                &anchor(card, sel!(widthAnchor)),
                &anchor(&content, sel!(widthAnchor)),
                0.0,
            ));
        }
        activate(&constraints);
        self.ivars().stack.replace(Some(content));
    }

    fn fitting_height(&self, width: CGFloat) -> CGFloat {
        let _: () = unsafe { msg_send![self, loadViewIfNeeded] };
        let Some(content) = self.ivars().stack.borrow().clone() else {
            return 0.0;
        };
        let target = CGSize::new(width - SPACING * 2.0, 0.0);
        let size: CGSize = unsafe {
            msg_send![&*content, systemLayoutSizeFittingSize: target, withHorizontalFittingPriority: REQUIRED_PRIORITY, verticalFittingPriority: FITTING_PRIORITY]
        };
        size.height + SPACING * 3.0
    }
}

fn present(spec: Value, completion: Completion) {
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };
    let Some(top) = top_controller() else {
        completion.call((Bool::NO,));
        return;
    };
    let sheet = ConfirmSheet::create(spec, completion, marker);
    let _: () = unsafe { msg_send![&*sheet, setModalPresentationStyle: PAGE_SHEET] };
    let top_view: Retained<AnyObject> = unsafe { msg_send![&*top, view] };
    let bounds: objc2_core_foundation::CGRect = unsafe { msg_send![&*top_view, bounds] };
    let height = sheet.fitting_height(bounds.size.width);
    let resolver = RcBlock::new(move |context: core::ptr::NonNull<AnyObject>| -> CGFloat {
        let maximum: CGFloat = unsafe { msg_send![context.as_ref(), maximumDetentValue] };
        height.min(maximum)
    });
    let nothing: *const AnyObject = core::ptr::null();
    let detent: Retained<AnyObject> = unsafe {
        msg_send![class!(UISheetPresentationControllerDetent), customDetentWithIdentifier: nothing, resolver: &*resolver]
    };
    let presentation: Retained<AnyObject> =
        unsafe { msg_send![&*sheet, sheetPresentationController] };
    let detents = objc2_foundation::NSArray::from_retained_slice(&[detent]);
    let _: () = unsafe { msg_send![&*presentation, setDetents: &*detents] };
    let _: () = unsafe { msg_send![&*presentation, setPrefersGrabberVisible: true] };
    let _: () = unsafe { msg_send![&*presentation, setDelegate: &*sheet] };
    let _: () = unsafe {
        msg_send![&*top, presentViewController: &*sheet, animated: true, completion: nothing]
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralShowConfirm(
    spec: &NSDictionary,
    completion: &DynBlock<dyn Fn(Bool)>,
) -> Bool {
    let spec = json_value(spec);
    let completion = Sendable(completion.copy());
    DispatchQueue::main().exec_async(move || present(spec, completion.into_inner()));
    Bool::YES
}
