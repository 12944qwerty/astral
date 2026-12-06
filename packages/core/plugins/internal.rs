use std::path::{Path, PathBuf};

const FOLDER: &str = "internal";

struct InternalPlugin {
    identifier: &'static str,
    files: &'static [(&'static str, &'static [u8])],
}

macro_rules! internal_file {
    ($plugin:literal, $name:literal) => {
        ($name, include_bytes!(concat!("../../addons/internal/", $plugin, "/", $name)))
    };
}

const PLUGINS: &[InternalPlugin] = &[
    InternalPlugin {
        identifier: "astral.support-gate",
        files: &[
            internal_file!("support-gate", "manifest.toml"),
            internal_file!("support-gate", "main.lua"),
            internal_file!("support-gate", "main.luac"),
            internal_file!("support-gate", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.debug",
        files: &[
            internal_file!("debug", "manifest.toml"),
            internal_file!("debug", "main.lua"),
            internal_file!("debug", "main.luac"),
            internal_file!("debug", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.app-icons",
        files: &[
            internal_file!("app-icons", "manifest.toml"),
            internal_file!("app-icons", "main.lua"),
            internal_file!("app-icons", "main.luac"),
            internal_file!("app-icons", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.cutout",
        files: &[
            internal_file!("cutout", "manifest.toml"),
            internal_file!("cutout", "main.lua"),
            internal_file!("cutout", "main.luac"),
            internal_file!("cutout", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.network-inspector",
        files: &[
            internal_file!("network-inspector", "manifest.toml"),
            internal_file!("network-inspector", "main.lua"),
            internal_file!("network-inspector", "main.luac"),
            internal_file!("network-inspector", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.badges",
        files: &[
            internal_file!("badges", "manifest.toml"),
            internal_file!("badges", "main.lua"),
            internal_file!("badges", "main.luac"),
            internal_file!("badges", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.storage-guard",
        files: &[
            internal_file!("storage-guard", "manifest.toml"),
            internal_file!("storage-guard", "main.lua"),
            internal_file!("storage-guard", "main.luac"),
            internal_file!("storage-guard", "i18n/en-US.toml"),
        ],
    },
    InternalPlugin {
        identifier: "astral.design",
        files: &[
            internal_file!("design", "manifest.toml"),
            internal_file!("design", "main.lua"),
            internal_file!("design", "main.luac"),
            internal_file!("design", "i18n/en-US.toml"),
        ],
    },
];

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
        assert!(root.join("astral.debug/main.luac").is_file());
        assert_eq!(extract(&root), directories);
        let _ = std::fs::remove_dir_all(base);
    }
}
