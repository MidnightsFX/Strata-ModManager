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
pub mod process;
pub mod profile;
#[cfg(test)]
mod real_tests;
pub mod scan;
pub mod server;
pub mod settings;

use crate::common::config::ConfigOps;
use crate::common::mods::{InstallResult, ModRef, ModsOps, Scan};
use crate::modpack::{AuthorStatus, ModpackOps, Origin, PackApplied, PackContents, PackLinkInfo, PackServer, PackStatus, PublishRequest, PushOutcome};
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::common::game::{Commands, Detected, Game, GameDef, LaunchRequest, Launched, NexusGame, SourceDef};
use crate::common::process::LaunchPlan;
use crate::common::server::ServerOps;
use crate::common::import::{ImportItem, ImportReport, Importer, OtherProfile};
use crate::common::profiles::{self, NewProfile};
use crate::sources::index::Index;
use crate::sources::thunderstore::IndexSource;
use crate::sources::{builtin, ModSource, SourceConfig};
use crate::util::{read_json, write_json, Res};
use serde::Serialize;
use settings::VSettings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use tauri::{AppHandle, Manager};

pub const COMMUNITY: &str = "valheim";

pub static DEF: GameDef = GameDef { id: "valheim", name: "Valheim", community: Some(COMMUNITY), sources: &[SourceDef::Nexus(NexusGame { domain: game::NEXUS_DOMAIN, id: game::NEXUS_GAME_ID })] };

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
            commands::valheim_update_profile,
            commands::valheim_install_loader,
            commands::valheim_search,
            commands::valheim_local_readme,
            commands::valheim_clean_cache,
            commands::valheim_launch_command,
            commands::valheim_get_profile,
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
            commands::valheim_nexus_search,
            commands::valheim_nexus_open_download,
            commands::valheim_nexus_link_info,
            commands::valheim_nexus_install,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let env = game::detect(&app.state::<ValheimState>().settings());
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn data_dir(&self, app: &AppHandle) -> PathBuf {
        app.state::<ValheimState>().data_dir.clone()
    }

    fn switch_profile(&self, app: &AppHandle, id: &str) -> Res<Option<String>> {
        commands::switch_profile(&app.state::<ValheimState>(), id)?;
        Ok(None)
    }

    fn create_profile(&self, app: &AppHandle, req: &NewProfile) -> Res<String> {
        commands::create_profile(app, req)
    }

    fn launch(&self, app: &AppHandle, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        commands::launch(&app.state::<ValheimState>(), profile, req)
    }

    fn delete_profile(&self, app: &AppHandle, id: &str) -> Res<()> {
        let data = self.data_dir(app);
        process::ensure_profile_free(&profiles::path(&data, id)?)?;
        profiles::delete(&data, id)
    }

    fn profile_lock<'a>(&self, app: &'a AppHandle) -> Option<MutexGuard<'a, ()>> {
        Some(app.state::<ValheimState>().inner().lock_ops())
    }

    fn importer(&self) -> Option<&dyn Importer> {
        Some(self)
    }

    fn mods(&self) -> Option<&dyn ModsOps> {
        Some(self)
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(self)
    }

    fn config(&self) -> Option<&dyn ConfigOps> {
        Some(self)
    }

    fn server(&self) -> Option<&dyn ServerOps> {
        Some(self)
    }

    fn sources(&self, app: &AppHandle) -> Vec<Arc<dyn ModSource>> {
        let st = app.state::<ValheimState>();
        let all = st.indexes();
        let mut out: Vec<Arc<dyn ModSource>> = all.iter().map(|i| Arc::new(IndexSource::new(i.clone(), all.clone(), st.data_dir.clone())) as Arc<dyn ModSource>).collect();
        out.extend(crate::sources::shared(&DEF, app, &self.sources_off(app)));
        out
    }

    fn sources_off(&self, app: &AppHandle) -> Vec<String> {
        app.state::<ValheimState>().settings().disabled_sources.clone()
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

impl ModsOps for Valheim {
    fn scan(&self, app: &AppHandle, profile: &str) -> Res<Scan> {
        commands::mods_scan(&app.state::<ValheimState>(), profile)
    }

    fn set_enabled(&self, app: &AppHandle, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        commands::mods_set_enabled(&app.state::<ValheimState>(), profile, keys, enabled)
    }

    fn remove(&self, app: &AppHandle, profile: &str, keys: &[String]) -> Res<Scan> {
        commands::mods_remove(&app.state::<ValheimState>(), profile, keys)
    }

    fn plan(&self, app: &AppHandle, profile: &str, requests: &[Request]) -> Res<Plan> {
        commands::mods_plan(&app.state::<ValheimState>(), profile, requests)
    }

    fn plan_updates(&self, app: &AppHandle, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        commands::mods_plan_updates(&app.state::<ValheimState>(), profile, keys)
    }

    fn install(&self, app: &AppHandle, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        commands::mods_install(app, profile, items)
    }

    fn install_file(&self, app: &AppHandle, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        commands::install_downloaded(&app.state::<ValheimState>(), profile, fetch, path)
    }
}

impl ModpackOps for Valheim {
    fn check(&self, app: &AppHandle, profile: &str) -> Res<Option<PackStatus>> {
        pack_commands::pack_check(&app.state::<ValheimState>(), profile)
    }

    fn apply(&self, app: &AppHandle, profile: &str, revision: &str, choices: &HashMap<String, bool>) -> Res<PackApplied> {
        pack_commands::pack_apply(app, &app.state::<ValheimState>(), profile, revision, choices)
    }

    fn subscribe(&self, app: &AppHandle, origin: Origin, name: &str) -> Res<PackApplied> {
        pack_commands::pack_subscribe(app, &app.state::<ValheimState>(), origin, name)
    }

    fn link_info(&self, app: &AppHandle, link: &str) -> Res<PackLinkInfo> {
        pack_commands::pack_link_info(&app.state::<ValheimState>(), link)
    }

    fn servers(&self, app: &AppHandle) -> Res<Vec<PackServer>> {
        Ok(pack_commands::pack_servers(&app.state::<ValheimState>()))
    }

    fn contents(&self, app: &AppHandle, profile: &str) -> Res<PackContents> {
        pack_publish::pack_contents(&app.state::<ValheimState>(), profile)
    }

    fn author_status(&self, app: &AppHandle, profile: &str) -> Res<Option<AuthorStatus>> {
        pack_publish::pack_author_status(&app.state::<ValheimState>(), profile)
    }

    fn publish(&self, app: &AppHandle, req: PublishRequest) -> Res<PushOutcome> {
        pack_publish::pack_publish(&app.state::<ValheimState>(), req)
    }

    fn push(&self, app: &AppHandle, profile: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome> {
        pack_publish::pack_push(&app.state::<ValheimState>(), profile, changelog, overwrite)
    }
}

impl ConfigOps for Valheim {
    fn dir(&self, app: &AppHandle, profile: &str) -> Res<PathBuf> {
        Ok(commands::profile_dir(&app.state::<ValheimState>(), profile)?.join(modpack::CONFIG_DIR))
    }

    fn owners(&self, app: &AppHandle, profile: &str) -> Res<Vec<String>> {
        let st = app.state::<ValheimState>();
        let p = profile::load(&st.data_dir, profile)?;
        let mut names: Vec<String> = scan::scan(&commands::profile_dir(&st, profile)?, &p).mods.into_iter().map(|m| m.name).collect();
        names.push("BepInEx".into());
        Ok(names)
    }
}

impl ServerOps for Valheim {
    fn exe(&self) -> &'static str {
        game::SERVER_EXE
    }

    fn steam_app(&self) -> Option<u32> {
        Some(game::SERVER_APP_ID)
    }

    fn installed_dir(&self, app: &AppHandle) -> Option<PathBuf> {
        game::detect(&app.state::<ValheimState>().settings()).server_dir.map(PathBuf::from)
    }

    fn plan(&self, app: &AppHandle, profile: &str, server_dir: &Path) -> Res<(LaunchPlan, PathBuf)> {
        commands::server_plan(&app.state::<ValheimState>(), profile, server_dir)
    }

    fn prepare(&self, app: &AppHandle, profile: &str, server_dir: &Path, replace_foreign: bool) -> Res<()> {
        commands::server_prepare(&app.state::<ValheimState>(), profile, server_dir, replace_foreign)
    }

    fn options(&self, app: &AppHandle, profile: &str) -> Res<serde_json::Value> {
        commands::server_options(&app.state::<ValheimState>(), profile)
    }

    fn set_options(&self, app: &AppHandle, profile: &str, options: serde_json::Value) -> Res<()> {
        commands::set_server_options(&app.state::<ValheimState>(), profile, options)
    }
}

pub struct ValheimState {
    /// `<app data>/valheim`.
    pub data_dir: PathBuf,
    /// `<app data>`, which holds the Nexus Mods key and Mod Host sign-ins every game shares.
    pub root_dir: PathBuf,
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
        ValheimState { data_dir, root_dir: root.to_path_buf(), settings: Mutex::new(settings), indexes: RwLock::new(vec![]), status: Mutex::new(HashMap::new()), ops: Mutex::new(()) }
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
