use serde_json::{Map, Value};

const MARKER: &str = "marker";

struct Run {
    fields: Map<String, Value>,
    from: usize,
    to: usize,
    bytes: (usize, usize),
}

pub fn resolve_rich_text(value: &mut Value) {
    match value {
        Value::Object(item) => {
            if item
                .get("runs")
                .and_then(Value::as_array)
                .is_some_and(|runs| runs.iter().any(|run| run.get("start").is_some()))
            {
                resolve_item(item);
            }
            item.values_mut().for_each(resolve_rich_text);
        }
        Value::Array(items) => items.iter_mut().for_each(resolve_rich_text),
        _ => {}
    }
}

fn resolve_item(item: &mut Map<String, Value>) {
    let text = item.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    let runs: Vec<Run> = item["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|run| located(&text, run))
        .collect();
    let mut markers: Vec<(usize, usize)> = runs.iter().filter(|run| is_marker(run)).map(|run| (run.from, run.to)).collect();
    markers.sort_unstable();
    let shift = |position: usize| -> usize {
        markers
            .iter()
            .map(|&(from, to)| position.min(to).saturating_sub(from))
            .sum::<usize>()
    };
    let resolved: Vec<Value> = runs
        .iter()
        .filter(|run| !is_marker(run))
        .filter_map(|run| {
            let from = run.from - shift(run.from);
            let to = run.to - shift(run.to);
            (to > from).then(|| {
                let mut fields = run.fields.clone();
                fields.remove("start");
                fields.remove("length");
                fields.insert("from".into(), from.into());
                fields.insert("to".into(), to.into());
                Value::Object(fields)
            })
        })
        .collect();
    let mut removed: Vec<(usize, usize)> = runs.iter().filter(|run| is_marker(run)).map(|run| run.bytes).collect();
    removed.sort_unstable();
    item.insert("text".into(), without_ranges(&text, &removed).into());
    item.insert("runs".into(), Value::Array(resolved));
}

fn is_marker(run: &Run) -> bool {
    run.fields.get("style").and_then(Value::as_str) == Some(MARKER)
}

fn located(text: &str, run: &Value) -> Option<Run> {
    let fields = run.as_object()?.clone();
    let start = usize::try_from(fields.get("start")?.as_i64()?).ok()?.checked_sub(1)?;
    let length = usize::try_from(fields.get("length")?.as_i64()?).ok()?;
    let end = start.checked_add(length)?;
    if length == 0 || end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return None;
    }
    let from = utf16_length(&text[..start]);
    let to = from + utf16_length(&text[start..end]);
    Some(Run {
        fields,
        from,
        to,
        bytes: (start, end),
    })
}

fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn without_ranges(text: &str, ranges: &[(usize, usize)]) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut cursor = 0;
    for &(start, end) in ranges {
        if start > cursor {
            kept.push_str(&text[cursor..start]);
        }
        cursor = cursor.max(end);
    }
    kept.push_str(&text[cursor.min(text.len())..]);
    kept
}
