use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::device;
use crate::files;
use crate::flags::environment;
use crate::repo;
use crate::vphone_client::{Client, DISCORD_BUNDLE_ID};
use crate::vphone_session;
use crate::vphone_ssh;

const CONTAINERS: &str = "/var/containers/Bundle/Application";
const REMOTE_DEB: &str = "/var/mobile/Documents/astral.deb";
const VPHONE: &str = "vphone";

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

fn roothide_deb() -> Result<PathBuf, String> {
    files::newest(&repo::path(&[
        "packages",
        "ios",
        "packages",
        "*_iphoneos-arm64e.deb",
    ]))
    .ok_or_else(|| "no roothide astral .deb; build packages/ios first".into())
}

fn hash(file: &Path) -> Result<String, String> {
    let data = std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(Sha256::digest(&data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn installed_path() -> PathBuf {
    PathBuf::from(environment("HOME")).join(".cache/astral/vphone-deb.txt")
}

fn last_installed() -> Option<String> {
    std::fs::read_to_string(installed_path())
        .ok()
        .map(|text| text.trim().to_owned())
}

fn remember_installed(digest: &str) {
    if let Some(parent) = installed_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(installed_path(), digest);
}

fn strip_private(path: &str) -> String {
    path.strip_prefix("/private").unwrap_or(path).to_owned()
}

fn discord_bundle(client: &Client) -> Result<String, String> {
    let info = client
        .app_info(DISCORD_BUNDLE_ID)
        .map_err(|error| format!("Discord is not installed on the vphone; run astral vphone discord --ipa <decrypted Discord.ipa>: {error}"))?;
    Ok(strip_private(
        info.get("bundle_path")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ))
}

fn install_deb(root: &str, deb: &Path) -> Result<(), String> {
    vphone_ssh::copy(VPHONE, deb, REMOTE_DEB)?;
    let command = format!(
        "{} -i {REMOTE_DEB}; status=$?; rm -f {REMOTE_DEB}; exit $status",
        vphone_ssh::shell_quote(&format!("{root}/usr/bin/dpkg"))
    );
    vphone_ssh::run(VPHONE, &command, true).map(|_| ())
}

pub fn deploy(client: &Client) -> Result<(), String> {
    let started = Instant::now();
    let root = jailbreak_root(client)?;
    let bundle = discord_bundle(client)?;
    if client.exists(&format!("{bundle}/Frameworks"), "astral.dylib") {
        return Err(
            "Discord on the vphone is a sideloaded astral build; install stock Discord with astral vphone discord --ipa <decrypted Discord.ipa> so the deb is the only astral"
                .into(),
        );
    }
    if !client.exists(&format!("{root}/usr/lib"), "TweakLoader.dylib") {
        return Err(
            "ElleKit is not installed on the vphone; see the vphone section of the vphone skill"
                .into(),
        );
    }
    device::build_package()?;
    let deb = roothide_deb()?;
    let digest = hash(&deb)?;
    let seconds = || started.elapsed().as_secs_f64();
    if last_installed().as_deref() == Some(digest.as_str()) && client.discord_running() {
        println!("nothing changed; Discord keeps running ({:.1}s)", seconds());
        return Ok(());
    }
    install_deb(&root, &deb)?;
    remember_installed(&digest);
    if vphone_session::save(client).is_ok() {
        println!("refreshed the saved login");
    }
    client.try_call(
        "apps.terminate",
        serde_json::json!({"bundle_id": DISCORD_BUNDLE_ID}),
    );
    client.launch_when_stopped()?;
    println!(
        "installed {} with dpkg and relaunched Discord in {:.1}s",
        deb.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        seconds()
    );
    Ok(())
}
