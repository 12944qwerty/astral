use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::device;
use crate::files;
use crate::flags::environment;
use crate::repo;
use crate::vphone_client::{Client, DISCORD_BUNDLE_ID};
use crate::vphone_session;

const CONTAINERS: &str = "/var/containers/Bundle/Application";

pub fn jailbreak_root(client: &Client) -> Result<String, String> {
    client
        .names(CONTAINERS)
        .into_iter()
        .find(|name| name.starts_with(".jbroot-"))
        .map(|name| format!("{CONTAINERS}/{name}"))
        .ok_or_else(|| {
            "no roothide jailbreak root on the vphone; is the Irisin bootstrap installed?".into()
        })
}

fn staged() -> PathBuf {
    repo::path(&["packages", "ios", ".theos", "_", "var", "jb"])
}

fn tweak_files(tweaks: &str, resources: &str) -> Vec<(PathBuf, String)> {
    let libraries = staged().join("Library/MobileSubstrate/DynamicLibraries");
    let mut files = vec![
        (
            libraries.join("astral.dylib"),
            format!("{tweaks}/astral.dylib"),
        ),
        (
            libraries.join("astral.plist"),
            format!("{tweaks}/astral.plist"),
        ),
    ];
    let local = staged().join("usr/lib/astral");
    files::walk(&local, &|_| false, &mut |file| {
        let relative = file
            .strip_prefix(&local)
            .map(repo::text)
            .unwrap_or_default();
        files.push((file.to_path_buf(), format!("{resources}/{relative}")));
    });
    files
}

fn embedded_files(staged: &Path, bundle: &str) -> Vec<(PathBuf, String)> {
    let bundle = strip_private(bundle);
    let libraries = staged.join("Library/MobileSubstrate/DynamicLibraries");
    let mut files = vec![(
        libraries.join("astral.dylib"),
        format!("{bundle}/Frameworks/astral.dylib"),
    )];
    let local = staged.join("usr/lib/astral");
    files::walk(&local, &|_| false, &mut |file| {
        let relative = file
            .strip_prefix(&local)
            .map(repo::text)
            .unwrap_or_default();
        files.push((
            file.to_path_buf(),
            format!("{bundle}/astral.bundle/{relative}"),
        ));
    });
    files
}

const NATIVE_INPUTS: [&[&str]; 6] = [
    &["packages", "core"],
    &["packages", "ios", "sources"],
    &["packages", "ios", "native"],
    &["packages", "ios", "Makefile"],
    &["Cargo.toml"],
    &["Cargo.lock"],
];

