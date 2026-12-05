use crate::flags::Flags;
use crate::repo;

const NATIVE_SOURCES: &str = "packages/android/native";
const NATIVE_KOTLIN: &str = "packages/android/module/src/main/kotlin/app/astral/android/Native.kt";
const EXPORT_PREFIX: &str = "pub extern \"system\" fn Java_app_astral_android_Native_";
const KOTLIN_KEYWORDS: [&str; 28] = [
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];
const OBJECT_RETURNS: [(&str, &str); 2] = [
    ("networkBegin", "NetworkExchange.Decision?"),
    ("networkFinish", "NetworkExchange.Plain?"),
];

#[derive(Debug)]
pub struct Export {
    pub name: String,
    pub parameters: Vec<(String, String)>,
    pub returns: Option<String>,
}

fn base_type(rust: &str) -> &str {
    let rust = rust.trim();
    let rust = rust.rsplit("::").next().unwrap_or(rust);
    rust.split('<').next().unwrap_or(rust).trim()
}

pub fn parameter_type(rust: &str) -> Result<&'static str, String> {
    Ok(match base_type(rust) {
        "JString" => "String?",
        "JObjectArray" => "Array<String>?",
        "JByteArray" => "ByteArray?",
        "JDoubleArray" => "DoubleArray?",
        "JClass" => "Class<*>?",
        "JObject" => "Any?",
        "jint" => "Int",
        "jlong" => "Long",
        "jboolean" => "Boolean",
        "jdouble" => "Double",
        "jfloat" => "Float",
        other => return Err(format!("no Kotlin type for the JNI parameter type {other}")),
    })
}

pub fn return_type(name: &str, rust: &str) -> Result<String, String> {
    if let Some((_, kotlin)) = OBJECT_RETURNS.iter().find(|(export, _)| *export == name) {
        return Ok((*kotlin).to_owned());
    }
    Ok(match base_type(rust) {
        "jstring" => "String?",
        "jbyteArray" => "ByteArray?",
        "jdoubleArray" => "DoubleArray?",
        "jobjectArray" => "Array<String>?",
        "jobject" => "Any?",
        "jint" => "Int",
        "jlong" => "Long",
        "jboolean" => "Boolean",
        "jdouble" => "Double",
        "jfloat" => "Float",
        other => return Err(format!("{name} returns {other}, which has no Kotlin type")),
    }
    .to_owned())
}

pub fn camel_case(name: &str) -> String {
    let mut words = name
        .trim_start_matches('_')
        .split('_')
        .filter(|word| !word.is_empty());
    let mut result = words.next().unwrap_or("value").to_owned();
    for word in words {
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            result.extend(first.to_uppercase());
            result.push_str(characters.as_str());
        }
    }
    result
}

fn closing_parenthesis(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_parameters(list: &str) -> Vec<(String, String)> {
    list.split(',')
        .map(str::trim)
        .filter(|parameter| !parameter.is_empty())
        .filter_map(|parameter| parameter.split_once(':'))
        .map(|(pattern, rust)| {
            (
                pattern.trim().trim_start_matches("mut ").trim().to_owned(),
                rust.trim().to_owned(),
            )
        })
        .collect()
}

fn export_at(source: &str) -> Result<Export, String> {
    let name: String = source
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    let open = source
        .find('(')
        .ok_or_else(|| format!("{name} has no parameter list"))?;
    let close = open
        + closing_parenthesis(&source[open..])
            .ok_or_else(|| format!("{name} has an unclosed parameter list"))?;
    let mut parameters = split_parameters(&source[open + 1..close])
        .into_iter()
        .peekable();
    if parameters
        .next_if(|(_, rust)| base_type(rust) == "JNIEnv")
        .is_none()
    {
        return Err(format!("{name} does not take JNIEnv first"));
    }
    parameters.next_if(|(_, rust)| base_type(rust) == "JClass");
    let mut kotlin = Vec::new();
    for (index, (pattern, rust)) in parameters.enumerate() {
        let label = if pattern.trim_start_matches('_').is_empty() {
            format!("unused{index}")
        } else {
            camel_case(&pattern)
        };
        if KOTLIN_KEYWORDS.contains(&label.as_str()) {
            return Err(format!(
                "{name} names a parameter {label}, a Kotlin keyword; rename it"
            ));
        }
        kotlin.push((label, parameter_type(&rust)?.to_owned()));
    }
    let tail = source[close + 1..].trim_start();
    let returns = match tail.strip_prefix("->") {
        Some(rest) => Some(return_type(
            &name,
            rest.split('{').next().unwrap_or_default(),
        )?),
        None => None,
    };
    Ok(Export {
        name,
        parameters: kotlin,
        returns,
    })
}

pub fn exports(source: &str) -> Result<Vec<Export>, String> {
    source
        .match_indices(EXPORT_PREFIX)
        .map(|(index, _)| export_at(&source[index + EXPORT_PREFIX.len()..]))
        .collect()
}

pub fn render(exports: &[Export]) -> String {
    let mut lines = vec![
        "package app.astral.android".to_owned(),
        String::new(),
        "object Native {".to_owned(),
    ];
    for export in exports {
        let parameters: Vec<String> = export
            .parameters
            .iter()
            .map(|(name, kotlin)| format!("{name}: {kotlin}"))
            .collect();
        let returns = export
            .returns
            .as_ref()
            .map(|kotlin| format!(": {kotlin}"))
            .unwrap_or_default();
        lines.push(format!(
            "    @JvmStatic external fun {}({}){returns}",
            export.name,
            parameters.join(", ")
        ));
    }
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

pub fn generated() -> Result<String, String> {
    let directory = repo::path(&[NATIVE_SOURCES]);
    let mut files: Vec<_> = std::fs::read_dir(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect();
    files.sort();
    let mut all = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        all.extend(exports(&source).map_err(|error| format!("{}: {error}", file.display()))?);
    }
    all.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(render(&all))
}

pub fn check() -> Result<(), String> {
    let current = std::fs::read_to_string(repo::path(&[NATIVE_KOTLIN])).unwrap_or_default();
    if current == generated()? {
        return Ok(());
    }
    Err(format!("{NATIVE_KOTLIN} is stale: run cargo astral jni"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("jni").boolean("check").parse(arguments)?;
    if flags.flag("check") {
        return check();
    }
    let path = repo::path(&[NATIVE_KOTLIN]);
    std::fs::write(&path, generated()?).map_err(|error| format!("{}: {error}", path.display()))
}
