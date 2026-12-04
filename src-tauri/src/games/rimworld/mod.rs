//! RimWorld: Steam Workshop and local mods, one shared mod library, profiles as ordered lists
//! written to `ModsConfig.xml`, and a rule-based load order.

pub mod about;
pub mod commands;
pub mod game;
pub mod import;
pub mod issues;
pub mod model;
pub mod modsconfig;
pub mod profiles;
#[cfg(test)]
mod real_install_tests;
pub mod rules;
pub mod saves;
pub mod scan;
pub mod settings;
pub mod sorter;

use crate::common::game::{Commands, Detected, Game, GameDef};
use commands::AppState;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

pub static DEF: GameDef = GameDef { id: "rimworld", name: "RimWorld", workshop: Some(game::APP_ID), community: None, nexus_domain: None };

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
            commands::rimworld_check_order,
            commands::rimworld_dismiss_version_warning,
            commands::rimworld_auto_sort,
            commands::rimworld_rules_info,
            commands::rimworld_update_community_rules,
            commands::rimworld_get_user_rule,
            commands::rimworld_set_user_rule,
            commands::rimworld_get_profile,
            commands::rimworld_save_profile,
            commands::rimworld_apply_profile,
            commands::rimworld_launch_game,
            commands::rimworld_create_profile,
            commands::rimworld_rename_profile,
            commands::rimworld_delete_profile,
            commands::rimworld_set_active_profile,
            commands::rimworld_export_profile_code,
            commands::rimworld_export_profile_file,
            commands::rimworld_import_profile,
            commands::rimworld_open_profile_folder,
            commands::rimworld_set_profile_launch_args,
            commands::rimworld_list_saves,
            commands::rimworld_read_save,
            commands::rimworld_save_settings,
            commands::rimworld_detect_paths,
            commands::rimworld_steamcmd_setup,
            commands::rimworld_steamcmd_download,
            commands::rimworld_steamcmd_info,
        ])
    }

    fn detect(&self, app: &AppHandle) -> Detected {
        let settings = app.state::<AppState>().lock().settings.clone();
        let env = game::detect(&settings);
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn workshop_dir(&self, app: &AppHandle) -> Option<PathBuf> {
        app.state::<AppState>().lock().env.workshop_dir()
    }
}
