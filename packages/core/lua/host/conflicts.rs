use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use crate::wire::abi::{
    AstralNodePatch, PATCH_BACKGROUND, PATCH_BORDER, PATCH_GRADIENT, PATCH_LABEL_COLOR, PATCH_LABEL_TEXT, PATCH_LABEL_TINT,
    PATCH_MARGIN, PATCH_OPACITY, PATCH_PADDING, PATCH_RADIUS, PATCH_SIZE_SCALE, PATCH_TEXT_COLOR, PATCH_TEXT_SCALE,
};

const MAX_PAIRS: usize = 256;
const MAX_TARGETS: usize = 8;

type Pair = (String, String);

static RECORDED: Mutex<BTreeMap<Pair, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

const VALUED_FIELDS: [(u32, &str); 13] = [
    (PATCH_BACKGROUND, "background"),
    (PATCH_RADIUS, "radius"),
    (PATCH_OPACITY, "opacity"),
    (PATCH_PADDING, "padding"),
    (PATCH_MARGIN, "margin"),
    (PATCH_BORDER, "border"),
    (PATCH_TEXT_COLOR, "text_color"),
    (PATCH_TEXT_SCALE, "text_scale"),
    (PATCH_GRADIENT, "gradient"),
    (PATCH_LABEL_TEXT, "label"),
    (PATCH_LABEL_COLOR, "label color"),
    (PATCH_LABEL_TINT, "label tint"),
    (PATCH_SIZE_SCALE, "size_scale"),
];

fn recorded() -> std::sync::MutexGuard<'static, BTreeMap<Pair, BTreeSet<String>>> {
    RECORDED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn record(first: &str, second: &str, target: &str) {
    if first == second {
        return;
    }
    let mut recorded = recorded();
    for pair in [(first.to_owned(), second.to_owned()), (second.to_owned(), first.to_owned())] {
        if !recorded.contains_key(&pair) && recorded.len() >= MAX_PAIRS {
            return;
        }
        let targets = recorded.entry(pair).or_default();
        if targets.len() < MAX_TARGETS {
            targets.insert(target.to_owned());
        }
    }
}

pub fn of(identifier: &str) -> Vec<(String, Vec<String>)> {
    recorded()
        .iter()
        .filter(|((owner, _), _)| owner == identifier)
        .map(|((_, other), targets)| (other.clone(), targets.iter().cloned().collect()))
        .collect()
}

pub fn forget(identifier: &str) {
    recorded().retain(|(owner, other), _| owner != identifier && other != identifier);
}

fn signature(patch: &AstralNodePatch, field: u32) -> Vec<u8> {
    let text = |value: f64| value.to_bits().to_le_bytes().to_vec();
    match field {
        PATCH_BACKGROUND => patch.background.to_le_bytes().to_vec(),
        PATCH_RADIUS => text(patch.radius),
        PATCH_OPACITY => text(patch.opacity),
        PATCH_PADDING => patch.padding.iter().flat_map(|side| side.to_bits().to_le_bytes()).collect(),
        PATCH_MARGIN => patch.margin.iter().flat_map(|side| side.to_bits().to_le_bytes()).collect(),
        PATCH_BORDER => [patch.border_color.to_le_bytes().to_vec(), text(patch.border_width)].concat(),
        PATCH_TEXT_COLOR => patch.text_color.to_le_bytes().to_vec(),
        PATCH_TEXT_SCALE => text(patch.text_scale),
        PATCH_GRADIENT => [
            text(patch.gradient_angle),
            patch.gradient_count.to_le_bytes().to_vec(),
            patch.gradient_stops.iter().flat_map(|stop| stop.to_le_bytes()).collect(),
        ]
        .concat(),
        PATCH_LABEL_TEXT => patch.label_text.iter().map(|character| *character as u8).collect(),
        PATCH_LABEL_COLOR => patch.label_color.to_le_bytes().to_vec(),
        PATCH_LABEL_TINT => patch.label_tint.to_le_bytes().to_vec(),
        PATCH_SIZE_SCALE => text(patch.size_scale),
        _ => Vec::new(),
    }
}

#[derive(Default)]
pub struct PatchOwners {
    owners: BTreeMap<u32, String>,
}

pub struct FieldSnapshot(Vec<(u32, Vec<u8>)>);

impl PatchOwners {
    pub fn snapshot(patch: &AstralNodePatch) -> FieldSnapshot {
        FieldSnapshot(VALUED_FIELDS.iter().map(|(field, _)| (*field, signature(patch, *field))).collect())
    }

    pub fn note(&mut self, before: &FieldSnapshot, after: &AstralNodePatch, plugin: &str, node: &str) {
        for ((field, name), (_, earlier)) in VALUED_FIELDS.iter().zip(&before.0) {
            if after.fields & field == 0 || signature(after, *field) == *earlier {
                continue;
            }
            if let Some(owner) = self.owners.get(field) {
                record(owner, plugin, &format!("ui.patch {node} {name}"));
            }
            self.owners.insert(*field, plugin.to_owned());
        }
    }
}
