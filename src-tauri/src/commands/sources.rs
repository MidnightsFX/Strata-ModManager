//! What a game's mod sources say about their mods.

use super::with_game;
use crate::common::game::GameId;
use crate::common::mods::ModRef;
use crate::sources::{self, Doc, SourceMod, SourceUpdate};
use crate::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn source_details(app: AppHandle, game: GameId, fetch: ModRef) -> Res<Option<SourceMod>> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.details(&fetch.id)).await
}

#[tauri::command]
pub async fn source_document(app: AppHandle, game: GameId, fetch: ModRef, doc: Doc) -> Res<Option<String>> {
    with_game(app, game, move |app, g| sources::find(&g.sources(app), &fetch)?.document(&fetch, doc)).await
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
