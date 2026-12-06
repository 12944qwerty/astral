const ADDON_PATHS: [&str; 2] = ["packages/addons/", "packages/catalog/"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Contribution {
    #[default]
    None,
    AddonsOnly,
    Outside,
}

impl Contribution {
    pub fn with_path(self, path: &str) -> Self {
        match (self, is_addon_path(path)) {
            (Self::Outside, _) | (_, false) => Self::Outside,
            (_, true) => Self::AddonsOnly,
        }
    }

    pub fn addon_developer(self) -> bool {
        self == Self::AddonsOnly
    }

    pub fn contributor(self) -> bool {
        self == Self::Outside
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub contribution: Contribution,
    pub sponsor: bool,
    pub answers: u64,
}

pub fn is_addon_path(path: &str) -> bool {
    ADDON_PATHS.iter().any(|prefix| path.starts_with(prefix))
}

pub fn classify<'a>(paths: impl IntoIterator<Item = &'a str>) -> Contribution {
    paths
        .into_iter()
        .fold(Contribution::None, Contribution::with_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_merged_gives_no_role() {
        assert_eq!(classify([]), Contribution::None);
    }

    #[test]
    fn addon_and_catalog_changes_give_addon_developer() {
        let found = classify([
            "packages/addons/plugins/quote-card/main.lua",
            "packages/catalog/index.toml",
        ]);
        assert!(found.addon_developer());
        assert!(!found.contributor());
    }

    #[test]
    fn any_change_outside_addons_gives_contributor() {
        let found = classify(["packages/addons/plugins/a/main.lua", "packages/core/lib.rs"]);
        assert!(found.contributor());
        assert!(!found.addon_developer());
        assert_eq!(found.with_path("packages/addons/b"), Contribution::Outside);
    }

    #[test]
    fn lookalike_prefixes_are_outside() {
        assert_eq!(classify(["packages/addons-tools/x"]), Contribution::Outside);
        assert_eq!(classify(["README.md"]), Contribution::Outside);
    }
}
