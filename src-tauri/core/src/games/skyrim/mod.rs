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
pub mod loot;
mod plugin;
#[cfg(test)]
mod pack_tests;
#[cfg(test)]
mod real_tests;

use crate::common::config::ConfigOps;
use crate::common::deploy::{DeployOps, Pack};
use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched, NexusGame, SourceDef};
use crate::common::mods::{InstallResult, Issue, ModRef, ModsOps, Scan};
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::util::Res;
use commands::{state, Editions};
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;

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

pub static DEF_LE: GameDef = GameDef { id: "skyrim", name: "Skyrim", community: Some("skyrim"), packages: false, sources: &[SourceDef::Nexus(NexusGame { domain: "skyrim", id: 110 })] };
pub static DEF_SE: GameDef = GameDef { id: "skyrimse", name: "Skyrim Special Edition", community: Some("skyrim-special-edition"), packages: false, sources: &[SourceDef::Nexus(NexusGame { domain: "skyrimspecialedition", id: 1704 })] };

const PLUGINS: Option<(&str, &str)> = Some(("profile/plugins.txt", "the plugin load order"));
pub static PACKS_LE: Pack<commands::Hooks> = Pack { def: &DEF_LE, state: |app| state(app, Edition::Le), list: PLUGINS };
pub static PACKS_SE: Pack<commands::Hooks> = Pack { def: &DEF_SE, state: |app| state(app, Edition::Se), list: PLUGINS };

pub struct Skyrim(pub Edition);

impl Game for Skyrim {
    fn def(&self) -> &'static GameDef {
        self.0.def()
    }

    fn manage(&self, states: &mut States, root: &Path) {
        if !states.has::<Editions>() {
            states.manage(Editions::new(root));
        }
    }

    fn detect(&self, app: &Core) -> Detected {
        let env = state(app, self.0).env();
        Detected { installed: env.loc.exe.is_some(), dir: env.loc.game_dir }
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        state(app, self.0).data_dir.clone()
    }

    fn reread(&self, app: &Core) {
        state(app, self.0).reread();
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        state(app, self.0).switch_profile(id)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        state(app, self.0).create_profile(req)
    }

    fn launch(&self, app: &Core, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        state(app, self.0).launch(profile, req)
    }

    fn delete_profile(&self, app: &Core, id: &str) -> Res<()> {
        state(app, self.0).delete_profile(id)
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<OpsGuard<'a>> {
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

    fn deploy<'a>(&self, app: &'a Core) -> Option<&'a dyn DeployOps> {
        Some(state(app, self.0))
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(match self.0 {
            Edition::Le => &PACKS_LE,
            Edition::Se => &PACKS_SE,
        })
    }

    fn sources_off(&self, app: &Core) -> Vec<String> {
        state(app, self.0).settings().common.disabled_sources.clone()
    }
}

impl ModsOps for Skyrim {
    fn scan(&self, app: &Core, profile: &str) -> Res<Scan> {
        state(app, self.0).scan(profile)
    }

    fn set_enabled(&self, app: &Core, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        state(app, self.0).set_enabled(profile, keys, enabled)
    }

    fn remove(&self, app: &Core, profile: &str, keys: &[String]) -> Res<Scan> {
        state(app, self.0).remove(profile, keys)
    }

    fn plan(&self, app: &Core, profile: &str, requests: &[Request]) -> Res<Plan> {
        state(app, self.0).plan(profile, requests)
    }

    fn plan_updates(&self, app: &Core, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        state(app, self.0).plan_updates(profile, keys)
    }

    fn install(&self, app: &Core, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        state(app, self.0).install(app, profile, items)
    }

    fn install_file(&self, app: &Core, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        state(app, self.0).install_downloaded(app, profile, fetch, path)
    }
}

/// The plugin load order of the profile in use; keys are plugin file names.
impl LoadOrder for Skyrim {
    fn order(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        commands::order(state(app, self.0), profile)
    }

    fn save_order(&self, app: &Core, profile: &str, keys: &[String]) -> Res<()> {
        commands::save_order(state(app, self.0), profile, keys)
    }

    fn check(&self, app: &Core, keys: &[String]) -> Res<Vec<Issue>> {
        commands::check_plugins(state(app, self.0), keys)
    }

    fn sort(&self, app: &Core, keys: &[String], method: Option<&str>) -> Res<SortResult> {
        commands::sort_plugins(state(app, self.0), keys, method)
    }
}

/// The game's own .ini files in Documents\My Games, which every profile shares.
impl ConfigOps for Skyrim {
    fn dir(&self, app: &Core, _profile: &str) -> Res<PathBuf> {
        state(app, self.0).env().my_games.map(PathBuf::from).ok_or_else(|| format!("Strata cannot tell where {} keeps its settings until it finds the game.", self.0.name()))
    }

    fn owners(&self, app: &Core, _profile: &str) -> Res<Vec<String>> {
        let mut names = state(app, self.0).mod_names();
        names.push("Skyrim".into());
        Ok(names)
    }
}
