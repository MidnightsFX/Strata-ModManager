use super::with_game;
use crate::common::game::{GameId, LaunchRequest, Launched};
use crate::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn launch(app: AppHandle, game: GameId, profile: String, req: LaunchRequest) -> Res<Launched> {
    with_game(app, game, move |app, g| g.launch(app, &profile, &req)).await
}
