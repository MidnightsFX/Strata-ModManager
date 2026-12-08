//! Conan Exiles: Steam Workshop items and loose paks, profiles as ordered lists written to the
//! game's `modlist.txt`, and the dedicated server.

mod check;
pub mod commands;
pub mod game;
mod modlist;
mod modpack;
mod pak;
#[cfg(test)]
mod real_tests;
mod required;
mod rules;
mod scan;
pub mod server;

use crate::common::config::ConfigOps;
use crate::common::game::{Commands, Detected, Game, GameDef, LaunchRequest, Launched, SourceDef};
use crate::common::mods::Issue;
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::common::server::ServerOps;
use crate::modpack::ModpackOps;
use crate::util::Res;
use commands::ConanState;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use tauri::{AppHandle, Manager};

pub static DEF: GameDef = GameDef { id: "conan", name: "Conan Exiles", community: Some("conan-exiles"), packages: false, sources: &[SourceDef::Workshop(game::APP_ID)] };

pub struct Conan;

fn state(app: &AppHandle) -> tauri::State<'_, ConanState> {
    app.state::<ConanState>()
}

impl Game for Conan {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, app: &AppHandle, root: &Path) {
        app.manage(ConanState::new(root.join(DEF.id)));
    }

    fn commands(&self) -> Commands {
        Box::new(tauri::generate_handler![
            commands::conan_init,
            commands::conan_rescan,
            commands::conan_required,
            commands::conan_get_profile,
            commands::conan_save_profile,
            commands::conan_read_game_list,
            commands::conan_save_settings,
            commands::conan_steamcmd_download,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let env = game::detect(&state(app).lock().settings);
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn data_dir(&self, app: &AppHandle) -> PathBuf {
        state(app).data_dir.clone()
    }

    fn switch_profile(&self, app: &AppHandle, id: &str) -> Res<Option<String>> {
        commands::switch_profile(&state(app), id)
    }

    fn create_profile(&self, app: &AppHandle, req: &NewProfile) -> Res<String> {
        commands::create_profile(&state(app), req)
    }

    fn launch(&self, app: &AppHandle, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        commands::launch(app, profile, req.vanilla)?;
        Ok(Launched::default())
    }

    fn profile_lock<'a>(&self, app: &'a AppHandle) -> Option<MutexGuard<'a, ()>> {
        Some(state(app).inner().lock_ops())
    }

    fn workshop_dir(&self, app: &AppHandle) -> Option<PathBuf> {
        state(app).lock().env.workshop_dir()
    }

    fn sources_off(&self, app: &AppHandle) -> Vec<String> {
        state(app).lock().settings.disabled_sources.clone()
    }

    fn load_order(&self) -> Option<&dyn LoadOrder> {
        Some(self)
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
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
    fn check(&self, app: &AppHandle, keys: &[String]) -> Res<Vec<Issue>> {
        Ok(commands::check_order(&state(app), keys))
    }

    fn sort(&self, app: &AppHandle, keys: &[String], _method: Option<&str>) -> Res<SortResult> {
        Ok(rules::sort(&state(app).lock().settings, keys))
    }
}
