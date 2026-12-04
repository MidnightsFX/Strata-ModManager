//! Strata: a mod manager for RimWorld (Steam Workshop) and Valheim (BepInEx).

mod app;
mod archive;
mod common;
mod files;
mod formats;
mod games;
mod modpack;
mod net;
mod secrets;
mod sources;
mod steam;
mod util;

use tauri::Manager;

/// Entry point of the `--steam-worker` process (see `steam::client`).
pub fn steam_worker(args: &[String]) -> i32 {
    steam::client::worker_main(args)
}

/// Entry point of the `--send-ctrl-c <pid>` process, which stops a dedicated server cleanly.
pub fn send_ctrl_c(pid: u32) -> i32 {
    games::valheim::process::send_ctrl_c(pid)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_override = std::env::var_os("STRATA_DATA_DIR").map(std::path::PathBuf::from);
    // Dev builds and test data folders run on their own: they never hand off to the installed app
    // or take its links over.
    let installed = !cfg!(debug_assertions) && data_override.is_none();
    let mut builder = tauri::Builder::default();
    // A second start hands its link to the running app.
    if installed {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            app::take_links_from_args(app, &argv);
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let root = match data_override {
                Some(dir) => dir,
                None => app.path().app_data_dir()?,
            };
            app.manage(games::valheim::ValheimState::new(&root));
            app.manage(app::Shared::new(root.clone()));
            app.manage(steam::commands::SteamState::default());
            app.manage(games::rimworld::commands::AppState::new(root));
            if installed {
                if let Err(e) = app::register_strata_links() {
                    eprintln!("{e}");
                }
            }
            let args: Vec<String> = std::env::args().collect();
            app::take_links_from_args(app.handle(), &args);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app::app_info,
            app::set_active_game,
            app::take_pending_links,
            app::app_import_candidates,
            app::app_import_profiles,
            app::app_import_never,
            app::open_url,
            app::open_folder,
            steam::commands::workshop_details,
            steam::commands::workshop_show,
            steam::commands::workshop_hide,
            steam::commands::workshop_navigate,
            steam::commands::workshop_history,
            steam::commands::open_in_steam,
            steam::commands::steam_status,
            steam::commands::steam_subscribe,
            steam::commands::steam_unsubscribe,
            steam::commands::steam_update,
            games::rimworld::commands::init,
            games::rimworld::commands::rescan,
            games::rimworld::commands::read_game_list,
            games::rimworld::commands::check_order,
            games::rimworld::commands::dismiss_version_warning,
            games::rimworld::commands::auto_sort,
            games::rimworld::commands::rules_info,
            games::rimworld::commands::update_community_rules,
            games::rimworld::commands::get_user_rule,
            games::rimworld::commands::set_user_rule,
            games::rimworld::commands::get_profile,
            games::rimworld::commands::save_profile,
            games::rimworld::commands::apply_profile,
            games::rimworld::commands::launch_game,
            games::rimworld::commands::create_profile,
            games::rimworld::commands::rename_profile,
            games::rimworld::commands::delete_profile,
            games::rimworld::commands::set_active_profile,
            games::rimworld::commands::export_profile_code,
            games::rimworld::commands::export_profile_file,
            games::rimworld::commands::import_profile,
            games::rimworld::commands::open_profile_folder,
            games::rimworld::commands::set_profile_launch_args,
            games::rimworld::commands::list_saves,
            games::rimworld::commands::read_save,
            games::rimworld::commands::save_settings,
            games::rimworld::commands::detect_paths,
            games::rimworld::commands::steamcmd_setup,
            games::rimworld::commands::steamcmd_download,
            games::rimworld::commands::steamcmd_info,
            games::valheim::commands::vh_init,
            games::valheim::commands::vh_refresh_sources,
            games::valheim::commands::vh_save_settings,
            games::valheim::commands::vh_create_profile,
            games::valheim::commands::vh_rename_profile,
            games::valheim::commands::vh_delete_profile,
            games::valheim::commands::vh_switch_profile,
            games::valheim::commands::vh_update_profile,
            games::valheim::commands::vh_open_profile_folder,
            games::valheim::commands::vh_scan,
            games::valheim::commands::vh_set_enabled,
            games::valheim::commands::vh_remove,
            games::valheim::commands::vh_plan,
            games::valheim::commands::vh_plan_updates,
            games::valheim::commands::vh_install,
            games::valheim::commands::vh_install_loader,
            games::valheim::commands::vh_search,
            games::valheim::commands::vh_package,
            games::valheim::commands::vh_readme,
            games::valheim::commands::vh_local_readme,
            games::valheim::commands::vh_clean_cache,
            games::valheim::commands::vh_launch_command,
            games::valheim::commands::vh_get_profile,
            games::valheim::commands::vh_launch,
            games::valheim::commands::vh_restore_vanilla,
            games::valheim::commands::vh_bepinex_console,
            games::valheim::commands::vh_set_bepinex_console,
            games::valheim::commands::vh_local_packages,
            games::valheim::commands::vh_link_local,
            games::valheim::commands::vh_sync_linked,
            games::valheim::commands::vh_inspect_file,
            games::valheim::commands::vh_install_file,
            games::valheim::commands::vh_adopt,
            games::valheim::commands::vh_test_source,
            games::valheim::commands::vh_source_link_info,
            games::valheim::commands::vh_other_profiles,
            games::valheim::commands::vh_import_folder,
            games::valheim::commands::vh_import_r2z,
            games::valheim::commands::vh_import_code,
            games::valheim::commands::vh_export_r2z,
            games::valheim::commands::vh_config_files,
            games::valheim::commands::vh_config_read,
            games::valheim::commands::vh_config_write,
            games::valheim::commands::vh_server_status,
            games::valheim::commands::vh_server_command,
            games::valheim::commands::vh_server_start,
            games::valheim::commands::vh_server_stop,
            games::valheim::commands::vh_server_log,
            games::valheim::commands::vh_nexus_status,
            games::valheim::commands::vh_nexus_set_key,
            games::valheim::commands::vh_nexus_set_links,
            games::valheim::commands::vh_nexus_search,
            games::valheim::commands::vh_nexus_details,
            games::valheim::commands::vh_nexus_open_download,
            games::valheim::commands::vh_nexus_link_info,
            games::valheim::commands::vh_nexus_install,
            games::valheim::commands::vh_nexus_updates,
            games::valheim::pack_commands::vh_pack_check,
            games::valheim::pack_commands::vh_pack_apply,
            games::valheim::pack_commands::vh_pack_subscribe,
            games::valheim::pack_commands::vh_pack_link_info,
            games::valheim::pack_commands::vh_pack_servers,
            games::valheim::pack_commands::vh_pack_browse,
            games::valheim::pack_commands::vh_pack_set_options,
            games::valheim::pack_commands::vh_pack_unlink,
            games::valheim::pack_publish::vh_modhost_accounts,
            games::valheim::pack_publish::vh_modhost_sign_in,
            games::valheim::pack_publish::vh_modhost_finish_sign_in,
            games::valheim::pack_publish::vh_modhost_set_token,
            games::valheim::pack_publish::vh_modhost_sign_out,
            games::valheim::pack_publish::vh_pack_contents,
            games::valheim::pack_publish::vh_pack_author_status,
            games::valheim::pack_publish::vh_pack_publish,
            games::valheim::pack_publish::vh_pack_push,
            games::valheim::pack_publish::vh_pack_set_exclusions,
            games::valheim::pack_publish::vh_pack_follow_instead,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
