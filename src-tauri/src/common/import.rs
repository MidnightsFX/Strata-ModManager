//! Profiles of other mod managers that a game can copy in.

use super::game::GameId;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherProfile {
    pub manager: String,
    pub name: String,
    pub path: String,
    pub plugins: usize,
    /// Bytes an import copies.
    pub size: u64,
    /// Made by ValheimAutoTest for test runs (it leaves `valheim-autotest.txt` in the folder).
    pub test: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    pub game: GameId,
    pub path: String,
    pub name: String,
    pub manager: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedProfile {
    pub id: String,
    pub name: String,
    /// Mods that update from a source.
    pub managed: usize,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: Vec<ImportedProfile>,
    /// (name, why)
    pub failed: Vec<(String, String)>,
    /// The app's own first profile, never used, was put away in favour of the imports.
    pub replaced_starter: bool,
}

pub trait Importer {
    /// Other managers' profiles for this game that have not been imported yet.
    fn candidates(&self, app: &AppHandle) -> Vec<OtherProfile>;
    /// Imports them one after another; `progress` hears each one's position and name before it
    /// starts.
    fn import(&self, app: &AppHandle, items: &[ImportItem], progress: &dyn Fn(usize, &str)) -> ImportReport;
}
