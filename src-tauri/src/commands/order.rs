use super::with_game;
use crate::common::game::{Game, GameId};
use crate::common::mods::Issue;
use crate::common::order::{LoadOrder, SortResult};
use crate::util::Res;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn LoadOrder> {
    g.load_order().ok_or_else(|| format!("{} has no load order.", g.def().name))
}

#[tauri::command]
pub async fn order_check(app: AppHandle, game: GameId, keys: Vec<String>) -> Res<Vec<Issue>> {
    with_game(app, game, move |app, g| ops(g)?.check(app, &keys)).await
}

#[tauri::command]
pub async fn order_sort(app: AppHandle, game: GameId, keys: Vec<String>, method: Option<String>) -> Res<SortResult> {
    with_game(app, game, move |app, g| ops(g)?.sort(app, &keys, method.as_deref())).await
}
