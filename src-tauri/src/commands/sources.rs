//! What a game's mod sources say about their mods.

use super::with_game;
use strata_core::common::game::{source_on, Game, GameId, SourceDef};
use strata_core::common::mods::ModRef;
use strata_core::context::Core;
use strata_core::settings::Shared;
use strata_core::sources::curseforge::{self, Class, Page, Query};
use strata_core::sources::modrinth::{self, MODRINTH};
use strata_core::sources::pending::{self, Pending};
use strata_core::sources::{self, Doc, Like, SourceMod, SourceUpdate};
use super::blocking;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn source_details(app: AppHandle, game: GameId, fetch: ModRef) -> Res<Option<SourceMod>> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.details(&fetch.id)).await
}

#[tauri::command]
pub async fn source_document(app: AppHandle, game: GameId, fetch: ModRef, doc: Doc) -> Res<Option<String>> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.document(&fetch, doc)).await
}

/// The mod's page on its source's site, which may differ from the website its author gave.
#[tauri::command]
pub async fn source_page(app: AppHandle, game: GameId, fetch: ModRef) -> Res<Option<String>> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.page(&fetch.id)).await
}

#[tauri::command]
pub async fn source_like(app: AppHandle, game: GameId, fetch: ModRef) -> Res<Like> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.like(&fetch.id)).await
}

/// Likes the mod on its source's site, or with `on` false takes the like back. `version` is the
/// installed version.
#[tauri::command]
pub async fn source_set_like(app: AppHandle, game: GameId, fetch: ModRef, version: Option<String>, on: bool) -> Res<Like> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.set_like(&fetch.id, version.as_deref(), on)).await
}

/// A description written like a Steam Workshop page's, such as a RimWorld mod's, as safe HTML.
#[tauri::command]
pub async fn workshop_description_html(text: String) -> String {
    sources::markdown::workshop_to_html(&text)
}

/// Asks each source only about its own mods, and only if it has some among `installed`.
#[tauri::command]
pub async fn source_updates(app: AppHandle, game: GameId, installed: Vec<ModRef>) -> Res<Vec<SourceUpdate>> {
    with_game(app, game, move |app, g| {
        let mut out = Vec::new();
        for s in g.sources(app) {
            let mine: Vec<ModRef> = installed.iter().filter(|r| r.source == s.id()).cloned().collect();
            if !mine.is_empty() {
                out.extend(s.updates(&mine)?);
            }
        }
        Ok(out)
    })
    .await
}

/// For each item, the file in the Downloads folder that is it, if the user downloaded it yet.
#[tauri::command]
pub async fn source_pending_find(items: Vec<Pending>) -> Res<Vec<Option<String>>> {
    blocking(move || {
        let Some(dir) = pending::downloads_dir() else { return Ok(vec![None; items.len()]) };
        Ok(pending::find(&dir, &items).into_iter().map(|p| p.map(|p| p.display().to_string())).collect())
    })
    .await
}

fn curseforge(app: &Core, g: &dyn Game) -> Res<(String, u32)> {
    let SourceDef::CurseForge(game) = source_on(app, g, curseforge::CURSEFORGE)? else { unreachable!() };
    let key = curseforge::load_key(&app.state::<Shared>().root_dir).ok_or("Add your CurseForge API key in Settings to browse CurseForge.")?;
    Ok((key, game))
}

#[tauri::command]
pub async fn curseforge_search(app: AppHandle, game: GameId, query: Query) -> Res<Page> {
    with_game(app, game, move |app, g| {
        let (key, game) = curseforge(app, g)?;
        curseforge::search(&key, game, &query)
    })
    .await
}

#[tauri::command]
pub async fn modrinth_search(app: AppHandle, game: GameId, query: modrinth::Query) -> Res<modrinth::Page> {
    with_game(app, game, move |app, g| {
        source_on(app, g, MODRINTH)?;
        modrinth::search(&query)
    })
    .await
}

#[tauri::command]
pub async fn curseforge_classes(app: AppHandle, game: GameId) -> Res<Vec<Class>> {
    with_game(app, game, move |app, g| {
        let (key, game) = curseforge(app, g)?;
        curseforge::classes(&key, game)
    })
    .await
}
