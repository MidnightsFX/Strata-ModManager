//! Valheim, a BepInEx game. Each profile is a folder with its own BepInEx install; mods come
//! from Thunderstore-style sources, Nexus Mods and local folders.

pub mod commands;
pub mod deploy;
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

use crate::common::game::{Commands, Detected, Game, GameDef};
use crate::common::import::{ImportItem, ImportReport, Importer, OtherProfile};
use crate::sources::index::Index;
use crate::sources::{builtin, SourceConfig};
use crate::util::{read_json, write_json, Res};
use serde::Serialize;
use settings::VSettings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use tauri::{AppHandle, Manager};

pub const COMMUNITY: &str = "valheim";

pub static DEF: GameDef = GameDef { id: "valheim", name: "Valheim", workshop: None, community: Some(COMMUNITY), nexus_domain: Some(game::NEXUS_DOMAIN) };

pub struct Valheim;

impl Game for Valheim {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, app: &AppHandle, root: &Path) {
        app.manage(ValheimState::new(root));
    }

    fn commands(&self) -> Commands {
        Box::new(tauri::generate_handler![
            commands::valheim_init,
            commands::valheim_refresh_sources,
            commands::valheim_save_settings,
            commands::valheim_create_profile,
            commands::valheim_rename_profile,
            commands::valheim_delete_profile,
            commands::valheim_switch_profile,
            commands::valheim_update_profile,
            commands::valheim_open_profile_folder,
            commands::valheim_scan,
            commands::valheim_set_enabled,
            commands::valheim_remove,
            commands::valheim_plan,
            commands::valheim_plan_updates,
            commands::valheim_install,
            commands::valheim_install_loader,
            commands::valheim_search,
            commands::valheim_package,
            commands::valheim_readme,
            commands::valheim_local_readme,
            commands::valheim_clean_cache,
            commands::valheim_launch_command,
            commands::valheim_get_profile,
            commands::valheim_launch,
            commands::valheim_restore_vanilla,
            commands::valheim_bepinex_console,
            commands::valheim_set_bepinex_console,
            commands::valheim_local_packages,
            commands::valheim_link_local,
            commands::valheim_sync_linked,
            commands::valheim_inspect_file,
            commands::valheim_install_file,
            commands::valheim_adopt,
            commands::valheim_test_source,
            commands::valheim_source_link_info,
            commands::valheim_other_profiles,
            commands::valheim_import_folder,
            commands::valheim_import_r2z,
            commands::valheim_import_code,
            commands::valheim_export_r2z,
            commands::valheim_config_files,
            commands::valheim_config_read,
            commands::valheim_config_write,
            commands::valheim_server_status,
            commands::valheim_server_command,
            commands::valheim_server_start,
            commands::valheim_server_stop,
            commands::valheim_server_log,
            commands::valheim_nexus_status,
            commands::valheim_nexus_set_key,
            commands::valheim_nexus_set_links,
            commands::valheim_nexus_search,
            commands::valheim_nexus_details,
            commands::valheim_nexus_open_download,
            commands::valheim_nexus_link_info,
            commands::valheim_nexus_install,
            commands::valheim_nexus_updates,
            pack_commands::valheim_pack_check,
            pack_commands::valheim_pack_apply,
            pack_commands::valheim_pack_subscribe,
            pack_commands::valheim_pack_link_info,
            pack_commands::valheim_pack_servers,
            pack_commands::valheim_pack_browse,
            pack_commands::valheim_pack_set_options,
            pack_commands::valheim_pack_unlink,
            pack_publish::valheim_modhost_accounts,
            pack_publish::valheim_modhost_sign_in,
            pack_publish::valheim_modhost_finish_sign_in,
            pack_publish::valheim_modhost_set_token,
            pack_publish::valheim_modhost_sign_out,
            pack_publish::valheim_pack_contents,
            pack_publish::valheim_pack_author_status,
            pack_publish::valheim_pack_publish,
            pack_publish::valheim_pack_push,
            pack_publish::valheim_pack_set_exclusions,
            pack_publish::valheim_pack_follow_instead,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let env = game::detect(&app.state::<ValheimState>().settings());
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn importer(&self) -> Option<&dyn Importer> {
        Some(self)
    }
}

impl Importer for Valheim {
    fn candidates(&self, app: &AppHandle) -> Vec<OtherProfile> {
        commands::import_candidates(&app.state::<ValheimState>())
    }

    fn import(&self, app: &AppHandle, items: &[ImportItem], progress: &dyn Fn(usize, &str)) -> ImportReport {
        commands::import_many(&app.state::<ValheimState>(), items, progress)
    }
}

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
