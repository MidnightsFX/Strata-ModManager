//! Data shared between the backend modules and sent to the UI.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Every installed mod, looked up by the id the game uses.
#[derive(Debug, Default)]
pub struct Catalog {
    pub mods: Vec<ModInfo>,
    index: HashMap<String, usize>,
}

impl Catalog {
    pub fn new(mods: Vec<ModInfo>) -> Self {
        let index = mods.iter().enumerate().map(|(i, m)| (m.id.clone(), i)).collect();
        Catalog { mods, index }
    }

    pub fn get(&self, id: &str) -> Option<&ModInfo> {
        self.index.get(id).map(|i| &self.mods[*i])
    }

    /// Finds an installed mod by package id, accepting the `_steam` variant.
    pub fn find(&self, package_id: &str) -> Option<&ModInfo> {
        self.get(package_id).or_else(|| self.get(&format!("{package_id}_steam")))
    }

    pub fn by_workshop_id(&self, workshop_id: &str) -> Option<&ModInfo> {
        self.mods.iter().find(|m| m.workshop_id.as_deref() == Some(workshop_id) && m.problem.is_none())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ModSource {
    /// The base game (`Data/Core`).
    Core,
    /// An official expansion (`Data/<Name>`).
    Dlc,
    /// A folder in the game's `Mods` directory.
    Local,
    /// Downloaded by the Steam client for a subscription.
    Workshop,
    /// Downloaded with SteamCMD and linked into `Mods`.
    SteamCmd,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    /// Lowercase package id.
    pub id: String,
    pub name: Option<String>,
    pub workshop_id: Option<String>,
    pub url: Option<String>,
    /// Other package ids that satisfy this dependency (lowercase).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    /// The id the game uses in ModsConfig.xml: lowercase package id, plus `_steam`
    /// for a Workshop copy of a mod that is also installed locally.
    pub id: String,
    /// Package id as the author wrote it.
    pub package_id: String,
    pub name: String,
    pub authors: Vec<String>,
    pub description: String,
    pub url: Option<String>,
    pub mod_version: Option<String>,
    pub supported_versions: Vec<String>,
    /// Whether `supported_versions` includes the installed game version.
    pub supports_current: bool,
    pub source: ModSource,
    pub path: String,
    pub folder: String,
    pub workshop_id: Option<String>,
    pub preview: Option<String>,
    pub icon: Option<String>,
    pub dependencies: Vec<Dependency>,
    /// Package ids this mod must load after (lowercase, includes forceLoadAfter).
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible_with: Vec<String>,
    pub time_updated: Option<i64>,
    pub size: Option<u64>,
    /// Set when the mod cannot be used, e.g. a duplicate package id.
    pub problem: Option<String>,
}
