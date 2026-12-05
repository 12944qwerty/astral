use serde_json::{Value, json};

pub const PREFIX: &str = "astral.quote.";

pub fn identifier(channel: u64, message: u64) -> String {
    format!("{PREFIX}{channel}.{message}")
}

fn parse(identifier: &str) -> Option<(u64, u64)> {
    let (channel, message) = identifier.strip_prefix(PREFIX)?.split_once('.')?;
    let message = message.parse::<u64>().ok().filter(|message| *message != 0)?;
    Some((channel.parse().ok()?, message))
}

fn referenced(channel: &str, message: &str) -> Option<(String, String)> {
    let stored = crate::discord::cache::message(channel, message)?;
    let reference = stored.get("reference")?;
    let text = |key: &str| reference.get(key).and_then(Value::as_str).map(str::to_owned);
    Some((text("channel_id")?, text("message_id")?))
}

pub fn press(identifier: &str) -> bool {
    let Some((channel, message)) = parse(identifier) else {
        return false;
    };
    let channel = if channel == 0 {
        crate::wire::ids::current_channel()
    } else {
        channel
    };
    if channel == 0 {
        return false;
    }
    let Some((target_channel, target_message)) = referenced(&channel.to_string(), &message.to_string()) else {
        crate::app::host::log(&format!("Failed to find the replied message of {message}"));
        return false;
    };
    let link = crate::lua::host::api::channel_link(&target_channel, &target_message);
    crate::lua::host::platform_flag("openURL", &json!([link]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_round_trip_and_reject_junk() {
        assert_eq!(parse(&identifier(12, 34)), Some((12, 34)));
        assert_eq!(parse("astral.quote.0.34"), Some((0, 34)));
        assert_eq!(parse("astral.quote.12.0"), None);
        assert_eq!(parse("astral.quote.12"), None);
        assert_eq!(parse("astral.quote.1a.34"), None);
        assert_eq!(parse("astral.tap.12.34"), None);
    }
}
