use super::with_game;
use strata_core::common::game::GameId;
use strata_core::common::trouble::{self, LogView};
use strata_core::util::Res;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

/// Changes when one of the profile's logs does.
#[tauri::command]
pub async fn logs_stamp(app: AppHandle, game: GameId, profile: String) -> Res<String> {
    with_game(app, game, move |app, g| Ok(trouble::stamp(&g.logs(app, &profile)))).await
}

/// The lines around `line` of one of the profile's logs.
#[tauri::command]
pub async fn logs_view(app: AppHandle, game: GameId, profile: String, path: String, line: u32) -> Res<LogView> {
    with_game(app, game, move |app, g| trouble::view(&g.logs(app, &profile), &path, line, 400)).await
}

/// Opens one of the profile's logs in the program the system opens such files with.
#[tauri::command]
pub async fn logs_open(app: AppHandle, game: GameId, profile: String, path: String) -> Res<()> {
    let opener = app.clone();
    with_game(app, game, move |app, g| {
        if !g.logs(app, &profile).iter().any(|f| f.path == std::path::Path::new(&path)) {
            return Err("That is not one of this profile's logs.".into());
        }
        opener.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
    })
    .await
}

/// Hides a problem one of the profile's logs shows: with `ignore`, in every profile from now on;
/// otherwise until the game runs again.
#[tauri::command]
pub async fn logs_hide(app: AppHandle, game: GameId, profile: String, path: String, message: String, ignore: bool) -> Res<()> {
    with_game(app, game, move |app, g| trouble::hide(&g.data_dir(app), &g.logs(app, &profile), &path, &message, ignore)).await
}

/// Shows a problem the user hid again.
#[tauri::command]
pub async fn logs_unhide(app: AppHandle, game: GameId, message: String) -> Res<()> {
    with_game(app, game, move |app, g| trouble::unhide(&g.data_dir(app), &message)).await
}
