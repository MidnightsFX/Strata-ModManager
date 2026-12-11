//! The Elder Scrolls V: Skyrim, the original game and Special Edition (which Anniversary Edition
//! is too). Mods come from Nexus Mods or archives on disk and are kept once each in a mods folder;
//! a profile is the mods it uses in priority order and its plugin load order. Skyrim only loads
//! mods from its own folder, so the profile in use is deployed there (`common::deploy`).
//!
//! Both editions are one module and answer the same `skyrim_*` commands, which name the edition by
//! its game id.

pub mod commands;
mod game;
mod layout;
mod loadorder;
mod loot;
mod plugin;
#[cfg(test)]
mod real_tests;

use crate::common::config::ConfigOps;
use crate::common::deploy::DeployOps;
use crate::common::game::{Commands, Detected, Game, GameDef, LaunchRequest, Launched, NexusGame, SourceDef};
use crate::common::mods::{InstallResult, Issue, ModRef, ModsOps, Scan};
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::util::Res;
use commands::{state, Editions};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edition {
    /// The original game of 2011, now sold as Legendary Edition.
    Le,
    Se,
}

impl Edition {
    pub fn of(id: &str) -> Res<Edition> {
        match id {
            "skyrim" => Ok(Edition::Le),
            "skyrimse" => Ok(Edition::Se),
            _ => Err(format!("{id} is not a Skyrim game.")),
        }
    }

    pub fn def(self) -> &'static GameDef {
        match self {
            Edition::Le => &DEF_LE,
            Edition::Se => &DEF_SE,
        }
    }

    pub fn name(self) -> &'static str {
        self.def().name
    }
}

pub static DEF_LE: GameDef = GameDef { id: "skyrim", name: "Skyrim", community: None, packages: false, sources: &[SourceDef::Nexus(NexusGame { domain: "skyrim", id: 110 })] };
pub static DEF_SE: GameDef = GameDef { id: "skyrimse", name: "Skyrim Special Edition", community: None, packages: false, sources: &[SourceDef::Nexus(NexusGame { domain: "skyrimspecialedition", id: 1704 })] };

pub struct Skyrim(pub Edition);

impl Game for Skyrim {
    fn def(&self) -> &'static GameDef {
        self.0.def()
    }

    fn manage(&self, app: &AppHandle, root: &Path) {
        if app.try_state::<Editions>().is_none() {
            app.manage(Editions::new(root));
        }
    }

    fn commands(&self) -> Commands {
        Box::new(tauri::generate_handler![
            commands::skyrim_plugins,
            commands::skyrim_save_plugins,
            commands::skyrim_loot_info,
            commands::skyrim_loot_setup,
            commands::skyrim_loot_set_path,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let env = state(app, self.0).env();
        Detected { installed: env.loc.exe.is_some(), dir: env.loc.game_dir }
    }

    fn data_dir(&self, app: &AppHandle) -> PathBuf {
        state(app, self.0).data_dir.clone()
    }

    fn switch_profile(&self, app: &AppHandle, id: &str) -> Res<Option<String>> {
        state(app, self.0).switch_profile(id)
    }

    fn create_profile(&self, app: &AppHandle, req: &NewProfile) -> Res<String> {
        state(app, self.0).create_profile(req)
    }

    fn launch(&self, app: &AppHandle, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        state(app, self.0).launch(profile, req)
    }

    fn delete_profile(&self, app: &AppHandle, id: &str) -> Res<()> {
        state(app, self.0).delete_profile(id)
    }

    fn profile_lock<'a>(&self, app: &'a AppHandle) -> Option<MutexGuard<'a, ()>> {
        Some(state(app, self.0).lock_ops())
    }

    fn mods(&self) -> Option<&dyn ModsOps> {
        Some(self)
    }

    fn load_order(&self) -> Option<&dyn LoadOrder> {
        Some(self)
    }

    fn config(&self) -> Option<&dyn ConfigOps> {
        Some(self)
    }

    fn deploy<'a>(&self, app: &'a AppHandle) -> Option<&'a dyn DeployOps> {
        Some(state(app, self.0))
    }

    fn sources_off(&self, app: &AppHandle) -> Vec<String> {
        state(app, self.0).settings().common.disabled_sources.clone()
    }
}

impl ModsOps for Skyrim {
    fn scan(&self, app: &AppHandle, profile: &str) -> Res<Scan> {
        state(app, self.0).scan(profile)
    }

    fn set_enabled(&self, app: &AppHandle, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        state(app, self.0).set_enabled(profile, keys, enabled)
    }

    fn remove(&self, app: &AppHandle, profile: &str, keys: &[String]) -> Res<Scan> {
        state(app, self.0).remove(profile, keys)
    }

    fn plan(&self, app: &AppHandle, profile: &str, requests: &[Request]) -> Res<Plan> {
        state(app, self.0).plan(profile, requests)
    }

    fn plan_updates(&self, app: &AppHandle, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        state(app, self.0).plan_updates(profile, keys)
    }

    fn install(&self, app: &AppHandle, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        state(app, self.0).install(app, profile, items)
    }

    fn install_file(&self, app: &AppHandle, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        state(app, self.0).install_downloaded(app, profile, fetch, path)
    }
}

/// The plugin load order of the profile in use; keys are plugin file names.
impl LoadOrder for Skyrim {
    fn check(&self, app: &AppHandle, keys: &[String]) -> Res<Vec<Issue>> {
        commands::check_plugins(state(app, self.0), keys)
    }

    fn sort(&self, app: &AppHandle, keys: &[String], method: Option<&str>) -> Res<SortResult> {
        commands::sort_plugins(state(app, self.0), keys, method)
    }
}

/// The game's own .ini files in Documents\My Games, which every profile shares.
impl ConfigOps for Skyrim {
    fn dir(&self, app: &AppHandle, _profile: &str) -> Res<PathBuf> {
        state(app, self.0).env().my_games.map(PathBuf::from).ok_or_else(|| format!("Strata cannot tell where {} keeps its settings until it finds the game.", self.0.name()))
    }

    fn owners(&self, app: &AppHandle, _profile: &str) -> Res<Vec<String>> {
        let mut names = state(app, self.0).mod_names();
        names.push("Skyrim".into());
        Ok(names)
    }
}
