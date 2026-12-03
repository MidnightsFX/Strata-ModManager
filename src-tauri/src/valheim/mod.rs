//! Valheim, a BepInEx game. Each profile is a folder with its own BepInEx install; mods come
//! from Thunderstore-style sources, Nexus Mods and local folders.

pub mod cfg;
pub mod commands;
pub mod deploy;
pub mod files;
pub mod game;
pub mod import;
pub mod install;
pub mod local;
pub mod modpack;
pub mod pack_commands;
pub mod pack_publish;
pub mod packages;
pub mod process;
pub mod profile;
#[cfg(test)]
mod real_tests;
pub mod scan;
pub mod server;
pub mod settings;

use crate::sources::index::Index;
use crate::sources::{builtin, SourceConfig};
use crate::util::{read_json, write_json, Res};
use serde::Serialize;
use settings::VSettings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

pub const COMMUNITY: &str = "valheim";

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub id: String,
    pub name: String,
    pub listing_url: String,
    pub custom: bool,
    pub enabled: bool,
    pub packages: usize,
    pub fetched: i64,
    pub loading: bool,
    pub error: Option<String>,
}

pub struct ValheimState {
    /// `<app data>/valheim`.
    pub data_dir: PathBuf,
    settings: Mutex<VSettings>,
    /// Loaded indexes of the enabled sources, in priority order.
    indexes: RwLock<Vec<Arc<Index>>>,
    status: Mutex<HashMap<String, SourceStatus>>,
    /// Held while profile files change, so two changes never interleave.
    pub ops: Mutex<()>,
}

impl ValheimState {
    pub fn new(root: &Path) -> Self {
        let data_dir = root.join("valheim");
        let settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        ValheimState { data_dir, settings: Mutex::new(settings), indexes: RwLock::new(vec![]), status: Mutex::new(HashMap::new()), ops: Mutex::new(()) }
    }

    pub fn settings(&self) -> MutexGuard<'_, VSettings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save_settings(&self, s: VSettings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), &s)?;
        *self.settings() = s;
        Ok(())
    }

    pub fn lock_ops(&self) -> MutexGuard<'_, ()> {
        self.ops.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every configured source, built-ins first, with whether it is enabled.
    pub fn all_sources(&self) -> Vec<(SourceConfig, bool)> {
        let s = self.settings();
        builtin(COMMUNITY)
            .into_iter()
            .map(|c| {
                let on = !s.disabled_sources.contains(&c.id);
                (c, on)
            })
            .chain(s.sources.iter().map(|c| (c.clone(), !s.disabled_sources.contains(&c.id))))
            .collect()
    }

    pub fn sources(&self) -> Vec<SourceConfig> {
        self.all_sources().into_iter().filter(|(_, on)| *on).map(|(c, _)| c).collect()
    }

    pub fn indexes(&self) -> Vec<Arc<Index>> {
        self.indexes.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn index(&self, id: &str) -> Option<Arc<Index>> {
        self.indexes().into_iter().find(|i| i.source.id == id)
    }

    /// Puts a freshly built index in place, keeping the sources' priority order.
    pub fn set_index(&self, index: Index) {
        let order: Vec<String> = self.sources().into_iter().map(|s| s.id).collect();
        let mut all = self.indexes.write().unwrap_or_else(|e| e.into_inner());
        all.retain(|i| i.source.id != index.source.id && order.contains(&i.source.id));
        all.push(Arc::new(index));
        all.sort_by_key(|i| order.iter().position(|o| *o == i.source.id).unwrap_or(usize::MAX));
    }

    /// Drops indexes of sources that are gone, off, or now point elsewhere.
    pub fn prune_indexes(&self) {
        let sources = self.sources();
        self.indexes.write().unwrap_or_else(|e| e.into_inner()).retain(|i| sources.contains(&i.source));
    }

    pub fn status(&self) -> MutexGuard<'_, HashMap<String, SourceStatus>> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn statuses(&self) -> Vec<SourceStatus> {
        let st = self.status();
        let indexes = self.indexes();
        self.all_sources()
            .into_iter()
            .map(|(c, enabled)| {
                let mut s = st.get(&c.id).cloned().unwrap_or_default();
                let idx = indexes.iter().find(|i| i.source.id == c.id);
                s.packages = idx.map_or(0, |i| i.packages.len());
                s.fetched = idx.map_or(s.fetched, |i| i.fetched());
                s.custom = !builtin(COMMUNITY).iter().any(|b| b.id == c.id);
                s.id = c.id;
                s.name = c.name;
                s.listing_url = c.listing_url;
                s.enabled = enabled;
                s
            })
            .collect()
    }
}
