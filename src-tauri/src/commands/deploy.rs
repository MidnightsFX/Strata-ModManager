//! Commands of the games whose mods Strata puts into the game folder (`common::deploy`), and
//! browsing Nexus Mods for any game with mods there.

use super::with_game;
use crate::common::deploy::fomod::{Selections, View};
use crate::common::deploy::place::Report;
use crate::common::deploy::{DeployOps, Init, LinkInfo, Waiting};
use crate::common::game::{Game, GameId, NexusGame};
use crate::common::mods::{InstallResult, Scan};
use crate::sources::nexus::{self, NexusPage};
use crate::util::Res;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

fn ops<'a>(app: &'a AppHandle, g: &dyn Game) -> Res<&'a dyn DeployOps> {
    g.deploy(app).ok_or_else(|| format!("Strata does not put {} mods into the game folder.", g.def().name))
}

fn nexus_of(g: &dyn Game) -> Res<NexusGame> {
    g.def().nexus().ok_or_else(|| format!("{} has no mods on Nexus Mods.", g.def().name))
}

#[tauri::command]
pub async fn deploy_init(app: AppHandle, game: GameId) -> Res<Init> {
    with_game(app, game, move |app, g| ops(app, g)?.init(app)).await
}

/// Saves the game's settings, moving the mods when their folder changed, and returns where the
/// game is now.
#[tauri::command]
pub async fn deploy_save_settings(app: AppHandle, game: GameId, settings: serde_json::Value) -> Res<serde_json::Value> {
    with_game(app, game, move |app, g| ops(app, g)?.save_settings(app, settings)).await
}

#[tauri::command]
pub async fn deploy_order_mods(app: AppHandle, game: GameId, profile: String, keys: Vec<String>) -> Res<Scan> {
    with_game(app, game, move |app, g| ops(app, g)?.order_mods(&profile, &keys)).await
}

#[tauri::command]
pub async fn deploy_check_updates(app: AppHandle, game: GameId, profile: String) -> Res<Scan> {
    with_game(app, game, move |app, g| ops(app, g)?.check_updates(&profile)).await
}

#[tauri::command]
pub async fn deploy_install_file(app: AppHandle, game: GameId, profile: String, path: String) -> Res<InstallResult> {
    with_game(app, game, move |app, g| ops(app, g)?.install_file(app, &profile, &PathBuf::from(path))).await
}

#[tauri::command]
pub async fn deploy_reinstall(app: AppHandle, game: GameId, profile: String, key: String) -> Res<InstallResult> {
    with_game(app, game, move |app, g| ops(app, g)?.reinstall(app, &profile, &key)).await
}

#[tauri::command]
pub async fn deploy_apply(app: AppHandle, game: GameId) -> Res<Report> {
    with_game(app, game, move |app, g| ops(app, g)?.deploy()).await
}

#[tauri::command]
pub async fn deploy_purge(app: AppHandle, game: GameId) -> Res<Report> {
    with_game(app, game, move |app, g| ops(app, g)?.purge()).await
}

#[tauri::command]
pub async fn fomod_waiting(app: AppHandle, game: GameId) -> Res<Vec<Waiting>> {
    with_game(app, game, move |app, g| Ok(ops(app, g)?.fomod_waiting())).await
}

#[tauri::command]
pub async fn fomod_view(app: AppHandle, game: GameId, session: u64, selections: Selections) -> Res<View> {
    with_game(app, game, move |app, g| ops(app, g)?.fomod_view(session, &selections)).await
}

#[tauri::command]
pub async fn fomod_answer(app: AppHandle, game: GameId, session: u64, selections: Option<Selections>) -> Res<()> {
    with_game(app, game, move |app, g| ops(app, g)?.fomod_answer(session, selections)).await
}

#[tauri::command]
pub async fn nexus_search(app: AppHandle, game: GameId, text: String, sort: String, offset: usize, adult: bool) -> Res<NexusPage> {
    with_game(app, game, move |_, g| nexus::search(nexus_of(g)?.domain, &text, &sort, offset, 50, adult)).await
}

#[tauri::command]
pub async fn nexus_open_download(app: AppHandle, game: GameId, mod_id: u64, file_id: u64) -> Res<()> {
    with_game(app, game, move |app, g| app.opener().open_url(nexus::manager_download_page(nexus_of(g)?.domain, mod_id, file_id), None::<&str>).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn nexus_link_info(app: AppHandle, game: GameId, link: String) -> Res<LinkInfo> {
    with_game(app, game, move |app, g| ops(app, g)?.nexus_link_info(&link)).await
}

#[tauri::command]
pub async fn nexus_install(app: AppHandle, game: GameId, profile: String, mod_id: u64, file_id: u64, link: Option<String>) -> Res<InstallResult> {
    with_game(app, game, move |app, g| ops(app, g)?.nexus_install(app, &profile, mod_id, file_id, link.as_deref())).await
}
