//! The commands the UI calls. Those every game answers take the game they are for; a game's
//! own start with its id.

pub mod accounts;
pub mod bepinex;
pub mod conan;
pub mod config;
pub mod deploy;
pub mod launch;
pub mod logs;
pub mod minecraft;
pub mod mods;
pub mod order;
pub mod packs;
pub mod profiles;
pub mod rimworld;
pub mod server;
pub mod skyrim;
pub mod sources;
pub mod steam;
pub mod steamcmd;

use strata_core::common::game::{Game, GameId};
use strata_core::context::Core;
use strata_core::util::Res;
use tauri::AppHandle;

/// Runs a command's file and network work off the async runtime's threads.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

async fn on_core<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&Core) -> Res<T> + Send + 'static) -> Res<T> {
    let app = crate::app::core(&app);
    blocking(move || f(&app)).await
}

/// Runs `f` off the UI thread with the game `game`.
async fn with_game<T: Send + 'static>(app: AppHandle, game: GameId, f: impl FnOnce(&Core, &dyn Game) -> Res<T> + Send + 'static) -> Res<T> {
    let app = crate::app::core(&app);
    blocking(move || f(&app, app.games().get(game.as_str())?)).await
}
