//! A BepInEx game's settings, stored as `<app data>/<game id>/settings.json`.

use super::game::LaunchOptions;
use crate::sources::SourceConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Overrides for detected folders. Empty or missing means "detect".
    pub game_dir: Option<String>,
    pub server_dir: Option<String>,
    pub active_profile: Option<String>,
    /// Launch options every profile starts from.
    pub launch: LaunchOptions,
    /// Package indexes besides the built-in ones.
    pub sources: Vec<SourceConfig>,
    /// Mod sources the user turned off, by id: package indexes and Nexus Mods.
    pub disabled_sources: Vec<String>,
    /// Folders scanned for locally built mods.
    pub local_folders: Vec<String>,
    pub show_nsfw: bool,
    pub show_deprecated: bool,
}
