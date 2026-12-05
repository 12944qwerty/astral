use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::files;
use crate::repo;
use crate::sdk_files;

const LIBRARY_PREFIX: &str = "library/";
const EXAMPLES_PER_FUNCTION: usize = 2;
const EXAMPLE_LINES: usize = 6;
const STYLE: &str = "body{font:15px/1.55 -apple-system,system-ui,sans-serif;max-width:880px;margin:2rem auto;padding:0 1rem;color:#1d1d1f;background:#fff}\
a{color:#6b4fd8}code,pre{font:13px ui-monospace,Menlo,monospace}pre{background:#f5f5f7;padding:.75rem;border-radius:8px;overflow:auto}\
h2{margin-top:2.2rem;border-top:1px solid #e5e5ea;padding-top:1rem}.muted{color:#6e6e73}table{border-collapse:collapse;width:100%}\
td{border-top:1px solid #e5e5ea;padding:.35rem .5rem;vertical-align:top}\
@media(prefers-color-scheme:dark){body{background:#111;color:#f2f2f7}pre{background:#1c1c1e}td,h2{border-color:#2c2c2e}a{color:#a996ff}}";

#[derive(Default)]
struct Doc {
    description: Vec<String>,
    params: Vec<(String, String)>,
    returns: Vec<String>,
}

struct Function {
    name: String,
    arguments: String,
    doc: Doc,
}

struct Class {
    name: String,
    description: Vec<String>,
    fields: Vec<(String, String)>,
}

#[derive(Default)]
struct Reference {
    functions: BTreeMap<String, Vec<Function>>,
    classes: Vec<Class>,
}

struct Example {
    plugin: String,
    snippet: String,
}

fn split_first_word(text: &str) -> (String, String) {
    let text = text.trim();
    match text.split_once(char::is_whitespace) {
        Some((head, rest)) => (head.to_owned(), rest.trim().to_owned()),
        None => (text.to_owned(), String::new()),
    }
}

fn read_doc(block: &[String]) -> Doc {
    let mut doc = Doc::default();
    for line in block {
        if let Some(param) = line.strip_prefix("@param ") {
            doc.params.push(split_first_word(param));
        } else if let Some(returned) = line.strip_prefix("@return ") {
            doc.returns.push(returned.trim().to_owned());
        } else if !line.starts_with('@') && !line.trim().is_empty() {
            doc.description.push(line.trim().to_owned());
        }
    }
    doc
}

fn namespace_of(name: &str) -> String {
    name.rfind(['.', ':'])
        .map_or_else(|| "globals".to_owned(), |end| name[..end].to_owned())
}

fn parse_function(line: &str, block: &[String]) -> Option<Function> {
    let declaration = line
        .strip_prefix("function ")?
        .trim_end()
        .strip_suffix("end")?
        .trim();
    let (name, arguments) = declaration.split_once('(')?;
    Some(Function {
        name: name.trim().to_owned(),
        arguments: arguments.trim_end_matches(')').to_owned(),
        doc: read_doc(block),
    })
}

fn parse(source: &str, reference: &mut Reference) {
    let mut block: Vec<String> = Vec::new();
    let mut class: Option<Class> = None;
    for line in source.lines() {
        if let Some(comment) = line.strip_prefix("---") {
            if let Some(name) = comment.strip_prefix("@class ") {
                reference.classes.extend(class.take());
                let (name, _) = split_first_word(name);
                class = Some(Class {
                    name,
                    description: read_doc(&block).description,
                    fields: Vec::new(),
                });
                block.clear();
            } else if let (Some(field), Some(open)) =
                (comment.strip_prefix("@field "), class.as_mut())
            {
                open.fields.push(split_first_word(field));
            } else if !comment.starts_with("@meta") {
                block.push(comment.trim_start_matches(' ').to_owned());
            }
            continue;
        }
        reference.classes.extend(class.take());
        if let Some(function) = parse_function(line, &block) {
            reference
                .functions
                .entry(namespace_of(&function.name))
                .or_default()
                .push(function);
        }
        block.clear();
    }
    reference.classes.extend(class);
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn slug(namespace: &str) -> String {
    namespace.replace([':', '.'], "-")
}

fn lua_sources(folder: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    files::walk(folder, &|_| false, &mut |path| {
        if path.extension().is_some_and(|extension| extension == "lua")
            && !path.components().any(|part| part.as_os_str() == "tests")
        {
            sources.push(path.to_path_buf());
        }
    });
    sources.sort();
    sources
}

fn plugin_sources() -> Result<Vec<(String, String)>, String> {
    let mut sources = Vec::new();
    for folder in repo::plugin_folders()? {
        let plugin = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        for path in lua_sources(&folder) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                sources.push((plugin.clone(), text));
            }
        }
    }
    Ok(sources)
}

