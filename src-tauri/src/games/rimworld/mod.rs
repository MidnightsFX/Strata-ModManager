//! RimWorld: Steam Workshop and local mods, one shared mod library, profiles as ordered lists
//! written to `ModsConfig.xml`, and a rule-based load order.

pub mod about;
pub mod commands;
pub mod game;
pub mod import;
pub mod issues;
pub mod model;
pub(crate) mod modpack;
pub mod modsconfig;
pub mod profiles;
#[cfg(test)]
mod real_install_tests;
pub mod rules;
pub mod saves;
pub mod scan;
pub mod settings;
pub mod sorter;

use crate::common::game::{Commands, Detected, Game, GameDef, LaunchRequest, Launched, SourceDef};
use crate::common::mods::Issue;
use crate::common::order::{LoadOrder, SortResult};
use crate::common::profiles::NewProfile;
use crate::modpack::ModpackOps;
use crate::util::Res;
use commands::AppState;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

pub static DEF: GameDef = GameDef { id: "rimworld", name: "RimWorld", community: Some("rimworld"), packages: false, sources: &[SourceDef::Workshop(game::APP_ID)] };

pub struct RimWorld;

impl Game for RimWorld {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, app: &AppHandle, root: &Path) {
        app.manage(AppState::new(root.to_path_buf()));
    }

    fn commands(&self) -> Commands {
        Box::new(tauri::generate_handler![
            commands::rimworld_init,
            commands::rimworld_rescan,
            commands::rimworld_read_game_list,
            commands::rimworld_dismiss_version_warning,
            commands::rimworld_rules_info,
            commands::rimworld_update_community_rules,
            commands::rimworld_get_user_rule,
            commands::rimworld_set_user_rule,
            commands::rimworld_get_profile,
            commands::rimworld_save_profile,
            commands::rimworld_apply_profile,
            commands::rimworld_export_profile_code,
            commands::rimworld_export_profile_file,
            commands::rimworld_import_profile,
            commands::rimworld_set_profile_launch_args,
            commands::rimworld_list_saves,
            commands::rimworld_read_save,
            commands::rimworld_save_settings,
            commands::rimworld_detect_paths,
            commands::rimworld_steamcmd_download,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let settings = app.state::<AppState>().lock().settings.clone();
        let env = game::detect(&settings);
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn data_dir(&self, app: &AppHandle) -> PathBuf {
        app.state::<AppState>().data_dir.clone()
    }

    fn switch_profile(&self, app: &AppHandle, id: &str) -> Res<Option<String>> {
        commands::switch_profile(&app.state::<AppState>(), id)
    }

    fn create_profile(&self, app: &AppHandle, req: &NewProfile) -> Res<String> {
        commands::create_profile(&app.state::<AppState>(), req)
    }

    fn launch(&self, app: &AppHandle, profile: &str, _req: &LaunchRequest) -> Res<Launched> {
        commands::launch(&app.state::<AppState>(), profile)
    }

    fn profile_lock<'a>(&self, app: &'a AppHandle) -> Option<std::sync::MutexGuard<'a, ()>> {
        Some(app.state::<AppState>().inner().lock_ops())
    }

    fn summary_fields(&self) -> &'static [&'static str] {
        profiles::SUMMARY_FIELDS
    }

    fn workshop_dir(&self, app: &AppHandle) -> Option<PathBuf> {
        app.state::<AppState>().lock().env.workshop_dir()
    }

    fn sources_off(&self, app: &AppHandle) -> Vec<String> {
        app.state::<AppState>().lock().settings.disabled_sources.clone()
    }

    fn load_order(&self) -> Option<&dyn LoadOrder> {
        Some(self)
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(self)
    }
}

impl LoadOrder for RimWorld {
    fn check(&self, app: &AppHandle, keys: &[String]) -> Res<Vec<Issue>> {
        Ok(commands::check_order(&app.state::<AppState>(), keys))
    }

    fn sort(&self, app: &AppHandle, keys: &[String], method: Option<&str>) -> Res<SortResult> {
        commands::auto_sort(&app.state::<AppState>(), keys, method)
    }
}
