//! The SteamCMD program every game's Workshop downloads and servers use.

use crate::app::core;
use strata_core::settings::Shared;
use strata_core::steam::steamcmd::{self, emit_lines, info, SteamCmdInfo};
use super::blocking;
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn steamcmd_info(app: AppHandle) -> Res<SteamCmdInfo> {
    Ok(info(&core(&app)))
}

/// Downloads or updates the app's own copy.
#[tauri::command]
pub async fn steamcmd_setup(app: AppHandle) -> Res<SteamCmdInfo> {
    let app = core(&app);
    blocking(move || {
        steamcmd::install(&app.state::<Shared>().steamcmd_dir(), emit_lines(&app))?;
        Ok(info(&app))
    })
    .await
}

/// Uses the SteamCMD program at `path`, or with None the app's own copy.
#[tauri::command]
pub async fn steamcmd_set_path(app: AppHandle, path: Option<String>) -> Res<SteamCmdInfo> {
    let app = core(&app);
    let shared = app.state::<Shared>();
    let mut s = shared.settings().clone();
    s.steamcmd_path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    shared.save(s)?;
    Ok(info(&app))
}
