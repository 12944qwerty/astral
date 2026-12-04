#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Patch,
    Minor,
}

impl Level {
    pub fn from_flags(minor: bool, patch: bool) -> Result<Option<Level>, String> {
        match (minor, patch) {
            (true, true) => Err("pass --minor or --patch, not both".into()),
            (true, false) => Ok(Some(Level::Minor)),
            (false, true) => Ok(Some(Level::Patch)),
            (false, false) => Ok(None),
        }
    }
}

pub fn next(version: &str, level: Level) -> Result<String, String> {
    let parts: Vec<u64> = version
        .trim()
        .split('.')
        .map(|part| part.parse::<u64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("{version:?} is not a MAJOR.MINOR.PATCH version"))?;
    let [major, minor, patch] = parts[..] else {
        return Err(format!("{version:?} is not a MAJOR.MINOR.PATCH version"));
    };
    if major != 0 {
        return Err(format!(
            "{version} is past 0.x; astral stays on 0.MINOR.PATCH until 1.0"
        ));
    }
    Ok(match level {
        Level::Minor => format!("0.{}.0", minor + 1),
        Level::Patch => format!("0.{minor}.{}", patch + 1),
    })
}

pub fn replace_first_value(text: &str, from: usize, key: &str, value: &str) -> Option<String> {
    let needle = format!("\n{key} = \"");
    let start = text[from..].find(&needle)? + from + needle.len();
    let end = text[start..].find('"')? + start;
    Some(format!("{}{value}{}", &text[..start], &text[end..]))
}

pub fn first_value<'a>(text: &'a str, from: usize, key: &str) -> Option<&'a str> {
    let needle = format!("\n{key} = \"");
    let start = text[from..].find(&needle)? + from + needle.len();
    let end = text[start..].find('"')? + start;
    Some(&text[start..end])
}
