use super::on_core;
use crate::workshop_view;
use strata_core::common::game::GameId;
use strata_core::steam::commands as steam;
use strata_core::steam::commands::{SteamOutcome, SubscribedItem};
use strata_core::steam::webapi::WorkshopItem;
use strata_core::util::Res;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn workshop_details(app: AppHandle, ids: Vec<String>, refresh: bool) -> Res<Vec<WorkshopItem>> {
    on_core(app, move |app| steam::workshop_details(app, ids, refresh)).await
}

#[tauri::command]
pub async fn steam_status(app: AppHandle, game: GameId) -> Res<Vec<SubscribedItem>> {
    on_core(app, move |app| steam::status(app, game)).await
}

#[tauri::command]
pub async fn steam_subscribe(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    on_core(app, move |app| steam::subscribe(app, game, ids)).await
}

#[tauri::command]
pub async fn steam_unsubscribe(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    on_core(app, move |app| steam::unsubscribe(app, game, ids)).await
}

#[tauri::command]
pub async fn steam_update(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    on_core(app, move |app| steam::update(app, game, ids)).await
}

#[tauri::command]
pub async fn workshop_show(app: AppHandle, game: GameId, x: f64, y: f64, width: f64, height: f64, url: Option<String>) -> Res<()> {
    let target = steam::target(&crate::app::core(&app), &game)?;
    workshop_view::show(&app, x, y, width, height, url.unwrap_or_else(|| workshop_view::home_url(target.app_id)))
}

#[tauri::command]
pub async fn workshop_hide(app: AppHandle) -> Res<()> {
    workshop_view::hide(&app)
}

#[tauri::command]
pub async fn workshop_navigate(app: AppHandle, url: String) -> Res<()> {
    workshop_view::navigate(&app, &url)
}

#[tauri::command]
pub async fn workshop_history(app: AppHandle, action: String) -> Res<()> {
    workshop_view::history(&app, &action)
}

/// Opens an item's page in the Steam client, where it can be subscribed to.
#[tauri::command]
pub async fn open_in_steam(app: AppHandle, workshop_id: String) -> Res<()> {
    if !workshop_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Bad Workshop id".into());
    }
    let url = format!("steam://url/CommunityFilePage/{workshop_id}");
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}