fn native_fingerprint() -> String {
    let mut digest = Sha256::new();
    for parts in NATIVE_INPUTS {
        let root = repo::path(parts);
        let mut entries = Vec::new();
        files::walk(
            &root,
            &|path| path.ends_with("target") || path.ends_with("tests"),
            &mut |file| {
                if let Ok(metadata) = std::fs::metadata(file) {
                    let modified = metadata
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |time| time.as_nanos());
                    entries.push(format!("{}:{}:{modified}", file.display(), metadata.len()));
                }
            },
        );
        if root.is_file()
            && let Ok(metadata) = std::fs::metadata(&root)
        {
            entries.push(format!("{}:{}", root.display(), metadata.len()));
            entries.push(std::fs::read_to_string(&root).unwrap_or_default());
        }
        entries.sort();
        for entry in entries {
            digest.update(entry.as_bytes());
        }
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn fingerprint_path() -> PathBuf {
    PathBuf::from(environment("HOME")).join(".cache/astral/vphone-native.txt")
}

fn last_native_fingerprint() -> Option<String> {
    std::fs::read_to_string(fingerprint_path())
        .ok()
        .map(|text| text.trim().to_owned())
}

fn remember_native_fingerprint(fingerprint: &str) {
    if let Some(parent) = fingerprint_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(fingerprint_path(), fingerprint);
}

fn cache_path() -> PathBuf {
    PathBuf::from(environment("HOME")).join(".cache/astral/vphone-deploy.json")
}

fn hash(file: &Path) -> Result<String, String> {
    let data = std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(Sha256::digest(&data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn strip_private(path: &str) -> String {
    path.strip_prefix("/private").unwrap_or(path).to_owned()
}

fn list_remote(client: &Client, directory: &str, depth: usize, present: &mut BTreeSet<String>) {
    if depth > 6 {
        return;
    }
    for entry in client.list(directory).unwrap_or_default() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let full = format!("{directory}/{name}");
        match entry
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "directory" | "dir" => list_remote(client, &full, depth + 1, present),
            "link" => {}
            _ => {
                present.insert(strip_private(&full));
            }
        }
    }
}

fn sync(
    client: &Client,
    files: &[(PathBuf, String)],
    resources: &str,
    tweaks: &str,
) -> Result<(usize, usize, bool), String> {
    let mut cache: BTreeMap<String, String> = std::fs::read(cache_path())
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let mut present = BTreeSet::new();
    list_remote(client, resources, 0, &mut present);
    for name in client.names(tweaks) {
        present.insert(strip_private(&format!("{tweaks}/{name}")));
    }
    let mut wanted = BTreeSet::new();
    let (mut pushed, mut binary_changed) = (0, false);
    for (local, remote) in files {
        wanted.insert(remote.clone());
        let digest = hash(local)?;
        if cache.get(remote) == Some(&digest) && present.contains(&strip_private(remote)) {
            continue;
        }
        if remote.ends_with(".dylib") {
            client.try_call("files.remove", json!({"path": remote}));
        }
        client.push(local, remote)?;
        cache.insert(remote.clone(), digest);
        pushed += 1;
        if remote.starts_with(&format!("{tweaks}/")) {
            binary_changed = true;
        }
    }
    let mut removed = 0;
    let prefix = format!("{}/", strip_private(resources));
    for remote in present {
        if remote.starts_with(&prefix)
            && !wanted.contains(&remote)
            && client.call("files.remove", json!({"path": remote})).is_ok()
        {
            cache.remove(&remote);
            removed += 1;
        }
    }
    if let Some(parent) = cache_path().parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(cache_path(), serde_json::to_vec(&cache).unwrap_or_default())
        .map_err(|error| error.to_string())?;
    Ok((pushed, removed, binary_changed))
}

pub fn deploy(client: &Client) -> Result<(), String> {
    let started = Instant::now();
    let root = jailbreak_root(client)?;
    let bundle = client
        .app_info(DISCORD_BUNDLE_ID)
        .map_err(|error| format!("Discord is not installed on the vphone; run astral vphone discord --ipa <decrypted Discord.ipa>: {error}"))?
        .get("bundle_path")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let bundle = strip_private(&bundle);
    let embedded = client.exists(&format!("{bundle}/Frameworks"), "astral.dylib");
    let (tweaks, resources, files) = if embedded {
        let frameworks = format!("{bundle}/Frameworks");
        let resources = format!("{bundle}/astral.bundle");
        let files = embedded_files(&staged(), &bundle);
        (frameworks, resources, files)
    } else {
        if !client.exists(&format!("{root}/usr/lib"), "TweakLoader.dylib") {
            return Err(
                "ElleKit is not installed on the vphone; see the vphone section of the vphone skill"
                    .into(),
            );
        }
        let tweaks = format!("{root}/usr/lib/TweakInject");
        let resources = format!("{root}/usr/lib/astral");
        let files = tweak_files(&tweaks, &resources);
        (tweaks, resources, files)
    };
    let fingerprint = native_fingerprint();
    let built = staged().join("Library/MobileSubstrate/DynamicLibraries/astral.dylib");
    if built.exists() && last_native_fingerprint() == Some(fingerprint.clone()) {
        crate::stage::stage_resources(&staged().join("usr/lib/astral"))?;
        println!("native code unchanged; restaged resources only");
    } else {
        device::build_package()?;
        remember_native_fingerprint(&fingerprint);
    }
    let (pushed, removed, binary_changed) = sync(client, &files, &resources, &tweaks)?;
    let seconds = || started.elapsed().as_secs_f64();
    if pushed + removed > 0
        && !binary_changed
        && client.discord_running()
        && let Ok(reply) = crate::dev::reload_in_place()
    {
        println!(
            "deployed {} changed resource files and reloaded the theme and plugins in place ({reply}) in {:.1}s",
            pushed + removed,
            seconds()
        );
        return Ok(());
    }
    if pushed + removed == 0 && client.discord_running() {
        println!("nothing changed; Discord keeps running ({:.1}s)", seconds());
        return Ok(());
    }
    if vphone_session::save(client).is_ok() {
        println!("refreshed the saved login");
    }
    client.try_call("apps.terminate", json!({"bundle_id": DISCORD_BUNDLE_ID}));
    client.launch_when_stopped()?;
    println!(
        "deployed astral as an ElleKit tweak ({pushed} of {} files changed, {removed} removed) and relaunched Discord in {:.1}s",
        files.len(),
        seconds()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::embedded_files;

    #[test]
    fn embedded_deployment_targets_the_app_framework_and_resource_bundle() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "astral-vphone-deploy-{}-{nonce}",
            std::process::id()
        ));
        let staged = root.join("stage");
        let dylib = staged.join("Library/MobileSubstrate/DynamicLibraries/astral.dylib");
        let asset = staged.join("usr/lib/astral/assets/logo.svg");
        std::fs::create_dir_all(dylib.parent().unwrap()).unwrap();
        std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
        std::fs::write(&dylib, b"dylib").unwrap();
        std::fs::write(&asset, b"asset").unwrap();

        assert_eq!(
            embedded_files(&staged, "/private/Applications/Discord.app"),
            vec![
                (
                    dylib,
                    "/Applications/Discord.app/Frameworks/astral.dylib".into()
                ),
                (
                    asset,
                    "/Applications/Discord.app/astral.bundle/assets/logo.svg".into()
                ),
            ]
        );

        std::fs::remove_dir_all(root).unwrap();
    }
}
