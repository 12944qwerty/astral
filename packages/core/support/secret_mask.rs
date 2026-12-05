use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::RwLock;

const MIN_MASKED: usize = 4;
const MASK: &str = "[secret]";

static SECRETS: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

pub fn remember(value: &str) {
    if value.len() >= MIN_MASKED {
        SECRETS
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(value.to_owned());
    }
}

pub fn forget(value: &str) {
    SECRETS.write().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(value);
}

pub fn mask(text: &str) -> Cow<'_, str> {
    let secrets = SECRETS.read().unwrap_or_else(|poisoned| poisoned.into_inner());
    let found: Vec<&String> = secrets.iter().filter(|secret| text.contains(secret.as_str())).collect();
    if found.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut longest_first = found;
    longest_first.sort_by_key(|secret| core::cmp::Reverse(secret.len()));
    let mut masked = text.to_owned();
    for secret in longest_first {
        masked = masked.replace(secret.as_str(), MASK);
    }
    Cow::Owned(masked)
}

pub fn mask_bytes(text: &[u8]) -> Cow<'_, [u8]> {
    if SECRETS.read().unwrap_or_else(|poisoned| poisoned.into_inner()).is_empty() {
        return Cow::Borrowed(text);
    }
    match core::str::from_utf8(text) {
        Ok(text) => match mask(text) {
            Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
            Cow::Owned(masked) => Cow::Owned(masked.into_bytes()),
        },
        Err(_) => Cow::Borrowed(text),
    }
}