fn examples_of(name: &str, sources: &[(String, String)]) -> Vec<Example> {
    let call = format!("{name}(");
    let mut examples: Vec<Example> = Vec::new();
    for (plugin, text) in sources {
        if examples.len() == EXAMPLES_PER_FUNCTION {
            break;
        }
        if examples.iter().any(|example| &example.plugin == plugin) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        let Some(start) = lines.iter().position(|line| line.contains(&call)) else {
            continue;
        };
        let snippet = lines[start..lines.len().min(start + EXAMPLE_LINES)].join("\n");
        examples.push(Example {
            plugin: plugin.clone(),
            snippet: dedent(&snippet),
        });
    }
    examples
}

fn dedent(snippet: &str) -> String {
    let indent = snippet
        .lines()
        .next()
        .map_or(0, |line| line.len() - line.trim_start().len());
    snippet
        .lines()
        .map(|line| {
            line.get(indent.min(line.len() - line.trim_start().len())..)
                .unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{} · astral SDK</title><style>{STYLE}</style></head><body><p><a href=\"index.html\">astral SDK</a></p>{body}</body></html>\n",
        escape(title)
    )
}

fn function_section(function: &Function, sources: &[(String, String)]) -> String {
    let mut html = format!(
        "<h2 id=\"{}\"><code>{}({})</code></h2>",
        escape(&function.name),
        escape(&function.name),
        escape(&function.arguments)
    );
    for line in &function.doc.description {
        let _ = write!(html, "<p>{}</p>", escape(line));
    }
    if !function.doc.params.is_empty() {
        html.push_str("<table>");
        for (name, kind) in &function.doc.params {
            let _ = write!(
                html,
                "<tr><td><code>{}</code></td><td><code>{}</code></td></tr>",
                escape(name),
                escape(kind)
            );
        }
        html.push_str("</table>");
    }
    for returned in &function.doc.returns {
        let _ = write!(
            html,
            "<p class=\"muted\">Returns <code>{}</code></p>",
            escape(returned)
        );
    }
    for example in examples_of(&function.name, sources) {
        let _ = write!(
            html,
            "<p class=\"muted\">From {}:</p><pre>{}</pre>",
            escape(&example.plugin),
            escape(&example.snippet)
        );
    }
    html
}

fn namespace_page(namespace: &str, functions: &[Function], sources: &[(String, String)]) -> String {
    let mut body = format!("<h1><code>{}</code></h1><ul>", escape(namespace));
    for function in functions {
        let _ = write!(
            body,
            "<li><a href=\"#{0}\"><code>{0}</code></a></li>",
            escape(&function.name)
        );
    }
    body.push_str("</ul>");
    for function in functions {
        body.push_str(&function_section(function, sources));
    }
    page(namespace, &body)
}

fn types_page(classes: &[Class]) -> String {
    let mut body = "<h1>Types</h1>".to_owned();
    for class in classes {
        let _ = write!(
            body,
            "<h2 id=\"{0}\"><code>{0}</code></h2>",
            escape(&class.name)
        );
        for line in &class.description {
            let _ = write!(body, "<p>{}</p>", escape(line));
        }
        if class.fields.is_empty() {
            continue;
        }
        body.push_str("<table>");
        for (name, detail) in &class.fields {
            let _ = write!(
                body,
                "<tr><td><code>{}</code></td><td><code>{}</code></td></tr>",
                escape(name),
                escape(detail)
            );
        }
        body.push_str("</table>");
    }
    page("Types", &body)
}

fn index_page(reference: &Reference) -> String {
    let mut body = "<h1>astral SDK</h1><p>Every function and type a plugin can use, generated from the SDK annotations, with examples taken from the marketplace plugins.</p><h2>Namespaces</h2><ul>".to_owned();
    for (namespace, functions) in &reference.functions {
        let _ = write!(
            body,
            "<li><a href=\"{}.html\"><code>{}</code></a> <span class=\"muted\">{} functions</span></li>",
            slug(namespace),
            escape(namespace),
            functions.len()
        );
    }
    let _ = write!(
        body,
        "</ul><h2><a href=\"types.html\">Types</a></h2><p class=\"muted\">{} classes</p>",
        reference.classes.len()
    );
    page("astral SDK", &body)
}

fn reference() -> Reference {
    let mut reference = Reference::default();
    for (path, source) in sdk_files::FILES {
        if path.starts_with(LIBRARY_PREFIX) {
            parse(source, &mut reference);
        }
    }
    reference
        .classes
        .sort_by(|left, right| left.name.cmp(&right.name));
    reference
}

fn write(path: &Path, html: &str) -> Result<(), String> {
    std::fs::write(path, html).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn build(output: &Path) -> Result<usize, String> {
    let reference = reference();
    let sources = plugin_sources()?;
    std::fs::create_dir_all(output).map_err(|error| format!("{}: {error}", output.display()))?;
    write(&output.join("index.html"), &index_page(&reference))?;
    write(&output.join("types.html"), &types_page(&reference.classes))?;
    for (namespace, functions) in &reference.functions {
        write(
            &output.join(format!("{}.html", slug(namespace))),
            &namespace_page(namespace, functions, &sources),
        )?;
    }
    Ok(reference.functions.values().map(Vec::len).sum())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let [output] = arguments else {
        return Err("usage: astral docs-site <output directory>".into());
    };
    let count = build(Path::new(output))?;
    println!("wrote {count} functions to {output}");
    Ok(())
}
