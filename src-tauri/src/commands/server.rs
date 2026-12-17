use super::with_game;
use strata_core::common::game::{Game, GameId};
use strata_core::common::server::{self, LogChunk, ServerOps, ServerStatus};
use strata_core::settings::Shared;
use strata_core::steam::steamcmd::{self, emit_lines};
use strata_core::util::Res;
use serde_json::Value;
use std::path::Path;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn ServerOps> {
    g.server().ok_or_else(|| format!("Strata does not run a {} server.", g.def().name))
}

#[tauri::command]
pub async fn server_status(app: AppHandle, game: GameId) -> Res<ServerStatus> {
    with_game(app, game, |app, g| Ok(server::status(app, g, ops(g)?))).await
}

#[tauri::command]
pub async fn server_command(app: AppHandle, game: GameId, profile: String) -> Res<String> {
    with_game(app, game, move |app, g| server::command(app, g, ops(g)?, &profile)).await
}

#[tauri::command]
pub async fn server_start(app: AppHandle, game: GameId, profile: String, replace_foreign: bool) -> Res<ServerStatus> {
    with_game(app, game, move |app, g| server::start(app, g, ops(g)?, &profile, replace_foreign)).await
}

/// Asks the server to save and quit, or with `force` kills it.
#[tauri::command]
pub async fn server_stop(app: AppHandle, game: GameId, force: bool) -> Res<ServerStatus> {
    with_game(app, game, move |app, g| server::stop(app, g, ops(g)?, force)).await
}

/// Installs or updates Strata's own copy of the server, setting up SteamCMD first if the user
/// chose no copy of their own. SteamCMD's output comes as `steamcmd-line` events.
#[tauri::command]
pub async fn server_install(app: AppHandle, game: GameId) -> Res<ServerStatus> {
    with_game(app, game, |app, g| {
        let shared = app.state::<Shared>();
        let mut exe = shared.steamcmd_exe();
        if !exe.is_file() && shared.settings().steamcmd_path.is_none() {
            exe = steamcmd::install(&shared.steamcmd_dir(), emit_lines(app))?;
        }
        server::install(app, g, ops(g)?, &exe, emit_lines(app))
    })
    .await
}

#[tauri::command]
pub async fn server_options(app: AppHandle, game: GameId, profile: String) -> Res<Value> {
    with_game(app, game, move |app, g| ops(g)?.options(app, &profile)).await
}

/// Returns the options as saved.
#[tauri::command]
pub async fn server_set_options(app: AppHandle, game: GameId, profile: String, options: Value) -> Res<Value> {
    with_game(app, game, move |app, g| {
        let ops = ops(g)?;
        ops.set_options(app, &profile, options)?;
        ops.options(app, &profile)
    })
    .await
}

/// The server's log from byte `from` on.
#[tauri::command]
pub async fn server_log(app: AppHandle, game: GameId, from: u64) -> Res<LogChunk> {
    with_game(app, game, move |app, g| match server::status(app, g, ops(g)?).log {
        Some(log) => server::read_log(Path::new(&log), from),
        None => Ok(LogChunk { text: String::new(), next: 0 }),
    })
    .await
}
