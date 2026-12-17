//! Conan Exiles: Steam Workshop items and loose paks, profiles as ordered lists written to the
//! game's `modlist.txt`, and the dedicated server.

mod check;
pub mod commands;
pub mod game;
mod modlist;
mod modpack;
mod mods;
mod pak;
#[cfg(test)]
mod real_tests;
mod required;
mod rules;
mod scan;
pub mod server;

use crate::common::config::ConfigOps;
use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched, SourceDef};
use crate::common::mods::{Issue, ModsOps};
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::common::server::ServerOps;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::util::Res;
use commands::ConanState;
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;

pub static DEF: GameDef = GameDef { id: "conan", name: "Conan Exiles", community: Some("conan-exiles"), packages: false, sources: &[SourceDef::Workshop(game::APP_ID)] };

pub struct Conan;

fn state(app: &Core) -> &ConanState {
    app.state::<ConanState>()
}

impl Game for Conan {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, states: &mut States, root: &Path) {
        states.manage(ConanState::new(root.join(DEF.id)));
    }

    fn detect(&self, app: &Core) -> Detected {
        let env = game::detect(&state(app).lock().settings);
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        state(app).data_dir.clone()
    }

    fn reread(&self, app: &Core) {
        state(app).reread();
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        commands::switch_profile(state(app), id)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        commands::create_profile(state(app), req)
    }

    fn launch(&self, app: &Core, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        commands::launch(app, profile, req.vanilla)?;
        Ok(Launched::default())
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<OpsGuard<'a>> {
        Some(state(app).lock_ops())
    }

    fn workshop_dir(&self, app: &Core) -> Option<PathBuf> {
        state(app).lock().env.workshop_dir()
    }

    fn sources_off(&self, app: &Core) -> Vec<String> {
        state(app).lock().settings.disabled_sources.clone()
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

    fn server(&self) -> Option<&dyn ServerOps> {
        Some(self)
    }

    fn config(&self) -> Option<&dyn ConfigOps> {
        Some(self)
    }
}

impl LoadOrder for Conan {
    fn order(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        commands::order(state(app), profile)
    }

    fn save_order(&self, app: &Core, profile: &str, keys: &[String]) -> Res<()> {
        commands::save_order(state(app), profile, keys)
    }

    fn check(&self, app: &Core, keys: &[String]) -> Res<Vec<Issue>> {
        Ok(commands::check_order(state(app), keys))
    }

    fn sort(&self, app: &Core, keys: &[String], _method: Option<&str>) -> Res<SortResult> {
        Ok(rules::sort(&state(app).lock().settings, keys))
    }
}
