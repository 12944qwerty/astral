use crate::flags::Flags;
use crate::repo;

const NATIVE_SOURCES: &str = "packages/android/native/src";
const NATIVE_JAVA: &str = "packages/android/module/src/main/java/app/astral/android/Native.java";
const EXPORT_PREFIX: &str = "pub extern \"system\" fn Java_app_astral_android_Native_";
const JAVA_KEYWORDS: [&str; 50] = [
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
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
        "JString" => "String",
        "JObjectArray" => "String[]",
        "JByteArray" => "byte[]",
        "JDoubleArray" => "double[]",
        "JClass" => "Class<?>",
        "JObject" => "Object",
        "jint" => "int",
        "jlong" => "long",
        "jboolean" => "boolean",
        "jdouble" => "double",
        "jfloat" => "float",
        other => return Err(format!("no Java type for the JNI parameter type {other}")),
    })
}

pub fn return_type(name: &str, rust: &str) -> Result<&'static str, String> {
    Ok(match base_type(rust) {
        "jstring" => "String",
        "jbyteArray" => "byte[]",
        "jdoubleArray" => "double[]",
        "jobjectArray" => "String[]",
        "jobject" => "Object",
        "jint" => "int",
        "jlong" => "long",
        "jboolean" => "boolean",
        "jdouble" => "double",
        "jfloat" => "float",
        other => return Err(format!("{name} returns {other}, which has no Java type")),
    })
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
    let mut java = Vec::new();
    for (index, (pattern, rust)) in parameters.enumerate() {
        let label = if pattern.trim_start_matches('_').is_empty() {
            format!("unused{index}")
        } else {
            camel_case(&pattern)
        };
        if JAVA_KEYWORDS.contains(&label.as_str()) {
            return Err(format!(
                "{name} names a parameter {label}, a Java keyword; rename it"
            ));
        }
        java.push((label, parameter_type(&rust)?.to_owned()));
    }
    let tail = source[close + 1..].trim_start();
    let returns = match tail.strip_prefix("->") {
        Some(rest) => {
            Some(return_type(&name, rest.split('{').next().unwrap_or_default())?.to_owned())
        }
        None => None,
    };
    Ok(Export {
        name,
        parameters: java,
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
        "package app.astral.android;".to_owned(),
        String::new(),
        "final class Native {".to_owned(),
        "    private Native() {}".to_owned(),
        String::new(),
    ];
    for export in exports {
        let parameters: Vec<String> = export
            .parameters
            .iter()
            .map(|(name, java)| format!("{java} {name}"))
            .collect();
        lines.push(format!(
            "    static native {} {}({});",
            export.returns.as_deref().unwrap_or("void"),
            export.name,
            parameters.join(", ")
        ));
    }
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.join(
        "
",
    )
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
    let current = std::fs::read_to_string(repo::path(&[NATIVE_JAVA])).unwrap_or_default();
    if current == generated()? {
        return Ok(());
    }
    Err(format!("{NATIVE_JAVA} is stale: run cargo astral jni"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("jni").boolean("check").parse(arguments)?;
    if flags.flag("check") {
        return check();
    }
    let path = repo::path(&[NATIVE_JAVA]);
    std::fs::write(&path, generated()?).map_err(|error| format!("{}: {error}", path.display()))
}
