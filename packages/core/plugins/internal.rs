use std::path::{Path, PathBuf};

const FOLDER: &str = "internal";

struct InternalPlugin {
    identifier: &'static str,
    files: &'static [(&'static str, &'static [u8])],
}

const PLUGINS: &[InternalPlugin] = &[InternalPlugin {
    identifier: "astral.support-gate",
    files: &[
        ("manifest.toml", include_bytes!("../../addons/internal/support-gate/manifest.toml")),
        ("main.lua", include_bytes!("../../addons/internal/support-gate/main.lua")),
        (
            "i18n/en-US.toml",
            include_bytes!("../../addons/internal/support-gate/i18n/en-US.toml"),
        ),
    ],
}];

pub fn root_beside(plugins: &str) -> Option<PathBuf> {
    Path::new(plugins).parent().map(|parent| parent.join(FOLDER))
}

pub fn extract(root: &Path) -> Vec<String> {
    PLUGINS
        .iter()
        .filter_map(|plugin| {
            let directory = root.join(plugin.identifier);
            plugin
                .files
                .iter()
                .all(|(name, contents)| write_if_changed(&directory.join(name), contents))
                .then(|| directory.to_string_lossy().into_owned())
        })
        .collect()
}

fn write_if_changed(path: &Path, contents: &[u8]) -> bool {
    if std::fs::read(path).is_ok_and(|existing| existing == contents) {
        return true;
    }
    path.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_ok()) && std::fs::write(path, contents).is_ok()
}

#[cfg(test)]
mod tests {
    use super::{PLUGINS, extract, root_beside};

    #[test]
    fn internal_plugins_extract_beside_the_plugin_folder() {
        let base = std::env::temp_dir().join(format!("astral-internal-{}", std::process::id()));
        let root = root_beside(&base.join("plugins").to_string_lossy()).unwrap();
        let directories = extract(&root);
        assert_eq!(directories.len(), PLUGINS.len());
        assert!(root.join("astral.support-gate/manifest.toml").is_file());
        assert_eq!(extract(&root), directories);
        let _ = std::fs::remove_dir_all(base);
    }
}
