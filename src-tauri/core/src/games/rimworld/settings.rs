//! User settings, stored as JSON in the app's data folder.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SortMethod {
    /// Rules first, then alphabetical by name.
    #[default]
    Alphabetical,
    /// Rules first, then keep the current order as far as the rules allow.
    KeepOrder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Overrides for detected paths. Empty or missing means "detect".
    pub game_dir: Option<String>,
    pub workshop_dir: Option<String>,
    pub config_dir: Option<String>,
    pub active_profile: Option<String>,
    pub sort_method: SortMethod,
    pub use_community_rules: bool,
    /// Arguments added to every launch.
    pub launch_args: String,
    /// Write the profile's mod list to the game whenever it is saved, not only on launch.
    pub apply_on_save: bool,
    /// Mods whose "not marked for this game version" warning the user dismissed: lowercase
    /// package id → the game version (e.g. "1.7") it was dismissed for. The warning comes back
    /// when the game moves to another version.
    pub version_warnings_dismissed: BTreeMap<String, String>,
    /// Mod sources the user turned off, by id.
    pub disabled_sources: Vec<String>,
}

impl Settings {
    /// Whether the version warning of the mod with `package_id` is dismissed for `game_version`.
    pub fn version_warning_dismissed(&self, package_id: &str, game_version: &str) -> bool {
        self.version_warnings_dismissed.get(&package_id.to_lowercase()).is_some_and(|v| v == game_version)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            game_dir: None,
            workshop_dir: None,
            config_dir: None,
            active_profile: None,
            sort_method: SortMethod::Alphabetical,
            use_community_rules: true,
            launch_args: String::new(),
            apply_on_save: true,
            version_warnings_dismissed: BTreeMap::new(),
            disabled_sources: Vec::new(),
        }
    }
}
