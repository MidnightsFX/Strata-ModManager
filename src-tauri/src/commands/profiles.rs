use super::with_game;
use strata_core::common::game::{Game, GameId};
use strata_core::common::profiles::{self, AnyProfile, NewProfile, ProfileSummary};
use strata_core::context::Core;
use strata_core::util::Res;
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

fn summaries(app: &Core, g: &dyn Game) -> Vec<ProfileSummary> {
    profiles::summaries(&g.data_dir(app), g.summary_fields())
}

#[tauri::command]
pub async fn profile_list(app: AppHandle, game: GameId) -> Res<Vec<ProfileSummary>> {
    with_game(app, game, |app, g| Ok(summaries(app, g))).await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileCreated {
    id: String,
    profiles: Vec<ProfileSummary>,
}

#[tauri::command]
pub async fn profile_create(app: AppHandle, game: GameId, req: NewProfile) -> Res<ProfileCreated> {
    with_game(app, game, move |app, g| {
        let id = g.create_profile(app, &req)?;
        Ok(ProfileCreated { id, profiles: summaries(app, g) })
    })
    .await
}

#[tauri::command]
pub async fn profile_rename(app: AppHandle, game: GameId, id: String, name: String) -> Res<Vec<ProfileSummary>> {
    with_game(app, game, move |app, g| {
        {
            let _lock = g.profile_lock(app);
            profiles::rename(&g.data_dir(app), &id, &name)?;
        }
        Ok(summaries(app, g))
    })
    .await
}

#[tauri::command]
pub async fn profile_delete(app: AppHandle, game: GameId, id: String) -> Res<Vec<ProfileSummary>> {
    with_game(app, game, move |app, g| {
        {
            let _lock = g.profile_lock(app);
            if profiles::list::<AnyProfile>(&g.data_dir(app)).len() <= 1 {
                return Err("The last profile cannot be deleted.".into());
            }
            g.delete_profile(app, &id)?;
        }
        Ok(summaries(app, g))
    })
    .await
}

/// Returns where the profile's mod list was written for the game, if it was.
#[tauri::command]
pub async fn profile_switch(app: AppHandle, game: GameId, id: String) -> Res<Option<String>> {
    with_game(app, game, move |app, g| g.switch_profile(app, &id)).await
}

#[tauri::command]
pub async fn profile_open_folder(app: AppHandle, game: GameId, id: String) -> Res<()> {
    let dir = with_game(app.clone(), game, move |app, g| profiles::path(&g.data_dir(app), &id)).await?;
    app.opener().open_path(dir.display().to_string(), None::<&str>).map_err(|e| e.to_string())
}
