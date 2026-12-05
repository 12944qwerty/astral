use crate::lua::host::OVERLAY_ACTION_PREFIX;
use crate::settings::navigator;

const SLIDER_PREFIX: &str = "astral.slider.";
pub const INSERTED_SLIDER_PREFIX: &str = "astral.slide.";
const INSERTED_PREFIX: &str = "astral.tap.";
const MESSAGE_ACTION_PREFIX: &str = "astral.action.";
const TAG_PREFIX: &str = "astral.tag.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressable {
    Ignored,
    Slider,
    Navigator,
    Inserted,
    MessageAction,
}

pub fn pressable(identifier: &str) -> Pressable {
    if identifier.starts_with(crate::wire::profile_tabs::TAB_PREFIX) {
        Pressable::Inserted
    } else if identifier.starts_with(SLIDER_PREFIX) || identifier.starts_with(INSERTED_SLIDER_PREFIX) {
        Pressable::Slider
    } else if identifier.starts_with(INSERTED_PREFIX)
        || identifier.starts_with(TAG_PREFIX)
        || identifier.starts_with(OVERLAY_ACTION_PREFIX)
        || identifier.starts_with(super::toasts::PREFIX)
        || identifier.starts_with(super::phoenix_sheets::PREFIX)
        || identifier.starts_with(super::reply_jump::PREFIX)
    {
        Pressable::Inserted
    } else if identifier.starts_with(MESSAGE_ACTION_PREFIX) {
        Pressable::MessageAction
    } else if navigator::handles(identifier) {
        Pressable::Navigator
    } else {
        Pressable::Ignored
    }
}

pub fn press(identifier: &str) -> bool {
    match pressable(identifier) {
        Pressable::Navigator => {
            navigator::tap(identifier);
            true
        }
        Pressable::Inserted if identifier.starts_with(crate::wire::profile_tabs::TAB_PREFIX) => press_profile_tab(identifier),
        Pressable::Inserted if identifier.starts_with(super::toasts::PREFIX) => super::toasts::press(identifier),
        Pressable::Inserted if identifier.starts_with(super::phoenix_sheets::PREFIX) => super::phoenix_sheets::press(identifier),
        Pressable::Inserted if identifier.starts_with(super::reply_jump::PREFIX) => super::reply_jump::press(identifier),
        Pressable::Inserted if identifier.starts_with(TAG_PREFIX) => crate::lua::host::nodes::press_decoration(identifier),
        Pressable::Inserted if identifier.starts_with(OVERLAY_ACTION_PREFIX) => crate::lua::host::nodes::press_message_action(identifier),
        Pressable::Inserted => crate::lua::host::nodes::press_inserted_node(identifier),
        Pressable::MessageAction => crate::lua::host::nodes::press_message_action(identifier),
        Pressable::Slider => true,
        Pressable::Ignored => false,
    }
}

fn press_profile_tab(identifier: &str) -> bool {
    let pressed = crate::wire::profile_tabs::press(identifier);
    if pressed {
        crate::lua::host::platform("refreshDecorations", &serde_json::json!([]));
    }
    pressed
}
