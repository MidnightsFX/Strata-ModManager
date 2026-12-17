use super::on_core;
use strata_core::games::skyrim::commands as skyrim;
use strata_core::games::skyrim::commands::PluginsView;
use strata_core::games::skyrim::loot;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn skyrim_plugins(app: AppHandle, game: String, profile: String) -> Res<PluginsView> {
    on_core(app, move |app| skyrim::plugins(app, game, profile)).await
}

#[tauri::command]
pub async fn skyrim_save_plugins(app: AppHandle, game: String, profile: String, active: Vec<String>, revision: Option<u64>) -> Res<PluginsView> {
    on_core(app, move |app| skyrim::save_plugins(app, game, profile, active, revision)).await
}

#[tauri::command]
pub async fn skyrim_loot_info(app: AppHandle) -> Res<loot::Info> {
    on_core(app, skyrim::loot_info).await
}

#[tauri::command]
pub async fn skyrim_loot_setup(app: AppHandle) -> Res<loot::Info> {
    on_core(app, skyrim::loot_setup).await
}

#[tauri::command]
pub async fn skyrim_loot_set_path(app: AppHandle, path: Option<String>) -> Res<loot::Info> {
    on_core(app, move |app| skyrim::loot_set_path(app, path)).await
}
