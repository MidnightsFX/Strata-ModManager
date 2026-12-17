//! Following and publishing modpacks on Strata Mod Host.

use super::with_game;
use strata_core::common::game::{Game, GameId};
use strata_core::common::profiles::{self, AnyProfile};
use strata_core::context::Core;
use strata_core::modpack::{AuthorStatus, ModpackOps, Origin, PackApplied, PackContents, PackLink, PackLinkInfo, PackMakeup, PackQuery, PackServer, PackStatus, PublishRequest, PushOutcome, SettingRef};
use strata_core::sources::modhost::{self, Listing, Summary};
use super::blocking;
use strata_core::util::Res;
use std::collections::HashMap;
use tauri::AppHandle;

fn ops(g: &dyn Game) -> Res<&dyn ModpackOps> {
    g.modpacks().ok_or_else(|| format!("Strata has no modpacks for {} yet.", g.def().name))
}

/// Changes the profile's tie to its modpack.
fn edit_link(app: &Core, g: &dyn Game, profile: &str, edit: impl FnOnce(&mut Option<PackLink>) -> Res<()>) -> Res<()> {
    ops(g)?;
    let _lock = g.profile_lock(app);
    let data = g.data_dir(app);
    let mut p: AnyProfile = profiles::load(&data, profile)?;
    edit(&mut p.header.modpack)?;
    profiles::save(&data, &mut p)
}

fn linked(link: &mut Option<PackLink>) -> Res<&mut PackLink> {
    link.as_mut().ok_or_else(|| "This profile does not follow or publish a modpack.".into())
}

#[tauri::command]
pub async fn pack_check(app: AppHandle, game: GameId, profile: String) -> Res<Option<PackStatus>> {
    with_game(app, game, move |app, g| ops(g)?.check(app, &profile)).await
}

/// Applies a revision with the subscriber's choices (change id -> take it).
#[tauri::command]
pub async fn pack_apply(app: AppHandle, game: GameId, profile: String, revision: String, choices: HashMap<String, bool>) -> Res<PackApplied> {
    with_game(app, game, move |app, g| ops(g)?.apply(app, &profile, &revision, &choices)).await
}

/// A new profile following a modpack, with its newest revision applied.
#[tauri::command]
pub async fn pack_subscribe(app: AppHandle, game: GameId, origin: Origin, name: String) -> Res<PackApplied> {
    with_game(app, game, move |app, g| ops(g)?.subscribe(app, origin, &name)).await
}

#[tauri::command]
pub async fn pack_link_info(app: AppHandle, game: GameId, link: String) -> Res<PackLinkInfo> {
    with_game(app, game, move |app, g| ops(g)?.link_info(app, &link)).await
}

#[tauri::command]
pub async fn pack_servers(app: AppHandle, game: GameId) -> Res<Vec<PackServer>> {
    with_game(app, game, |app, g| ops(g)?.servers(app)).await
}

/// What a modpack's server says of it now, for its icon; None for a modpack package.
#[tauri::command]
pub async fn pack_summary(origin: Origin) -> Res<Option<Summary>> {
    blocking(move || match origin {
        Origin::Modhost(r) => {
            modhost::check(&r)?;
            modhost::summary(&r).map(Some)
        }
        Origin::Package { .. } => Ok(None),
    })
    .await
}

/// A page of the game's modpacks on a Mod Host server.
#[tauri::command]
pub async fn pack_browse(app: AppHandle, game: GameId, query: PackQuery) -> Res<Listing> {
    with_game(app, game, move |_, g| {
        ops(g)?;
        let community = g.def().community.ok_or("This game has no Mod Host community.")?;
        strata_core::sources::check_url(&query.server)?;
        modhost::list(&query.server, community, &query.text, query.page)
    })
    .await
}

#[tauri::command]
pub async fn pack_set_options(app: AppHandle, game: GameId, profile: String, auto: bool, mirror: bool) -> Res<()> {
    with_game(app, game, move |app, g| {
        edit_link(app, g, &profile, |l| {
            let l = linked(l)?;
            l.auto = auto;
            l.mirror = mirror;
            Ok(())
        })
    })
    .await
}

/// Stops following the modpack; the profile keeps its mods and settings.
#[tauri::command]
pub async fn pack_unlink(app: AppHandle, game: GameId, profile: String) -> Res<()> {
    with_game(app, game, move |app, g| {
        edit_link(app, g, &profile, |l| {
            *l = None;
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub async fn pack_contents(app: AppHandle, game: GameId, profile: String) -> Res<PackContents> {
    with_game(app, game, move |app, g| ops(g)?.contents(app, &profile)).await
}

#[tauri::command]
pub async fn pack_makeup(app: AppHandle, game: GameId, profile: String) -> Res<Option<PackMakeup>> {
    with_game(app, game, move |app, g| ops(g)?.makeup(app, &profile)).await
}

#[tauri::command]
pub async fn pack_author_status(app: AppHandle, game: GameId, profile: String) -> Res<Option<AuthorStatus>> {
    with_game(app, game, move |app, g| ops(g)?.author_status(app, &profile)).await
}

#[tauri::command]
pub async fn pack_publish(app: AppHandle, game: GameId, request: PublishRequest) -> Res<PushOutcome> {
    with_game(app, game, move |app, g| ops(g)?.publish(app, request)).await
}

#[tauri::command]
pub async fn pack_push(app: AppHandle, game: GameId, profile: String, changelog: String, overwrite: bool) -> Res<PushOutcome> {
    with_game(app, game, move |app, g| ops(g)?.push(app, &profile, &changelog, overwrite)).await
}

#[tauri::command]
pub async fn pack_set_readme(app: AppHandle, game: GameId, profile: String, path: String) -> Res<()> {
    with_game(app, game, move |app, g| ops(g)?.set_readme(app, &profile, &path)).await
}

#[tauri::command]
pub async fn pack_set_icon(app: AppHandle, game: GameId, profile: String, path: String) -> Res<()> {
    with_game(app, game, move |app, g| ops(g)?.set_icon(app, &profile, &path)).await
}

/// What the author keeps out of the modpack.
#[tauri::command]
pub async fn pack_set_exclusions(app: AppHandle, game: GameId, profile: String, exclude_mods: Vec<String>, exclude_files: Vec<String>, exclude_settings: Vec<SettingRef>) -> Res<()> {
    with_game(app, game, move |app, g| {
        edit_link(app, g, &profile, |l| {
            let l = linked(l)?;
            if !l.author {
                return Err("This profile does not publish a modpack.".into());
            }
            l.exclude_mods = exclude_mods;
            l.exclude_files = exclude_files;
            l.exclude_settings = exclude_settings;
            Ok(())
        })
    })
    .await
}

/// After someone else published a newer revision: this profile follows the modpack from now
/// on, so that revision is offered as an update, and its own changes stay as local changes.
#[tauri::command]
pub async fn pack_follow_instead(app: AppHandle, game: GameId, profile: String) -> Res<()> {
    with_game(app, game, move |app, g| {
        edit_link(app, g, &profile, |l| {
            let l = linked(l)?;
            l.author = false;
            l.auto = false;
            Ok(())
        })
    })
    .await
}
