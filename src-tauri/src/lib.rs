//! Strata: a mod manager for many games.

mod app;
mod archive;
mod commands;
mod common;
mod files;
mod formats;
mod games;
mod modpack;
mod net;
mod secrets;
mod sources;
mod steam;
mod update;
mod util;

use tauri::ipc::Invoke;
use tauri::Manager;

/// Entry point of the `--steam-worker` process (see `steam::client`).
pub fn steam_worker(args: &[String]) -> i32 {
    steam::client::worker_main(args)
}

/// Entry point of the `--send-ctrl-c <pid>` process, which stops a dedicated server cleanly.
pub fn send_ctrl_c(pid: u32) -> i32 {
    common::process::send_ctrl_c(pid)
}

/// The app's own commands, then each game's, found by the `<game id>_` that starts their names.
fn commands(games: &common::game::Games) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    let shared: common::game::Commands = Box::new(tauri::generate_handler![
        app::app_info,
        app::set_active_game,
        app::app_set_games,
        app::app_onboarding_done,
        app::take_pending_links,
        app::app_import_candidates,
        app::app_import_profiles,
        app::app_import_never,
        app::open_url,
        app::open_folder,
        update::app_update_check,
        update::app_update_install,
        commands::profiles::profile_list,
        commands::profiles::profile_create,
        commands::profiles::profile_rename,
        commands::profiles::profile_delete,
        commands::profiles::profile_switch,
        commands::profiles::profile_open_folder,
        commands::sources::source_details,
        commands::sources::source_page,
        commands::sources::source_like,
        commands::sources::source_set_like,
        commands::sources::source_document,
        commands::sources::workshop_description_html,
        commands::sources::source_updates,
        commands::sources::source_pending_find,
        commands::sources::curseforge_search,
        commands::sources::curseforge_classes,
        commands::sources::modrinth_search,
        commands::launch::launch,
        commands::config::config_files,
        commands::config::config_read,
        commands::config::config_write,
        commands::order::order_check,
        commands::order::order_sort,
        commands::server::server_status,
        commands::server::server_command,
        commands::server::server_start,
        commands::server::server_stop,
        commands::server::server_install,
        commands::server::server_options,
        commands::server::server_set_options,
        commands::server::server_log,
        commands::mods::mods_scan,
        commands::mods::mods_set_enabled,
        commands::mods::mods_remove,
        commands::mods::mods_plan,
        commands::mods::mods_plan_updates,
        commands::mods::mods_install,
        commands::mods::mods_install_file,
        commands::deploy::deploy_init,
        commands::deploy::deploy_save_settings,
        commands::deploy::deploy_order_mods,
        commands::deploy::deploy_check_updates,
        commands::deploy::deploy_install_file,
        commands::deploy::deploy_reinstall,
        commands::deploy::deploy_apply,
        commands::deploy::deploy_purge,
        commands::deploy::fomod_waiting,
        commands::deploy::fomod_view,
        commands::deploy::fomod_answer,
        commands::deploy::nexus_search,
        commands::deploy::nexus_open_download,
        commands::deploy::nexus_link_info,
        commands::deploy::nexus_install,
        common::bepinex::commands::bepinex_init,
        common::bepinex::commands::bepinex_refresh_sources,
        common::bepinex::commands::bepinex_save_settings,
        common::bepinex::commands::bepinex_update_profile,
        common::bepinex::commands::bepinex_install_loader,
        common::bepinex::commands::bepinex_search,
        common::bepinex::commands::bepinex_local_readme,
        common::bepinex::commands::bepinex_clean_cache,
        common::bepinex::commands::bepinex_launch_command,
        common::bepinex::commands::bepinex_get_profile,
        common::bepinex::commands::bepinex_restore_vanilla,
        common::bepinex::commands::bepinex_console,
        common::bepinex::commands::bepinex_set_console,
        common::bepinex::commands::bepinex_local_packages,
        common::bepinex::commands::bepinex_link_local,
        common::bepinex::commands::bepinex_sync_linked,
        common::bepinex::commands::bepinex_inspect_file,
        common::bepinex::commands::bepinex_install_file,
        common::bepinex::commands::bepinex_adopt,
        common::bepinex::commands::bepinex_test_source,
        common::bepinex::commands::bepinex_source_link_info,
        common::bepinex::commands::bepinex_other_profiles,
        common::bepinex::commands::bepinex_import_folder,
        common::bepinex::commands::bepinex_import_r2z,
        common::bepinex::commands::bepinex_import_code,
        common::bepinex::commands::bepinex_export_r2z,
        common::bepinex::commands::bepinex_nexus_link_info,
        common::bepinex::commands::bepinex_nexus_install,
        commands::logs::logs_stamp,
        commands::logs::logs_view,
        commands::logs::logs_open,
        commands::logs::logs_hide,
        commands::logs::logs_unhide,
        commands::packs::pack_check,
        commands::packs::pack_apply,
        commands::packs::pack_subscribe,
        commands::packs::pack_link_info,
        commands::packs::pack_servers,
        commands::packs::pack_browse,
        commands::packs::pack_set_options,
        commands::packs::pack_unlink,
        commands::packs::pack_contents,
        commands::packs::pack_makeup,
        commands::packs::pack_author_status,
        commands::packs::pack_publish,
        commands::packs::pack_push,
        commands::packs::pack_set_readme,
        commands::packs::pack_set_icon,
        commands::packs::pack_summary,
        commands::packs::pack_set_exclusions,
        commands::packs::pack_follow_instead,
        commands::accounts::nexus_status,
        commands::accounts::nexus_set_key,
        commands::accounts::nexus_set_links,
        commands::accounts::curseforge_status,
        commands::accounts::curseforge_set_key,
        commands::accounts::modrinth_status,
        commands::accounts::modrinth_set_token,
        commands::accounts::modhost_accounts,
        commands::accounts::modhost_sign_in,
        commands::accounts::modhost_finish_sign_in,
        commands::accounts::modhost_set_token,
        commands::accounts::modhost_sign_out,
        commands::accounts::modhost_servers,
        commands::accounts::modhost_add_server,
        commands::accounts::modhost_remove_server,
        commands::steamcmd::steamcmd_info,
        commands::steamcmd::steamcmd_setup,
        commands::steamcmd::steamcmd_set_path,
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
    ]);
    let per_game: Vec<(String, common::game::Commands)> = games.iter().map(|g| (format!("{}_", g.def().id), g.commands())).collect();
    move |invoke| match per_game.iter().find(|(prefix, _)| invoke.message.command().starts_with(prefix.as_str())) {
        Some((_, handler)) => handler(invoke),
        None => shared(invoke),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_override = std::env::var_os("STRATA_DATA_DIR").map(std::path::PathBuf::from);
    // Dev builds and test data folders run on their own: they never hand off to the installed app
    // or take its links over.
    let installed = !cfg!(debug_assertions) && data_override.is_none();
    let games = games::all();
    let handler = commands(&games);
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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let root = match data_override {
                Some(dir) => dir,
                None => app.path().app_data_dir()?,
            };
            for g in games.iter() {
                g.manage(app.handle(), &root);
            }
            app.manage(games);
            app.manage(app::Shared::new(root));
            app.manage(steam::commands::SteamState::default());
            app.manage(update::Found::default());
            if installed {
                if let Err(e) = app::register_strata_links() {
                    eprintln!("{e}");
                }
            }
            let args: Vec<String> = std::env::args().collect();
            app::take_links_from_args(app.handle(), &args);
            Ok(())
        })
        .invoke_handler(handler)
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
