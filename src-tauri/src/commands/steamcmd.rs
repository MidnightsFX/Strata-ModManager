//! The SteamCMD program every game's Workshop downloads and servers use.

use crate::app::Shared;
use crate::steam::steamcmd;
use crate::util::{blocking, Res};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SteamCmdInfo {
    pub path: String,
    pub installed: bool,
    /// The user chose this program, rather than the copy the app sets up.
    pub chosen: bool,
}

pub fn info(app: &AppHandle) -> SteamCmdInfo {
    let shared = app.state::<Shared>();
    let exe = shared.steamcmd_exe();
    SteamCmdInfo { path: exe.display().to_string(), installed: exe.is_file(), chosen: !exe.starts_with(shared.steamcmd_dir()) }
}

/// One line of SteamCMD's output, sent as the `steamcmd-line` event.
#[derive(Clone, Serialize)]
pub struct LineEvent {
    pub line: String,
}

/// Emits each line SteamCMD prints to the UI.
pub fn emit_lines(app: &AppHandle) -> impl Fn(&str) + '_ {
    move |line| {
        let _ = app.emit("steamcmd-line", LineEvent { line: line.to_string() });
    }
}

#[tauri::command]
pub async fn steamcmd_info(app: AppHandle) -> Res<SteamCmdInfo> {
    Ok(info(&app))
}

/// Downloads or updates the app's own copy.
#[tauri::command]
pub async fn steamcmd_setup(app: AppHandle) -> Res<SteamCmdInfo> {
    blocking(move || {
        steamcmd::install(&app.state::<Shared>().steamcmd_dir(), emit_lines(&app))?;
        Ok(info(&app))
    })
    .await
}

/// Uses the SteamCMD program at `path`, or with None the app's own copy.
#[tauri::command]
pub async fn steamcmd_set_path(app: AppHandle, path: Option<String>) -> Res<SteamCmdInfo> {
    let shared = app.state::<Shared>();
    let mut s = shared.settings().clone();
    s.steamcmd_path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    shared.save(s)?;
    Ok(info(&app))
}
