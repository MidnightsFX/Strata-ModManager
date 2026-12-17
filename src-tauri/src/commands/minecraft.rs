use super::on_core;
use strata_core::common::mods::Scan;
use strata_core::common::profiles::ProfileSummary;
use strata_core::games::minecraft::commands as minecraft;
use strata_core::games::minecraft::commands::InitData;
use strata_core::games::minecraft::game::{Env, Loader, Settings, Setup};
use strata_core::games::minecraft::launcher::{GameVersion, LoaderVersion};
use strata_core::sources::Fitting;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn minecraft_init(app: AppHandle) -> Res<InitData> {
    on_core(app, minecraft::init).await
}

#[tauri::command]
pub async fn minecraft_save_settings(app: AppHandle, settings: Settings) -> Res<Env> {
    on_core(app, move |app| minecraft::save_settings(app, settings)).await
}

#[tauri::command]
pub async fn minecraft_get_setup(app: AppHandle, id: String) -> Res<Setup> {
    on_core(app, move |app| minecraft::get_setup(app, id)).await
}

#[tauri::command]
pub async fn minecraft_set_setup(app: AppHandle, id: String, setup: Setup) -> Res<Vec<ProfileSummary>> {
    on_core(app, move |app| minecraft::set_setup(app, id, setup)).await
}

#[tauri::command]
pub async fn minecraft_versions() -> Res<Vec<GameVersion>> {
    minecraft::versions()
}

#[tauri::command]
pub async fn minecraft_loader_versions(loader: Loader, version: String) -> Res<Vec<LoaderVersion>> {
    minecraft::loader_versions(loader, version)
}

#[tauri::command]
pub async fn minecraft_check_updates(app: AppHandle, id: String) -> Res<Scan> {
    on_core(app, move |app| minecraft::check_updates(app, id)).await
}

#[tauri::command]
pub async fn minecraft_versions_for(app: AppHandle, profile: String, source: String, id: String) -> Res<Fitting> {
    on_core(app, move |app| minecraft::versions_for(app, profile, source, id)).await
}
