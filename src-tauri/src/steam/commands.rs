//! The Steam commands every Workshop game shares: item details, the Workshop browser, and
//! subscriptions through the Steam client.

use super::webapi::{self, WorkshopItem};
use super::{client, workshop_view};
use crate::common::game::{GameId, Games};
use crate::util::{blocking, Res};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

/// What the Steam commands need to know of a game.
struct Target {
    app_id: u32,
    /// Where Steam keeps the game's Workshop items.
    workshop_dir: Option<PathBuf>,
}

fn target(app: &AppHandle, game: &GameId) -> Res<Target> {
    let games = app.state::<Games>();
    let g = games.get(game.as_str())?;
    let def = g.def();
    let app_id = def.workshop.ok_or_else(|| format!("Strata does not manage Steam Workshop items for {}.", def.name))?;
    Ok(Target { app_id, workshop_dir: g.workshop_dir(app) })
}

/// Workshop item details fetched this session; item ids are the same for every game.
#[derive(Default)]
pub struct SteamState {
    web_cache: Mutex<HashMap<String, WorkshopItem>>,
}

impl SteamState {
    fn cache(&self) -> MutexGuard<'_, HashMap<String, WorkshopItem>> {
        self.web_cache.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
pub async fn workshop_details(app: AppHandle, ids: Vec<String>, refresh: bool) -> Res<Vec<WorkshopItem>> {
    blocking(move || {
        let state = app.state::<SteamState>();
        let missing: Vec<String> = {
            let cache = state.cache();
            ids.iter().filter(|id| refresh || !cache.contains_key(*id)).cloned().collect()
        };
        if !missing.is_empty() {
            let fetched = webapi::item_details(&missing)?;
            let mut cache = state.cache();
            for item in fetched {
                cache.insert(item.id.clone(), item);
            }
        }
        let cache = state.cache();
        Ok(ids.iter().filter_map(|id| cache.get(id).cloned()).collect())
    })
    .await
}

#[tauri::command]
pub async fn workshop_show(app: AppHandle, game: GameId, x: f64, y: f64, width: f64, height: f64, url: Option<String>) -> Res<()> {
    let target = target(&app, &game)?;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamOutcome {
    id: String,
    ok: bool,
    /// For subscribe and update: the files are on disk now.
    installed: bool,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribedItem {
    id: String,
    installed: bool,
    needs_update: bool,
    downloading: bool,
}

/// Runs a Steam worker job, passing its progress to the UI as `steam-progress` events.
fn steam_job(app: &AppHandle, app_id: u32, op: &str, ids: &[String]) -> Res<Vec<client::WorkerEvent>> {
    let emitter = app.clone();
    client::run(op, app_id, ids, |e| {
        let _ = emitter.emit("steam-progress", e);
    })
}

fn outcomes(ids: &[String], events: &[client::WorkerEvent], expect_answer: bool) -> Vec<SteamOutcome> {
    use client::WorkerEvent as E;
    ids.iter()
        .map(|id| {
            let answer = events.iter().find_map(|e| match e {
                E::Result { id: i, ok, message } if i == id => Some((*ok, message.clone())),
                _ => None,
            });
            let installed = events.iter().any(|e| matches!(e, E::Installed { id: i, .. } if i == id));
            let pending = events.iter().any(|e| matches!(e, E::Pending { id: i } if i == id));
            let (ok, message) = match answer {
                Some((false, m)) => (false, m),
                None if expect_answer => (false, "Steam did not answer.".into()),
                _ if installed => (true, "Installed".into()),
                _ if pending => (true, "Steam is still downloading it.".into()),
                _ => (true, String::new()),
            };
            SteamOutcome { id: id.clone(), ok, installed, message }
        })
        .collect()
}

#[tauri::command]
pub async fn steam_status(app: AppHandle, game: GameId) -> Res<Vec<SubscribedItem>> {
    blocking(move || {
        let target = target(&app, &game)?;
        let events = steam_job(&app, target.app_id, "status", &[])?;
        Ok(events
            .into_iter()
            .filter_map(|e| match e {
                client::WorkerEvent::Item { id, installed, needs_update, downloading } => {
                    Some(SubscribedItem { id, installed, needs_update, downloading })
                }
                _ => None,
            })
            .collect())
    })
    .await
}

/// Subscribes to items and waits for Steam to download them.
#[tauri::command]
pub async fn steam_subscribe(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let target = target(&app, &game)?;
        let events = steam_job(&app, target.app_id, "subscribe", &ids)?;
        Ok(outcomes(&ids, &events, true))
    })
    .await
}

/// Unsubscribes, then removes the files.
///
/// Steam accepts the unsubscribe at once but leaves the files on disk until it gets round to
/// it (minutes, or the next restart). The game stops loading the mod right away, so the files
/// are removed here to keep the mod list truthful. Only `<workshop>/<id>` is ever deleted.
#[tauri::command]
pub async fn steam_unsubscribe(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let target = target(&app, &game)?;
        let events = steam_job(&app, target.app_id, "unsubscribe", &ids)?;
        let mut result = outcomes(&ids, &events, true);
        if let Some(dir) = target.workshop_dir {
            for o in result.iter_mut().filter(|o| o.ok) {
                let folder = dir.join(&o.id);
                // `run` already checked the id is all digits, so this stays inside the folder.
                if folder.is_dir() {
                    if let Err(e) = std::fs::remove_dir_all(&folder) {
                        o.message = format!("Unsubscribed, but its files could not be removed yet: {e}");
                    }
                }
            }
        }
        Ok(result)
    })
    .await
}

/// Asks Steam to download the latest version of installed items now.
#[tauri::command]
pub async fn steam_update(app: AppHandle, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let target = target(&app, &game)?;
        let events = steam_job(&app, target.app_id, "update", &ids)?;
        Ok(outcomes(&ids, &events, false))
    })
    .await
}
