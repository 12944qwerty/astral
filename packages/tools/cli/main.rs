use std::process::ExitCode;

use astral_tools::{
    android, android_compat, api_diff, apt_repo, avd, bench_lua, bump, check, compat, create, dev,
    device, docs_site, doctor, feed, fuzz, i18n, ios_package, ios_sdk, ipa, jni_bindings, lint,
    mcp, palette, pgo, pluto, readme, release, release_notes, render, sideload, signing, stage,
    stand_in, test, third_party, toml_get, vphone,
};

type Run = fn(&[String]) -> Result<(), String>;

const COMMANDS: &[(&str, &str, Run)] = &[
    (
        "android",
        "android <build|deploy|download> ...",
        android::run,
    ),
    ("api", "api diff [--base <ref>]", api_diff::run),
    (
        "android-compat",
        "android-compat (--channel <stable|beta|alpha> | --apk <Discord.apk> [--apk <split.apk> ...]) [--results android-compat.toml] [--report android-compat.md]",
        android_compat::run,
    ),
    (
        "android-core",
        "android-core [--ndk <directory>] [--output <directory>]",
        android::core,
    ),
    (
        "avd",
        "avd <boot|stop|status|discord|deploy|launch|screenshot|open|tap|settings|logs> ...",
        avd::run,
    ),
    (
        "apt-repo",
        "apt-repo <repo directory with debs/>",
        apt_repo::run,
    ),
    ("bench", "bench [captured batch ...]", fuzz::bench),
    ("docs-site", "docs-site <output directory>", docs_site::run),
    (
        "bench-lua",
        "bench-lua [--runs N] [--write]",
        bench_lua::run,
    ),
    (
        "build-ipa",
        "build-ipa --ipa <decrypted Discord.ipa> [--deb <astral.deb>] [--output <astral.ipa>]",
        ipa::run,
    ),
    ("check", "check [--staged] [file ...]", check::run),
    (
        "extension",
        "extension --output <directory> [--bundle-id <host bundle id>]",
        ipa::extension,
    ),
    ("bump", "bump [--minor] <addon folder> ...", bump::run),
    (
        "release",
        "release [--minor | --patch] [--dry-run]",
        release::run,
    ),
    (
        "release-notes",
        "release-notes [--since <tag>]",
        release_notes::run,
    ),
    (
        "compat",
        "compat --ipa <decrypted Discord.ipa> [--channel stable] [--baseline compat.toml] [--results compat.toml] [--report report.md]",
        compat::run,
    ),
    (
        "create",
        "create [--template decorator|sheet|command|interceptor] [--name <name>] [--author <name>] [--dir <directory>] <id>",
        create::run,
    ),
    ("deploy", "deploy [--device <udid>]", device::deploy),
    (
        "dev",
        "dev <status|push|watch|eval|logs|theme|backup> ...",
        dev::run,
    ),
    ("doctor", "doctor", doctor::run),
    (
        "feed",
        "feed app-source --source <app-repo.json> [--template <app-repo.toml>] --ipa <astral.ipa> --url <download URL> [--date <ISO date>] [--description <text>]",
        feed::run,
    ),
    ("format", "format", lint::format),
    (
        "i18n",
        "i18n import <unbound i18n dir> <plugin i18n dir> [--keys A,B]",
        i18n::run,
    ),
    (
        "fuzz",
        "fuzz [--seconds 60] [--corpus <directory>]",
        fuzz::fuzz,
    ),
    ("lint", "lint [--only rust,lua,native]", lint::run),
    ("mcp", "mcp", mcp::run),
    (
        "toml",
        "toml get <file> <dotted.key> [--default <text>]",
        toml_get::run,
    ),
    ("pgo", "pgo [--output <profdata>]", pgo::run),
    ("pluto", "pluto update [--tag <tag>] [--check]", pluto::run),
    ("build-deb", "build-deb [--suffix <text>]", ios_package::run),
    (
        "open-settings",
        "open-settings [--device <udid>] [row]",
        device::open_settings,
    ),
    (
        "palette",
        "palette semantic --source <generated-definitions.tsx> --origin <description> [--output <toml>]",
        palette::run,
    ),
    (
        "prepare-ios",
        "prepare-ios [--directory <directory>]",
        ios_sdk::run,
    ),
    ("readme", "readme [--check]", readme::run),
    (
        "render",
        "render <sheet|toast> <spec.json|-> [--output <png>] [--width 390] [--scale 2] [--font <ttf>] [--mono <ttf>] [--offline]",
        render::run,
    ),
    ("replay", "replay <plugin>... <capture>", fuzz::replay),
    (
        "sdk",
        "sdk <install|enums [--check]|discord-types <openapi.json>>",
        create::sdk,
    ),
    (
        "sideload",
        "sideload --ipa <IPA> --bundle-id <id> [--device <udid>] [--profile <mobileprovision>]",
        sideload::run,
    ),
    ("jni", "jni [--check]", jni_bindings::run),
    ("sign", "sign [--key <pem>]", signing::run),
    (
        "repo",
        "repo <keygen [<dir>] | sign [--key <pem>] [<dir>] | link --url <index.toml URL> [--public <pub>] [--name <name>]>",
        third_party::run,
    ),
    ("stage", "stage [--catalog] <directory>", stage::run),
    ("stand-in", "stand-in [--plugin <folder>]", stand_in::run),
    (
        "test",
        "test [--only rust,lua,native] [--phoenix <PhoenixFatClient>]",
        test::run,
    ),
    (
        "vphone",
        "vphone <boot|status|install|launch|shell|push|pull|deploy> ...",
        vphone::run,
    ),
    (
        "wire-dump",
        "wire-dump [--device <udid>] <output directory>",
        device::wire_dump,
    ),
];

fn usage() -> ExitCode {
    let mut lines = vec!["usage: astral <command>".to_owned()];
    lines.extend(COMMANDS.iter().map(|(_, usage, _)| format!("  {usage}")));
    eprintln!("{}", lines.join("\n"));
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(name) = arguments.first() else {
        return usage();
    };
    let Some((_, _, run)) = COMMANDS.iter().find(|(command, _, _)| command == name) else {
        return usage();
    };
    match run(&arguments[1..]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("astral {name}: {error}");
            ExitCode::FAILURE
        }
    }
}
