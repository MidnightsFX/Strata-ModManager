//! Commands every game answers, each taking the game it is for.

pub mod accounts;
pub mod config;
pub mod deploy;
pub mod launch;
pub mod logs;
pub mod mods;
pub mod order;
pub mod packs;
pub mod profiles;
pub mod server;
pub mod sources;
pub mod steamcmd;

use crate::common::game::{Game, GameId, Games};
use crate::util::{blocking, Res};
use tauri::{AppHandle, Manager};

/// Runs `f` off the UI thread with the game `game`.
async fn with_game<T: Send + 'static>(app: AppHandle, game: GameId, f: impl FnOnce(&AppHandle, &dyn Game) -> Res<T> + Send + 'static) -> Res<T> {
    blocking(move || {
        let games = app.state::<Games>();
        f(&app, games.get(game.as_str())?)
    })
    .await
}
