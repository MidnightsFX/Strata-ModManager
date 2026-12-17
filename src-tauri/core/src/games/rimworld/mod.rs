//! RimWorld: Steam Workshop and local mods, one shared mod library, profiles as ordered lists
//! written to `ModsConfig.xml`, and a rule-based load order.

pub mod about;
pub mod commands;
pub mod game;
pub mod import;
pub mod issues;
pub mod model;
pub(crate) mod modpack;
mod mods;
pub mod modsconfig;
pub mod profiles;
#[cfg(test)]
mod real_install_tests;
pub mod rules;
pub mod saves;
pub mod scan;
pub mod settings;
pub mod sorter;

use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched, SourceDef};
use crate::common::mods::{Issue, ModsOps};
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::util::Res;
use commands::AppState;
use std::path::{Path, PathBuf};

pub static DEF: GameDef = GameDef { id: "rimworld", name: "RimWorld", community: Some("rimworld"), packages: false, sources: &[SourceDef::Workshop(game::APP_ID)] };

pub struct RimWorld;

impl Game for RimWorld {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, states: &mut States, root: &Path) {
        states.manage(AppState::new(root.to_path_buf()));
    }

    fn detect(&self, app: &Core) -> Detected {
        let settings = app.state::<AppState>().lock().settings.clone();
        let env = game::detect(&settings);
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn reread(&self, app: &Core) {
        app.state::<AppState>().reread();
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        app.state::<AppState>().data_dir.clone()
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        commands::switch_profile(app.state::<AppState>(), id)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        commands::create_profile(app.state::<AppState>(), req)
    }

    fn launch(&self, app: &Core, profile: &str, _req: &LaunchRequest) -> Res<Launched> {
        commands::launch(app.state::<AppState>(), profile)
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<crate::common::ops::OpsGuard<'a>> {
        Some(app.state::<AppState>().lock_ops())
    }

    fn summary_fields(&self) -> &'static [&'static str] {
        profiles::SUMMARY_FIELDS
    }

    fn workshop_dir(&self, app: &Core) -> Option<PathBuf> {
        app.state::<AppState>().lock().env.workshop_dir()
    }

    fn sources_off(&self, app: &Core) -> Vec<String> {
        app.state::<AppState>().lock().settings.disabled_sources.clone()
    }

    fn prepare(&self, app: &Core) -> Vec<String> {
        mods::load(app);
        Vec::new()
    }

    fn load_order(&self) -> Option<&dyn LoadOrder> {
        Some(self)
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(self)
    }

    fn mods(&self) -> Option<&dyn ModsOps> {
        Some(self)
    }
}

impl LoadOrder for RimWorld {
    fn order(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        commands::order(app.state::<AppState>(), profile)
    }

    fn save_order(&self, app: &Core, profile: &str, keys: &[String]) -> Res<()> {
        commands::save_order(app.state::<AppState>(), profile, keys)
    }

    fn check(&self, app: &Core, keys: &[String]) -> Res<Vec<Issue>> {
        Ok(commands::check_order(app.state::<AppState>(), keys))
    }

    fn sort(&self, app: &Core, keys: &[String], method: Option<&str>) -> Res<SortResult> {
        commands::auto_sort(app.state::<AppState>(), keys, method)
    }
}
