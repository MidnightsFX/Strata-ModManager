use super::with_game;
use strata_core::common::game::{Game, GameId};
use strata_core::common::mods::Issue;
use strata_core::common::order::{LoadOrder, SortResult};
use strata_core::util::Res;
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
