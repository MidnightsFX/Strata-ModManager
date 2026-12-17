use super::on_core;
use strata_core::common::mods::ModRow;
use strata_core::games::conan::commands as conan;
use strata_core::games::conan::commands::{Entry, InitData, Profile, ProfileChange, RequiredResult};
use strata_core::games::conan::game::{Env, Settings};
use strata_core::steam::steamcmd::DownloadOutcome;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn conan_init(app: AppHandle) -> Res<InitData> {
    on_core(app, conan::init).await
}

#[tauri::command]
pub async fn conan_rescan(app: AppHandle) -> Res<Vec<ModRow>> {
    on_core(app, conan::rescan).await
}

#[tauri::command]
pub async fn conan_required(app: AppHandle, refresh: bool) -> Res<RequiredResult> {
    on_core(app, move |app| conan::required(app, refresh)).await
}

#[tauri::command]
pub async fn conan_get_profile(app: AppHandle, id: String) -> Res<Profile> {
    on_core(app, move |app| conan::get_profile(app, id)).await
}

#[tauri::command]
pub async fn conan_save_profile(app: AppHandle, id: String, mods: Vec<Entry>, revision: Option<u64>) -> Res<ProfileChange> {
    on_core(app, move |app| conan::save_profile(app, id, mods, revision)).await
}

#[tauri::command]
pub async fn conan_read_game_list(app: AppHandle) -> Res<Option<Vec<String>>> {
    on_core(app, conan::read_game_list).await
}

#[tauri::command]
pub async fn conan_save_settings(app: AppHandle, settings: Settings) -> Res<Env> {
    on_core(app, move |app| conan::save_settings(app, settings)).await
}

#[tauri::command]
pub async fn conan_steamcmd_download(app: AppHandle, ids: Vec<String>) -> Res<Vec<DownloadOutcome>> {
    on_core(app, move |app| conan::steamcmd_download(app, ids)).await
}
