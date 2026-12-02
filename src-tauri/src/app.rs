//! What belongs to the app rather than to one game: which game is active, the games found on
//! this machine, and nxm:// links handed to the app by Nexus Mods.

use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GameId {
    Rimworld,
    Valheim,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub active_game: Option<GameId>,
    /// The app is registered as the handler of nxm:// links.
    pub nexus_links: bool,
    /// The nxm:// handler that was registered before the app took over, put back when it stops.
    pub nexus_previous_handler: Option<String>,
}

pub struct Shared {
    pub root_dir: PathBuf,
    app: Mutex<AppSettings>,
    /// nxm:// links received before the UI asked for them.
    pending_links: Mutex<Vec<String>>,
}

impl Shared {
    pub fn new(root_dir: PathBuf) -> Self {
        let app = read_json(&root_dir.join("app.json")).unwrap_or_default();
        Shared { root_dir, app: Mutex::new(app), pending_links: Mutex::new(Vec::new()) }
    }

    pub fn settings(&self) -> MutexGuard<'_, AppSettings> {
        self.app.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save(&self, s: AppSettings) -> Res<()> {
        write_json(&self.root_dir.join("app.json"), &s)?;
        *self.settings() = s;
        Ok(())
    }
}

/// Queues the nxm:// links among a command line's arguments and tells the UI.
pub fn take_links_from_args(app: &AppHandle, args: &[String]) {
    let links: Vec<String> = args.iter().filter(|a| a.to_ascii_lowercase().starts_with("nxm://")).cloned().collect();
    if links.is_empty() {
        return;
    }
    let shared = app.state::<Shared>();
    shared.pending_links.lock().unwrap_or_else(|e| e.into_inner()).extend(links);
    let _ = app.emit("nxm-link", ());
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    id: GameId,
    name: &'static str,
    installed: bool,
    dir: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    active: GameId,
    games: Vec<GameInfo>,
    version: String,
}

#[tauri::command]
pub async fn app_info(app: AppHandle) -> Res<AppInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        let rim_settings = app.state::<crate::commands::AppState>().inner.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let rim = crate::rimworld::game::detect(&rim_settings);
        let vh = crate::valheim::game::detect(&app.state::<crate::valheim::ValheimState>().settings());
        let games = vec![
            GameInfo { id: GameId::Rimworld, name: "RimWorld", installed: rim.exe.is_some(), dir: rim.game_dir.clone() },
            GameInfo { id: GameId::Valheim, name: "Valheim", installed: vh.exe.is_some(), dir: vh.game_dir.clone() },
        ];
        let shared = app.state::<Shared>();
        let active = shared.settings().active_game.unwrap_or_else(|| {
            games.iter().find(|g| g.installed).map_or(GameId::Rimworld, |g| g.id)
        });
        Ok(AppInfo { active, games, version: app.package_info().version.to_string() })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn set_active_game(shared: State<'_, Shared>, game: GameId) -> Res<()> {
    let mut s = shared.settings().clone();
    s.active_game = Some(game);
    shared.save(s)
}

#[tauri::command]
pub async fn take_pending_links(shared: State<'_, Shared>) -> Res<Vec<String>> {
    Ok(std::mem::take(&mut *shared.pending_links.lock().unwrap_or_else(|e| e.into_inner())))
}

#[cfg(windows)]
fn nxm_command() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Classes\nxm\shell\open\command").ok()?.get_value::<String, _>("").ok()
}

/// Whether nxm:// links open this copy of the app.
pub fn nxm_registered() -> bool {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else { return false };
        nxm_command().is_some_and(|c| c.to_lowercase().contains(&exe.display().to_string().to_lowercase()))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Makes this app the handler of nxm:// links (for this Windows user), or hands them back to
/// whichever program had them before.
pub fn set_nxm_handler(app: &AppHandle, on: bool) -> Res<()> {
    #[cfg(not(windows))]
    {
        let _ = (app, on);
        Err("Handling nxm:// links is only set up on Windows so far.".into())
    }
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let shared = app.state::<Shared>();
        let mut s = shared.settings().clone();
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
        let (classes, _) = winreg::RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Classes").map_err(|e| e.to_string())?;
        let reg = |e: std::io::Error| format!("Could not change the nxm:// link handler: {e}");
        if on {
            if let Some(current) = nxm_command().filter(|c| !c.to_lowercase().contains(&exe.to_lowercase())) {
                s.nexus_previous_handler = Some(current);
            }
            let (key, _) = classes.create_subkey("nxm").map_err(reg)?;
            key.set_value("", &"URL:NXM Protocol").map_err(reg)?;
            key.set_value("URL Protocol", &"").map_err(reg)?;
            let (cmd, _) = classes.create_subkey(r"nxm\shell\open\command").map_err(reg)?;
            cmd.set_value("", &format!("\"{exe}\" \"%1\"")).map_err(reg)?;
            s.nexus_links = true;
        } else {
            if nxm_registered() {
                match s.nexus_previous_handler.take() {
                    Some(prev) => {
                        let (cmd, _) = classes.create_subkey(r"nxm\shell\open\command").map_err(reg)?;
                        cmd.set_value("", &prev).map_err(reg)?;
                    }
                    None => classes.delete_subkey_all("nxm").map_err(reg)?,
                }
            }
            s.nexus_links = false;
        }
        shared.save(s)
    }
}
