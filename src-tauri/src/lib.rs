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

use tauri::ipc::Invoke;
use tauri::Manager;

/// Entry point of the `--steam-worker` process (see `steam::client`).
pub fn steam_worker(args: &[String]) -> i32 {
    steam::client::worker_main(args)
}

/// Entry point of the `--send-ctrl-c <pid>` process, which stops a dedicated server cleanly.
pub fn send_ctrl_c(pid: u32) -> i32 {
    games::valheim::process::send_ctrl_c(pid)
}

/// The app's own commands, then each game's, found by the `<game id>_` that starts their names.
fn commands(games: &common::game::Games) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    let shared: common::game::Commands = Box::new(tauri::generate_handler![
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
