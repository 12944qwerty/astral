use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::flags::Flags;
use crate::ipa_archive::{Ipa, text};
use crate::macho;

const FIRST_PHOENIX_MAJOR: u64 = 357;
const PRIVACY_SUFFIX: &str = "UsageDescription";
const USAGE: &str = "usage: astral feed app-source --source <app-repo.json> [--template <app-repo.toml>] [--ipa <astral.ipa> --url <download URL> [--date <ISO date>] [--description <text>]]";
const SOURCE_OWN_KEYS: [&str; 2] = ["apps", "news"];
const APP_OWN_KEYS: [&str; 2] = ["versions", "appPermissions"];

#[derive(Debug, PartialEq)]
pub struct IpaFacts {
    pub version: String,
    pub build: String,
    pub minimum_os: String,
    pub size: u64,
    pub entitlements: BTreeSet<String>,
    pub privacy: BTreeMap<String, String>,
}

pub fn ipa_facts(path: &Path) -> Result<IpaFacts, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .len();
    let mut ipa = Ipa::open(path)?;
    let app = ipa.app()?;
    let info = ipa.info(&app)?;
    let executable = text(&info, "CFBundleExecutable");
    let binary = ipa.read(&format!("{app}{executable}"))?;
    let entitlements = macho::entitlement_dictionary(&binary)
        .map(|values| values.keys().cloned().collect())
        .unwrap_or_default();
    let privacy = info
        .iter()
        .filter(|(key, _)| key.ends_with(PRIVACY_SUFFIX))
        .filter_map(|(key, value)| value.as_string().map(|text| (key.clone(), text.to_owned())))
        .collect();
    Ok(IpaFacts {
        version: text(&info, "CFBundleShortVersionString"),
        build: text(&info, "CFBundleVersion"),
        minimum_os: text(&info, "MinimumOSVersion"),
        size,
        entitlements,
        privacy,
    })
}

fn merged_permissions(current: Option<&Value>, facts: &IpaFacts) -> Value {
    let mut entitlements: BTreeSet<String> = current
        .and_then(|permissions| permissions.get("entitlements"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    entitlements.extend(facts.entitlements.iter().cloned());
    let mut privacy: BTreeMap<String, String> = current
        .and_then(|permissions| permissions.get("privacy"))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| value.as_str().map(|text| (key.clone(), text.to_owned())))
        .collect();
    privacy.extend(facts.privacy.clone());
    json!({ "entitlements": entitlements, "privacy": privacy })
}

fn ships_phoenix(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u64>().ok())
        .is_some_and(|major| major >= FIRST_PHOENIX_MAJOR)
}

pub fn add_version(
    source: &mut Value,
    facts: &IpaFacts,
    url: &str,
    date: &str,
    description: &str,
) -> Result<(), String> {
    if !ships_phoenix(&facts.version) {
        return Err(format!(
            "Discord {} does not ship Phoenix; astral needs {FIRST_PHOENIX_MAJOR} or newer",
            facts.version
        ));
    }
    let app = source
        .get_mut("apps")
        .and_then(Value::as_array_mut)
        .and_then(|apps| apps.first_mut())
        .and_then(Value::as_object_mut)
        .ok_or("the source has no apps")?;
    let mut entry = Map::new();
    entry.insert("version".into(), json!(facts.version));
    entry.insert("buildVersion".into(), json!(facts.build));
    entry.insert("date".into(), json!(date));
    entry.insert("size".into(), json!(facts.size));
    entry.insert("downloadURL".into(), json!(url));
    entry.insert("localizedDescription".into(), json!(description));
    if !facts.minimum_os.is_empty() {
        entry.insert("minOSVersion".into(), json!(facts.minimum_os));
    }
    let permissions = merged_permissions(app.get("appPermissions"), facts);
    app.insert("appPermissions".into(), permissions);
    app.insert("versions".into(), json!([Value::Object(entry)]));
    Ok(())
}

