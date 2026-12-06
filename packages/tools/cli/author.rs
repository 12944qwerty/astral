use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::{
    create, dev, lua_icons, lua_permissions, plugin_tests, sdk_files, signing, third_party,
};

pub const USAGE: &str = "usage: astral-dev <command>
  create [--template decorator|sheet|command|interceptor] [--name <name>] [--author <name>] [--dir <directory>] <id like you.my-plugin>
  test [<plugin folder> ...]       run each plugin's tests/*.lua against astral's Pluto
  lint [<plugin folder> ...]       compile every module and check permissions, res:// images and settings.toml
  sdk                              install the LuaLS library and Pluto plugin for your editor
  settings types <plugin folder> [--stdout]
                                   LuaLS types for astral.settings.get from the plugin's settings.toml
  editor settings | folder <file> | save <file> | push|test|lint <file>
                                   what the VS Code extension runs: LuaLS settings as JSON, and plugin actions by file
  keygen [<repo dir>]              write repo-signing.pem and repo-signing.pub
  sign [--key <pem>] [<repo dir>]  compile and sign every addon in the repo, then index.toml
  link --url <index.toml URL> [--public <pub>] [--name <name>]
  status | push <folder> | watch <folder> | eval <id> <lua> | logs [-f] | restart | network ...
                                   talk to a device with Developer mode on (set DEVICE)";

const DEVICE_COMMANDS: [&str; 13] = [
    "status", "push", "watch", "eval", "logs", "restart", "network", "host", "enable", "disable",
    "theme", "pair", "backup",
];

fn folders(arguments: &[String]) -> Vec<PathBuf> {
    if arguments.is_empty() {
        return vec![PathBuf::from(".")];
    }
    arguments.iter().map(PathBuf::from).collect()
}

fn name_of(folder: &Path) -> String {
    signing::read_manifest(folder)
        .map_or_else(|_| folder.display().to_string(), |manifest| manifest.id)
}

fn test(arguments: &[String]) -> Result<(), String> {
    for folder in folders(arguments) {
        let count = plugin_tests::run_folder(&folder)?;
        println!("{}: {count} test files passed", name_of(&folder));
    }
    Ok(())
}

fn compile_problems(folder: &Path) -> Result<Vec<String>, String> {
    let manifest = signing::read_manifest(folder)?;
    let mut problems = Vec::new();
    for module in signing::plugin_modules(folder)? {
        let source =
            std::fs::read(folder.join(&module)).map_err(|error| format!("{module}: {error}"))?;
        if let Err(error) = signing::compile_lua(&format!("={}/{module}", manifest.id), &source) {
            problems.push(error);
        }
    }
    Ok(problems)
}

fn lint_folder(
    folder: &Path,
    map: &std::collections::BTreeMap<String, String>,
    images: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let manifest = signing::read_manifest(folder)?;
    let declared: BTreeSet<String> = manifest.permissions.iter().cloned().collect();
    let mut source = String::new();
    lua_permissions::plugin_sources(folder, &mut source)?;
    let mut problems = compile_problems(folder)?;
    problems.extend(crate::settings_schema::folder_problems(folder)?);
    for (call, needed) in lua_permissions::missing_permissions(map, &declared, &source) {
        problems.push(format!(
            "{call} needs \"{needed}\" in manifest.toml permissions"
        ));
    }
    for image in lua_icons::unknown_images(images, &source) {
        problems.push(format!("res://{image} is not one of Phoenix's images"));
    }
    Ok(problems
        .into_iter()
        .map(|problem| format!("{}: {problem}", manifest.id))
        .collect())
}

fn lint(arguments: &[String]) -> Result<(), String> {
    let map = lua_permissions::parse_map(sdk_files::PERMISSIONS)?;
    let images: BTreeSet<String> = sdk_files::RES_IMAGES.lines().map(str::to_owned).collect();
    let mut problems = Vec::new();
    for folder in folders(arguments) {
        problems.extend(lint_folder(&folder, &map, &images)?);
    }
    if problems.is_empty() {
        println!("no problems");
        return Ok(());
    }
    Err(problems.join("\n"))
}

fn create(arguments: &[String]) -> Result<(), String> {
    let mut forwarded = arguments.to_vec();
    let has_directory = arguments
        .iter()
        .any(|argument| argument == "--dir" || argument.starts_with("--dir="));
    if let Some(id) = arguments.last().filter(|_| !has_directory) {
        let slug = id.rsplit('.').next().unwrap_or(id);
        forwarded.splice(0..0, ["--dir".to_owned(), slug.to_owned()]);
    }
    if !arguments
        .iter()
        .any(|argument| argument == "--author" || argument.starts_with("--author="))
    {
        forwarded.splice(0..0, ["--author".to_owned(), author_name()]);
    }
    create::run(&forwarded)
}

fn author_name() -> String {
    std::process::Command::new("git")
        .args(["config", "user.name"])
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "you".into())
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let Some((command, rest)) = arguments.split_first() else {
        return Err(USAGE.into());
    };
    match command.as_str() {
        "create" => create(rest),
        "test" => test(rest),
        "lint" => lint(rest),
        "sdk" => create::sdk(&["install".to_owned()]),
        "editor" => crate::editor::run(rest),
        "settings" => crate::settings_schema::run(rest),
        "keygen" | "sign" | "link" => {
            let mut forwarded = vec![command.clone()];
            forwarded.extend_from_slice(rest);
            third_party::run(&forwarded)
        }
        name if DEVICE_COMMANDS.contains(&name) => dev::run(arguments),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
