use super::with_game;
use crate::common::game::{Game, GameId};
use crate::common::server::{self, LogChunk, ServerOps, ServerStatus};
use crate::util::Res;
use std::path::Path;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn ServerOps> {
    g.server().ok_or_else(|| format!("Strata does not run a {} server.", g.def().name))
}

#[tauri::command]
pub async fn server_status(app: AppHandle, game: GameId) -> Res<ServerStatus> {
    with_game(app, game, |app, g| ops(g)?.status(app)).await
}

#[tauri::command]
pub async fn server_command(app: AppHandle, game: GameId, profile: String) -> Res<String> {
    with_game(app, game, move |app, g| ops(g)?.command(app, &profile)).await
}

#[tauri::command]
pub async fn server_start(app: AppHandle, game: GameId, profile: String, replace_foreign: bool) -> Res<ServerStatus> {
    with_game(app, game, move |app, g| ops(g)?.start(app, &profile, replace_foreign)).await
}

/// Asks the server to save and quit, or with `force` kills it.
#[tauri::command]
pub async fn server_stop(app: AppHandle, game: GameId, force: bool) -> Res<ServerStatus> {
    with_game(app, game, move |app, g| ops(g)?.stop(app, force)).await
}

/// The server's log from byte `from` on.
#[tauri::command]
pub async fn server_log(app: AppHandle, game: GameId, from: u64) -> Res<LogChunk> {
    with_game(app, game, move |app, g| match ops(g)?.status(app)?.log {
        Some(log) => server::read_log(Path::new(&log), from),
        None => Ok(LogChunk { text: String::new(), next: 0 }),
    })
    .await
}
