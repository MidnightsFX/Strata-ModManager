//! User settings, stored as JSON in the app's data folder.

use serde::{Deserialize, Serialize};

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
    pub steamcmd_path: Option<String>,
    pub active_profile: Option<String>,
    pub sort_method: SortMethod,
    pub use_community_rules: bool,
    /// Arguments added to every launch.
    pub launch_args: String,
    /// Write the profile's mod list to the game whenever it is saved, not only on launch.
    pub apply_on_save: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            game_dir: None,
            workshop_dir: None,
            config_dir: None,
            steamcmd_path: None,
            active_profile: None,
            sort_method: SortMethod::Alphabetical,
            use_community_rules: true,
            launch_args: String::new(),
            apply_on_save: true,
        }
    }
}
