mod app;
mod commands;
mod update;
mod watch;
mod workshop_view;

use strata_core::{context, games, settings};
use tauri::Manager;

fn commands() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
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
        commands::bepinex::bepinex_init,
        commands::bepinex::bepinex_refresh_sources,
        commands::bepinex::bepinex_save_settings,
        commands::bepinex::bepinex_update_profile,
        commands::bepinex::bepinex_install_loader,
        commands::bepinex::bepinex_search,
        commands::bepinex::bepinex_local_readme,
        commands::bepinex::bepinex_clean_cache,
        commands::bepinex::bepinex_launch_command,
        commands::bepinex::bepinex_get_profile,
        commands::bepinex::bepinex_restore_vanilla,
        commands::bepinex::bepinex_console,
        commands::bepinex::bepinex_set_console,
        commands::bepinex::bepinex_local_packages,
        commands::bepinex::bepinex_link_local,
        commands::bepinex::bepinex_sync_linked,
        commands::bepinex::bepinex_inspect_file,
        commands::bepinex::bepinex_install_file,
        commands::bepinex::bepinex_adopt,
        commands::bepinex::bepinex_test_source,
        commands::bepinex::bepinex_source_link_info,
        commands::bepinex::bepinex_other_profiles,
        commands::bepinex::bepinex_import_folder,
        commands::bepinex::bepinex_import_r2z,
        commands::bepinex::bepinex_import_code,
        commands::bepinex::bepinex_export_r2z,
        commands::bepinex::bepinex_r2_code_plan,
        commands::bepinex::bepinex_make_r2_code,
        commands::bepinex::bepinex_nexus_link_info,
        commands::bepinex::bepinex_nexus_install,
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
        commands::packs::code_options,
        commands::packs::code_make,
        commands::packs::code_save,
        commands::packs::code_read,
        commands::packs::code_import,
        commands::accounts::nexus_status,
        commands::accounts::nexus_set_key,
        commands::accounts::nexus_set_links,
        commands::accounts::curseforge_status,
        commands::accounts::curseforge_set_key,
        commands::accounts::steam_key_status,
        commands::accounts::steam_set_key,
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
        commands::steam::workshop_details,
        commands::steam::workshop_show,
        commands::steam::workshop_hide,
        commands::steam::workshop_navigate,
        commands::steam::workshop_history,
        commands::steam::open_in_steam,
        commands::steam::steam_status,
        commands::steam::steam_subscribe,
        commands::steam::steam_unsubscribe,
        commands::steam::steam_update,
        commands::rimworld::rimworld_init,
        commands::rimworld::rimworld_rescan,
        commands::rimworld::rimworld_read_game_list,
        commands::rimworld::rimworld_dismiss_version_warning,
        commands::rimworld::rimworld_rules_info,
        commands::rimworld::rimworld_update_community_rules,
        commands::rimworld::rimworld_get_user_rule,
        commands::rimworld::rimworld_set_user_rule,
        commands::rimworld::rimworld_get_profile,
        commands::rimworld::rimworld_save_profile,
        commands::rimworld::rimworld_apply_profile,
        commands::rimworld::rimworld_set_profile_launch_args,
        commands::rimworld::rimworld_export_profile_file,
        commands::rimworld::rimworld_import_profile,
        commands::rimworld::rimworld_list_saves,
        commands::rimworld::rimworld_read_save,
        commands::rimworld::rimworld_save_settings,
        commands::rimworld::rimworld_detect_paths,
        commands::rimworld::rimworld_steamcmd_download,
        commands::conan::conan_init,
        commands::conan::conan_rescan,
        commands::conan::conan_required,
        commands::conan::conan_get_profile,
        commands::conan::conan_save_profile,
        commands::conan::conan_read_game_list,
        commands::conan::conan_save_settings,
        commands::conan::conan_steamcmd_download,
        commands::minecraft::minecraft_init,
        commands::minecraft::minecraft_save_settings,
        commands::minecraft::minecraft_get_setup,
        commands::minecraft::minecraft_set_setup,
        commands::minecraft::minecraft_versions,
        commands::minecraft::minecraft_loader_versions,
        commands::minecraft::minecraft_check_updates,
        commands::minecraft::minecraft_versions_for,
        commands::skyrim::skyrim_plugins,
        commands::skyrim::skyrim_save_plugins,
        commands::skyrim::skyrim_loot_info,
        commands::skyrim::skyrim_loot_setup,
        commands::skyrim::skyrim_loot_set_path,
    ]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_override = std::env::var_os("STRATA_DATA_DIR");
    // Dev builds and test data folders run on their own: they never hand off to the installed app
    // or take its links over.
    let installed = !cfg!(debug_assertions) && data_override.is_none();
    let games = games::all();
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
            let root = settings::data_root()?;
            app.manage(context::Core::new(root, games, app::Window(app.handle().clone())));
            app.manage(app::Links::default());
            app.manage(update::Found::default());
            if installed {
                if let Err(e) = app::register_strata_links() {
                    eprintln!("{e}");
                }
            }
            let args: Vec<String> = std::env::args().collect();
            app::take_links_from_args(app.handle(), &args);
            watch::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(commands())
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