pub fn sync_metadata(source: &mut Value, template: &Value) -> Result<(), String> {
    let (Some(source_object), Some(template_object)) =
        (source.as_object_mut(), template.as_object())
    else {
        return Err("the source and template must be JSON objects".into());
    };
    for (key, value) in template_object
        .iter()
        .filter(|(key, _)| !SOURCE_OWN_KEYS.contains(&key.as_str()))
    {
        source_object.insert(key.clone(), value.clone());
    }
    let template_app = template
        .get("apps")
        .and_then(Value::as_array)
        .and_then(|apps| apps.first())
        .and_then(Value::as_object)
        .ok_or("the template has no apps")?;
    let app = source
        .get_mut("apps")
        .and_then(Value::as_array_mut)
        .and_then(|apps| apps.first_mut())
        .and_then(Value::as_object_mut)
        .ok_or("the source has no apps")?;
    for (key, value) in template_app
        .iter()
        .filter(|(key, _)| !APP_OWN_KEYS.contains(&key.as_str()))
    {
        app.insert(key.clone(), value.clone());
    }
    Ok(())
}

fn read_json(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("{path}: {error}"))
}

fn read_template(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let table: toml::Table = toml::from_str(&text).map_err(|error| format!("{path}: {error}"))?;
    serde_json::to_value(table).map_err(|error| format!("{path}: {error}"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let [command, rest @ ..] = arguments else {
        return Err(USAGE.into());
    };
    if command != "app-source" {
        return Err(USAGE.into());
    }
    let flags = Flags::new("feed app-source")
        .string("source", "")
        .string("template", "")
        .string("ipa", "")
        .string("url", "")
        .string("date", "")
        .string("description", "")
        .parse(rest)?;
    let (source_path, template, ipa, url) = (
        flags.get("source"),
        flags.get("template"),
        flags.get("ipa"),
        flags.get("url"),
    );
    if source_path.is_empty()
        || (template.is_empty() && ipa.is_empty())
        || ipa.is_empty() != url.is_empty()
    {
        return Err(USAGE.into());
    }
    let template = (!template.is_empty())
        .then(|| read_template(&template).map(|value| (template, value)))
        .transpose()?;
    let mut source = match (&template, Path::new(&source_path).exists()) {
        (Some((_, value)), false) => value.clone(),
        _ => read_json(&source_path)?,
    };
    if let Some((template, value)) = &template {
        sync_metadata(&mut source, value)?;
        println!("synced metadata from {template} into {source_path}");
    }
    if !ipa.is_empty() {
        let (date, description) = (flags.get("date"), flags.get("description"));
        let facts = ipa_facts(Path::new(&ipa))?;
        add_version(&mut source, &facts, &url, &date, &description)?;
        println!("added {} ({}) to {source_path}", facts.version, facts.build);
    }
    let rendered = serde_json::to_string_pretty(&source).map_err(|error| error.to_string())?;
    std::fs::write(&source_path, rendered + "\n").map_err(|error| format!("{source_path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::sync_metadata;
    use serde_json::json;

    #[test]
    fn template_metadata_replaces_the_live_source_but_keeps_its_versions() {
        let mut live = json!({
            "name": "old", "iconURL": "old.png", "news": ["kept"],
            "apps": [{"iconURL": "old.png", "versions": [{"version": "1"}], "appPermissions": {"privacy": {"a": "b"}}}],
        });
        let template = json!({
            "name": "new", "iconURL": "new.png", "news": [],
            "apps": [{"iconURL": "new.png", "versions": [], "appPermissions": {}}],
        });
        sync_metadata(&mut live, &template).unwrap();
        assert_eq!(live["name"], "new");
        assert_eq!(live["iconURL"], "new.png");
        assert_eq!(live["news"], json!(["kept"]));
        assert_eq!(live["apps"][0]["iconURL"], "new.png");
        assert_eq!(live["apps"][0]["versions"], json!([{"version": "1"}]));
        assert_eq!(
            live["apps"][0]["appPermissions"],
            json!({"privacy": {"a": "b"}})
        );
    }
}
