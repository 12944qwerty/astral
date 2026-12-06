use std::path::{Path, PathBuf};

use regex::Regex;

use crate::flags::{Flags, environment};
use crate::repo;

const TEST_STRINGS: &str = include_str!("../templates/strings.lua");

pub struct Template {
    pub name: &'static str,
    main: &'static str,
    test: &'static str,
    strings: &'static str,
    permissions: &'static [&'static str],
}

macro_rules! template {
    ($name:literal, $permissions:expr) => {
        Template {
            name: $name,
            main: include_str!(concat!("../templates/", $name, "/main.lua")),
            test: include_str!(concat!("../templates/", $name, "/test.lua")),
            strings: include_str!(concat!("../templates/", $name, "/en-US.toml")),
            permissions: $permissions,
        }
    };
}

pub const TEMPLATES: [Template; 4] = [
    template!("decorator", &[]),
    template!("sheet", &["ui.dialogs"]),
    template!("command", &["commands"]),
    template!("interceptor", &["net.discord"]),
];

const USAGE: &str = "usage: astral create [--template decorator|sheet|command|interceptor] [--name <name>] [--author <name>] [--dir <directory>] <id like astral.my-plugin>";

pub fn template(name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|template| template.name == name)
}

pub fn files(
    template: &Template,
    id: &str,
    slug: &str,
    name: &str,
    author: &str,
) -> Vec<(String, String)> {
    let fill = |text: &str| text.replace("SLUG", slug).replace("NAME", name);
    vec![
        (
            "manifest.toml".to_owned(),
            manifest(id, name, author, template.permissions),
        ),
        ("main.lua".to_owned(), fill(template.main)),
        ("i18n/en-US.toml".to_owned(), fill(template.strings)),
        (
            format!("tests/{slug}-test.lua"),
            format!("{TEST_STRINGS}{}", fill(template.test)),
        ),
    ]
}

pub fn manifest(id: &str, name: &str, author: &str, permissions: &[&str]) -> String {
    format!(
        "id = {id:?}\nname = {name:?}\ndescription = \"Describe what {name} does in one sentence.\"\nversion = \"0.0.1\"\nmin_api_version = \"0.0.0\"\nicon = \"IconPuzzle\"\nmain = \"main.lua\"\npermissions = {permissions:?}\n\n[[authors]]\nname = {author:?}\n"
    )
}

pub fn sdk_directory() -> PathBuf {
    let data = environment("XDG_DATA_HOME");
    if data.is_empty() {
        PathBuf::from(environment("HOME")).join(".local/share/astral/sdk")
    } else {
        PathBuf::from(data).join("astral/sdk")
    }
}

pub fn install_sdk() -> Result<PathBuf, String> {
    let target = sdk_directory();
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    }
    for (relative, contents) in crate::sdk_files::FILES {
        let path = target.join(relative);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        std::fs::write(&path, contents).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(target)
}

pub fn sdk(arguments: &[String]) -> Result<(), String> {
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["enums"] => return crate::lua_enums::sync_sdk(false),
        ["enums", "--check"] => return crate::lua_enums::sync_sdk(true),
        ["install"] => {}
        ["discord-types", rest @ ..] => {
            return crate::discord_types::generate(
                &rest
                    .iter()
                    .map(|text| (*text).to_owned())
                    .collect::<Vec<_>>(),
            );
        }
        _ => {
            return Err(
                "usage: astral sdk <install|enums [--check]|discord-types <openapi.json>>".into(),
            );
        }
    }
    let target = install_sdk()?;
    println!(
        "installed the astral SDK in {}\nadd {:?} to workspace.library in your .luarc.json, or point Lua.workspace.userThirdParty at {:?}",
        target.display(),
        repo::text(&target.join("library")),
        repo::text(target.parent().unwrap_or(Path::new("/")))
    );
    Ok(())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("create")
        .string("name", "")
        .string("author", "adrian")
        .string("dir", "")
        .string("template", "decorator")
        .parse(arguments)?;
    let chosen = template(&flags.get("template")).ok_or(USAGE)?;
    let pattern = Regex::new(r"^[a-z0-9]+(\.[a-z0-9-]+)+$").expect("pattern");
    let [id] = flags.rest.as_slice() else {
        return Err(USAGE.into());
    };
    if !pattern.is_match(id) {
        return Err(USAGE.into());
    }
    let slug = id.rsplit('.').next().unwrap_or(id);
    let mut name = flags.get("name");
    if name.is_empty() {
        name = slug
            .split('-')
            .map(|word| {
                let mut characters = word.chars();
                characters
                    .next()
                    .map(|first| first.to_uppercase().chain(characters).collect())
                    .unwrap_or_default()
            })
            .collect::<Vec<String>>()
            .join(" ");
    }
    let in_repository = flags.get("dir").is_empty();
    let folder = if in_repository {
        repo::path(&["packages", "addons", "plugins", slug])
    } else {
        PathBuf::from(flags.get("dir"))
    };
    if folder.exists() {
        return Err(format!("{} already exists", folder.display()));
    }
    let mut created = files(chosen, id, slug, &name, &flags.get("author"));
    if !in_repository {
        let sdk = install_sdk()?;
        created.push((
            ".luarc.json".to_owned(),
            format!(
                "{{\n\t\"$schema\": \"https://raw.githubusercontent.com/LuaLS/vscode-lua/master/setting/schema.json\",\n\t\"runtime.version\": \"Lua 5.4\",\n\t\"runtime.plugin\": {:?},\n\t\"runtime.nonstandardSymbol\": [\"!=\", \"+=\", \"-=\", \"*=\", \"/=\", \"%=\", \"//=\", \"^=\", \"|=\", \"&=\", \"<<=\", \">>=\", \"continue\"],\n\t\"workspace.library\": [{:?}],\n\t\"workspace.ignoreDir\": [\"tests\"],\n\t\"diagnostics.globals\": [\"astral\", \"arg\"]\n}}\n",
                repo::text(&sdk.join("pluto.lua")),
                repo::text(&sdk.join("library"))
            ),
        ));
    }
    for (path, contents) in created {
        let target = folder.join(path);
        std::fs::create_dir_all(target.parent().unwrap_or(Path::new("/")))
            .map_err(|error| error.to_string())?;
        std::fs::write(target, contents).map_err(|error| error.to_string())?;
    }
    println!("created {}", folder.display());
    if in_repository {
        println!("next: astral test, then astral sign");
    }
    Ok(())
}
