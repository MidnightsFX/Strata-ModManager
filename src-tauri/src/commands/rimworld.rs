use super::on_core;
use strata_core::games::rimworld::commands as rimworld;
use strata_core::games::rimworld::commands::{ImportRequest, InitData, ProfileChange, SaveDetails, SaveList};
use strata_core::games::rimworld::game::GameEnv;
use strata_core::games::rimworld::profiles::{Profile, ProfileEntry};
use strata_core::games::rimworld::rules::{Rule, RulesInfo};
use strata_core::games::rimworld::scan;
use strata_core::games::rimworld::settings::Settings;
use strata_core::steam::steamcmd::DownloadOutcome;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn rimworld_init(app: AppHandle) -> Res<InitData> {
    on_core(app, rimworld::init).await
}

#[tauri::command]
pub async fn rimworld_rescan(app: AppHandle) -> Res<scan::ScanResult> {
    on_core(app, rimworld::rescan).await
}

#[tauri::command]
pub async fn rimworld_read_game_list(app: AppHandle) -> Res<Option<Vec<String>>> {
    on_core(app, rimworld::read_game_list).await
}

#[tauri::command]
pub async fn rimworld_dismiss_version_warning(app: AppHandle, ids: Vec<String>, dismiss: bool) -> Res<Settings> {
    on_core(app, move |app| rimworld::dismiss_version_warning(app, ids, dismiss)).await
}

#[tauri::command]
pub async fn rimworld_rules_info(app: AppHandle) -> Res<RulesInfo> {
    on_core(app, rimworld::rules_info).await
}

#[tauri::command]
pub async fn rimworld_update_community_rules(app: AppHandle) -> Res<RulesInfo> {
    on_core(app, rimworld::update_community_rules).await
}

#[tauri::command]
pub async fn rimworld_get_user_rule(app: AppHandle, id: String) -> Res<Rule> {
    on_core(app, move |app| rimworld::get_user_rule(app, id)).await
}

#[tauri::command]
pub async fn rimworld_set_user_rule(app: AppHandle, id: String, rule: Rule) -> Res<RulesInfo> {
    on_core(app, move |app| rimworld::set_user_rule(app, id, rule)).await
}

#[tauri::command]
pub async fn rimworld_get_profile(app: AppHandle, id: String) -> Res<Profile> {
    on_core(app, move |app| rimworld::get_profile(app, id)).await
}

#[tauri::command]
pub async fn rimworld_save_profile(app: AppHandle, id: String, mods: Vec<ProfileEntry>, revision: Option<u64>) -> Res<ProfileChange> {
    on_core(app, move |app| rimworld::save_profile(app, id, mods, revision)).await
}

#[tauri::command]
pub async fn rimworld_apply_profile(app: AppHandle, id: String) -> Res<String> {
    on_core(app, move |app| rimworld::apply_profile(app, id)).await
}

#[tauri::command]
pub async fn rimworld_set_profile_launch_args(app: AppHandle, id: String, args: String) -> Res<Profile> {
    on_core(app, move |app| rimworld::set_profile_launch_args(app, id, args)).await
}

#[tauri::command]
pub async fn rimworld_export_profile_code(app: AppHandle, id: String) -> Res<String> {
    on_core(app, move |app| rimworld::export_profile_code(app, id)).await
}

#[tauri::command]
pub async fn rimworld_export_profile_file(app: AppHandle, id: String, path: String) -> Res<()> {
    on_core(app, move |app| rimworld::export_profile_file(app, id, path)).await
}

#[tauri::command]
pub async fn rimworld_import_profile(app: AppHandle, req: ImportRequest) -> Res<ProfileChange> {
    on_core(app, move |app| rimworld::import_profile(app, req)).await
}

#[tauri::command]
pub async fn rimworld_list_saves(app: AppHandle) -> Res<SaveList> {
    on_core(app, rimworld::list_saves).await
}

#[tauri::command]
pub async fn rimworld_read_save(app: AppHandle, path: String) -> Res<SaveDetails> {
    on_core(app, move |app| rimworld::read_save(app, path)).await
}

#[tauri::command]
pub async fn rimworld_save_settings(app: AppHandle, settings: Settings) -> Res<()> {
    on_core(app, move |app| rimworld::save_settings(app, settings)).await
}

#[tauri::command]
pub async fn rimworld_detect_paths() -> Res<GameEnv> {
    rimworld::detect_paths()
}

#[tauri::command]
pub async fn rimworld_steamcmd_download(app: AppHandle, ids: Vec<String>) -> Res<Vec<DownloadOutcome>> {
    on_core(app, move |app| rimworld::steamcmd_download(app, ids)).await
}
