//! Steam Mod Manager: a mod manager for Steam Workshop games, starting with RimWorld.

mod commands;
mod issues;
mod model;
mod profiles;
#[cfg(test)]
mod real_install_tests;
mod rimworld;
mod rules;
mod settings;
mod sorter;
mod steam;
mod util;
mod workshop_view;

use tauri::Manager;

/// Entry point of the `--steam-worker` process (see `steam::client`).
pub fn steam_worker(args: &[String]) -> i32 {
    steam::client::worker_main(args)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = std::env::var_os("SMM_DATA_DIR")
                .map(std::path::PathBuf::from)
                .map(Ok)
                .unwrap_or_else(|| app.path().app_data_dir())?;
            app.manage(commands::AppState::new(root));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::init,
            commands::rescan,
            commands::read_game_list,
            commands::check_order,
            commands::dismiss_version_warning,
            commands::auto_sort,
            commands::rules_info,
            commands::update_community_rules,
            commands::get_user_rule,
            commands::set_user_rule,
            commands::get_profile,
            commands::save_profile,
            commands::apply_profile,
            commands::launch_game,
            commands::create_profile,
            commands::rename_profile,
            commands::delete_profile,
            commands::set_active_profile,
            commands::export_profile_code,
            commands::export_profile_file,
            commands::import_profile,
            commands::open_profile_folder,
            commands::list_saves,
            commands::read_save,
            commands::save_settings,
            commands::detect_paths,
            commands::workshop_details,
            commands::workshop_show,
            commands::workshop_hide,
            commands::workshop_navigate,
            commands::workshop_history,
            commands::open_in_steam,
            commands::open_url,
            commands::open_folder,
            commands::steamcmd_setup,
            commands::steamcmd_download,
            commands::steamcmd_info,
            commands::steam_status,
            commands::steam_subscribe,
            commands::steam_unsubscribe,
            commands::steam_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
