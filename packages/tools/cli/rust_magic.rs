use std::sync::LazyLock;

use regex::Regex;

use crate::repo;

const DECODER_PREFIXES: [&str; 3] = ["parse", "from_", "decode"];

static STRING_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""(?:[^"\\]|\\.)*"|b'(?:[^'\\]|\\.)'|'(?:[^'\\]|\\.)'"#).expect("string pattern")
});
static FUNCTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bfn (\w+)").expect("function pattern"));
static COMPARISON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^\w.])[=!]=\s*-?(?:0x[0-9a-fA-F_]+|[3-9]|\d{2,})\b")
        .expect("comparison pattern")
});
static MATCH_ARM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s+-?(?:0x[0-9a-fA-F_]+|[3-9]|\d{2,})(?:\s*\|\s*-?(?:0x[0-9a-fA-F_]+|\d+))*(?:\s+if .*)?\s*=>")
        .expect("arm pattern")
});

pub struct Finding {
    pub line: usize,
    pub text: String,
}

fn without_strings(line: &str) -> String {
    STRING_LITERAL.replace_all(line, "\"\"").into_owned()
}

fn is_declaration(code: &str) -> bool {
    let trimmed = code.trim_start();
    [
        "const ",
        "static ",
        "pub const ",
        "pub static ",
        "pub(crate) const ",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix))
}

pub fn findings(source: &str) -> Vec<Finding> {
    let mut current = String::new();
    let mut found = Vec::new();
    for (index, line) in source.lines().enumerate() {
        if line.trim_start().starts_with("mod tests") {
            break;
        }
        if let Some(name) = FUNCTION.captures(line) {
            current = name[1].to_owned();
        }
        if DECODER_PREFIXES
            .iter()
            .any(|prefix| current.starts_with(prefix))
        {
            continue;
        }
        let code = without_strings(line);
        if is_declaration(&code) {
            continue;
        }
        if COMPARISON.is_match(&code) || MATCH_ARM.is_match(&code) {
            found.push(Finding {
                line: index + 1,
                text: line.trim().to_owned(),
            });
        }
    }
    found
}

pub fn check(files: &[String]) -> Result<(), String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| !file.contains("/tests/")) {
        let source = repo::read(&repo::path(&[file]))?;
        for finding in findings(&source) {
            problems.push(format!(
                "{file}:{}: name this number with a const or an enum: {}",
                finding.line, finding.text
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("rust magic numbers:\n{}", problems.join("\n")))
    }
}

pub fn check_all() -> Result<(), String> {
    check(&repo::tracked_files(&[
        "packages/core/*.rs",
        "packages/tools/*.rs",
    ])?)
}
