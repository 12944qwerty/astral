use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use crate::diagnostics::locate::{self, AstralImageView};

static TABLE: RwLock<Option<HashMap<Box<str>, u16>>> = RwLock::new(None);

enum Seen {
    Once(u16),
    Conflict,
}

pub fn install(entries: impl IntoIterator<Item = (String, u16)>) -> usize {
    let mut seen: HashMap<Box<str>, Seen> = HashMap::new();
    for (name, number) in entries {
        if name.is_empty() {
            continue;
        }
        seen.entry(name.into_boxed_str())
            .and_modify(|current| {
                if !matches!(current, Seen::Once(first) if *first == number) {
                    *current = Seen::Conflict;
                }
            })
            .or_insert(Seen::Once(number));
    }
    let table: HashMap<Box<str>, u16> = seen
        .into_iter()
        .filter_map(|(name, seen)| match seen {
            Seen::Once(number) => Some((name, number)),
            Seen::Conflict => None,
        })
        .collect();
    let count = table.len();
    if count > 0 {
        *TABLE.write().unwrap_or_else(PoisonError::into_inner) = Some(table);
    }
    count
}

pub fn number(name: &str) -> Option<u16> {
    TABLE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(name)
        .copied()
}

pub fn loaded() -> bool {
    TABLE.read().unwrap_or_else(PoisonError::into_inner).is_some()
}

pub fn matching(filter: &str) -> Vec<(String, u16)> {
    let table = TABLE.read().unwrap_or_else(PoisonError::into_inner);
    let mut found: Vec<(String, u16)> = table
        .iter()
        .flatten()
        .filter(|(name, _)| name.contains(filter))
        .map(|(name, number)| (name.to_string(), *number))
        .collect();
    found.sort();
    found
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_host_names_resolve_image(view: *const AstralImageView) -> usize {
    let Some(view) = (unsafe { view.as_ref() }) else { return 0 };
    install(locate::host_names(view))
}
