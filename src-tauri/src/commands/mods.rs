use super::with_game;
use strata_core::common::game::{Game, GameId};
use strata_core::common::mods::{InstallResult, ModRef, ModsOps, Scan};
use strata_core::sources::resolve::{Plan, PlanItem, Request};
use strata_core::util::Res;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn ModsOps> {
    g.mods().ok_or_else(|| format!("Strata does not install {} mods into profiles.", g.def().name))
}

#[tauri::command]
pub async fn mods_scan(app: AppHandle, game: GameId, profile: String) -> Res<Scan> {
    with_game(app, game, move |app, g| ops(g)?.scan(app, &profile)).await
}

#[tauri::command]
pub async fn mods_set_enabled(app: AppHandle, game: GameId, profile: String, keys: Vec<String>, enabled: bool) -> Res<Scan> {
    with_game(app, game, move |app, g| ops(g)?.set_enabled(app, &profile, &keys, enabled)).await
}

#[tauri::command]
pub async fn mods_remove(app: AppHandle, game: GameId, profile: String, keys: Vec<String>) -> Res<Scan> {
    with_game(app, game, move |app, g| ops(g)?.remove(app, &profile, &keys)).await
}

#[tauri::command]
pub async fn mods_plan(app: AppHandle, game: GameId, profile: String, requests: Vec<Request>) -> Res<Plan> {
    with_game(app, game, move |app, g| ops(g)?.plan(app, &profile, &requests)).await
}

/// Updates for the given mods (all of them when `keys` is None), with what they need.
#[tauri::command]
pub async fn mods_plan_updates(app: AppHandle, game: GameId, profile: String, keys: Option<Vec<String>>) -> Res<Plan> {
    with_game(app, game, move |app, g| ops(g)?.plan_updates(app, &profile, keys.as_deref())).await
}

/// Downloads and installs a plan's items, sending `mods-progress` events.
#[tauri::command]
pub async fn mods_install(app: AppHandle, game: GameId, profile: String, items: Vec<PlanItem>) -> Res<InstallResult> {
    with_game(app, game, move |app, g| ops(g)?.install(app, &profile, &items)).await
}

/// Installs a mod from a file the user downloaded, such as one the Pending dialog found.
#[tauri::command]
pub async fn mods_install_file(app: AppHandle, game: GameId, profile: String, fetch: ModRef, path: String) -> Res<InstallResult> {
    with_game(app, game, move |app, g| ops(g)?.install_file(app, &profile, &fetch, std::path::Path::new(&path))).await
}
