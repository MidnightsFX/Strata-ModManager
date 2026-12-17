use super::with_game;
use strata_core::common::config::{self, ConfigContent, ConfigList, ConfigOps};
use strata_core::common::game::{Game, GameId};
use strata_core::util::Res;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn ConfigOps> {
    g.config().ok_or_else(|| format!("{} has no settings files to edit here.", g.def().name))
}

#[tauri::command]
pub async fn config_files(app: AppHandle, game: GameId, profile: String) -> Res<ConfigList> {
    with_game(app, game, move |app, g| {
        let c = ops(g)?;
        Ok(config::list(&c.dir(app, &profile)?, &c.owners(app, &profile)?))
    })
    .await
}

#[tauri::command]
pub async fn config_read(app: AppHandle, game: GameId, profile: String, path: String) -> Res<ConfigContent> {
    with_game(app, game, move |app, g| config::read(&ops(g)?.dir(app, &profile)?, &path)).await
}

/// Saves new values of settings (section, key, value), or the whole text when `text` is given.
#[tauri::command]
pub async fn config_write(app: AppHandle, game: GameId, profile: String, path: String, changes: Vec<(String, String, String)>, text: Option<String>) -> Res<ConfigContent> {
    with_game(app, game, move |app, g| config::write(&ops(g)?.dir(app, &profile)?, &path, &changes, text)).await
}
