use crate::flags::Flags;

const USAGE: &str = "usage: astral toml get <file> <dotted.key> [--default <text>]";

fn lookup<'a>(value: &'a toml::Value, key: &str) -> Option<&'a toml::Value> {
    key.split('.')
        .try_fold(value, |current, part| current.get(part))
}

fn text(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn get(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("toml get")
        .string("default", "")
        .parse(arguments)?;
    let [file, key] = flags.rest.as_slice() else {
        return Err(USAGE.into());
    };
    let found = std::fs::read_to_string(file)
        .ok()
        .and_then(|source| source.parse::<toml::Table>().ok())
        .map(toml::Value::Table)
        .and_then(|document| lookup(&document, key).map(text));
    println!("{}", found.unwrap_or_else(|| flags.get("default")));
    Ok(())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    match arguments.first().map(String::as_str) {
        Some("get") => get(&arguments[1..]),
        _ => Err(USAGE.into()),
    }
}
