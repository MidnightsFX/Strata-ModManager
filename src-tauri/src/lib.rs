//! Strata: a mod manager for RimWorld (Steam Workshop) and Valheim (BepInEx).

mod app;
mod archive;
mod commands;
mod issues;
mod model;
mod net;
mod profiles;
#[cfg(test)]
mod real_install_tests;
mod rimworld;
mod rules;
mod secrets;
mod settings;
mod sorter;
mod sources;
mod steam;
mod util;
mod valheim;
mod workshop_view;

use tauri::Manager;

/// Entry point of the `--steam-worker` process (see `steam::client`).
pub fn steam_worker(args: &[String]) -> i32 {
    steam::client::worker_main(args)
}

/// Entry point of the `--send-ctrl-c <pid>` process, which stops a dedicated server cleanly.
pub fn send_ctrl_c(pid: u32) -> i32 {
    valheim::process::send_ctrl_c(pid)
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
            app.manage(valheim::ValheimState::new(&root));
            app.manage(app::Shared::new(root.clone()));
            app.manage(commands::AppState::new(root));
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
            commands::set_profile_launch_args,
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
            valheim::commands::vh_init,
            valheim::commands::vh_refresh_sources,
            valheim::commands::vh_save_settings,
            valheim::commands::vh_create_profile,
            valheim::commands::vh_rename_profile,
            valheim::commands::vh_delete_profile,
            valheim::commands::vh_switch_profile,
            valheim::commands::vh_update_profile,
            valheim::commands::vh_open_profile_folder,
            valheim::commands::vh_scan,
            valheim::commands::vh_set_enabled,
            valheim::commands::vh_remove,
            valheim::commands::vh_plan,
            valheim::commands::vh_plan_updates,
            valheim::commands::vh_install,
            valheim::commands::vh_install_loader,
            valheim::commands::vh_search,
            valheim::commands::vh_package,
            valheim::commands::vh_readme,
            valheim::commands::vh_local_readme,
            valheim::commands::vh_clean_cache,
            valheim::commands::vh_launch_command,
            valheim::commands::vh_get_profile,
            valheim::commands::vh_launch,
            valheim::commands::vh_restore_vanilla,
            valheim::commands::vh_bepinex_console,
            valheim::commands::vh_set_bepinex_console,
            valheim::commands::vh_local_packages,
            valheim::commands::vh_link_local,
            valheim::commands::vh_sync_linked,
            valheim::commands::vh_inspect_file,
            valheim::commands::vh_install_file,
            valheim::commands::vh_adopt,
            valheim::commands::vh_test_source,
            valheim::commands::vh_source_link_info,
            valheim::commands::vh_other_profiles,
            valheim::commands::vh_import_folder,
            valheim::commands::vh_import_r2z,
            valheim::commands::vh_import_code,
            valheim::commands::vh_export_r2z,
            valheim::commands::vh_config_files,
            valheim::commands::vh_config_read,
            valheim::commands::vh_config_write,
            valheim::commands::vh_server_status,
            valheim::commands::vh_server_command,
            valheim::commands::vh_server_start,
            valheim::commands::vh_server_stop,
            valheim::commands::vh_server_log,
            valheim::commands::vh_nexus_status,
            valheim::commands::vh_nexus_set_key,
            valheim::commands::vh_nexus_set_links,
            valheim::commands::vh_nexus_search,
            valheim::commands::vh_nexus_details,
            valheim::commands::vh_nexus_open_download,
            valheim::commands::vh_nexus_link_info,
            valheim::commands::vh_nexus_install,
            valheim::commands::vh_nexus_updates,
            valheim::pack_commands::vh_pack_check,
            valheim::pack_commands::vh_pack_apply,
            valheim::pack_commands::vh_pack_subscribe,
            valheim::pack_commands::vh_pack_link_info,
            valheim::pack_commands::vh_pack_servers,
            valheim::pack_commands::vh_pack_browse,
            valheim::pack_commands::vh_pack_set_options,
            valheim::pack_commands::vh_pack_unlink,
            valheim::pack_publish::vh_modhost_accounts,
            valheim::pack_publish::vh_modhost_sign_in,
            valheim::pack_publish::vh_modhost_finish_sign_in,
            valheim::pack_publish::vh_modhost_set_token,
            valheim::pack_publish::vh_modhost_sign_out,
            valheim::pack_publish::vh_pack_contents,
            valheim::pack_publish::vh_pack_author_status,
            valheim::pack_publish::vh_pack_publish,
            valheim::pack_publish::vh_pack_push,
            valheim::pack_publish::vh_pack_set_exclusions,
            valheim::pack_publish::vh_pack_follow_instead,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
