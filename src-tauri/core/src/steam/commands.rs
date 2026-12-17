use super::source::ItemCache;
use super::webapi::WorkshopItem;
use super::client;
use crate::common::game::GameId;
use crate::context::{Core, Event};
use crate::util::Res;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;

/// What the Steam commands need to know of a game.
pub struct Target {
    pub app_id: u32,
    /// Where Steam keeps the game's Workshop items.
    pub workshop_dir: Option<PathBuf>,
}

pub fn target(app: &Core, game: &GameId) -> Res<Target> {
    let g = app.games().get(game.as_str())?;
    let def = g.def();
    let app_id = def.workshop().ok_or_else(|| format!("Strata does not manage Steam Workshop items for {}.", def.name))?;
    Ok(Target { app_id, workshop_dir: g.workshop_dir(app) })
}

#[derive(Default)]
pub struct SteamState {
    pub items: Arc<ItemCache>,
}

pub fn workshop_details(app: &Core, ids: Vec<String>, refresh: bool) -> Res<Vec<WorkshopItem>> {
    app.state::<SteamState>().items.get(&ids, refresh)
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
fn steam_job(app: &Core, app_id: u32, op: &str, ids: &[String]) -> Res<Vec<client::WorkerEvent>> {
    client::run(op, app_id, ids, |e| app.emit(Event::SteamProgress(e.clone())))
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

pub fn status(app: &Core, game: GameId) -> Res<Vec<SubscribedItem>> {
    let target = target(app, &game)?;
    let events = steam_job(app, target.app_id, "status", &[])?;
    Ok(events
        .into_iter()
        .filter_map(|e| match e {
            client::WorkerEvent::Item { id, installed, needs_update, downloading } => {
                Some(SubscribedItem { id, installed, needs_update, downloading })
            }
            _ => None,
        })
        .collect())
}

/// Subscribes to items and waits for Steam to download them.
pub fn subscribe(app: &Core, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    let target = target(app, &game)?;
    let events = steam_job(app, target.app_id, "subscribe", &ids)?;
    Ok(outcomes(&ids, &events, true))
}

/// Unsubscribes, then removes the files.
///
/// Steam accepts the unsubscribe at once but leaves the files on disk until it gets round to
/// it (minutes, or the next restart). The game stops loading the mod right away, so the files
/// are removed here to keep the mod list truthful. Only `<workshop>/<id>` is ever deleted.
pub fn unsubscribe(app: &Core, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    let target = target(app, &game)?;
    let events = steam_job(app, target.app_id, "unsubscribe", &ids)?;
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
}

/// Asks Steam to download the latest version of installed items now.
pub fn update(app: &Core, game: GameId, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    let target = target(app, &game)?;
    let events = steam_job(app, target.app_id, "update", &ids)?;
    Ok(outcomes(&ids, &events, false))
}
