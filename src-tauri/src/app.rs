//! What belongs to the app rather than to one game: which game is active, the games found on
//! this machine, and links handed to the app (nxm:// from Nexus Mods, strata:// from mod servers).

use crate::util::{blocking, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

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
    /// Other managers' profile folders the start-up import has offered (lowercase paths).
    pub import_seen: Vec<String>,
    /// The user asked not to be offered imports at start-up again.
    pub import_prompt_off: bool,
}

pub struct Shared {
    pub root_dir: PathBuf,
    app: Mutex<AppSettings>,
    /// Links received before the UI asked for them.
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

/// Queues the links among a command line's arguments (nxm:// from Nexus Mods, strata:// from mod
/// servers), makes Valheim, which both are for, the active game, and tells the UI.
pub fn take_links_from_args(app: &AppHandle, args: &[String]) {
    let is_link = |a: &&String| a.trim().to_ascii_lowercase().starts_with("nxm://") || crate::sources::is_source_link(a);
    let links: Vec<String> = args.iter().filter(is_link).cloned().collect();
    if links.is_empty() {
        return;
    }
    let shared = app.state::<Shared>();
    shared.pending_links.lock().unwrap_or_else(|e| e.into_inner()).extend(links);
    let mut s = shared.settings().clone();
    if s.active_game != Some(GameId::Valheim) {
        s.active_game = Some(GameId::Valheim);
        let _ = shared.save(s);
    }
    let _ = app.emit("app-link", ());
}

/// Makes strata:// links open this copy of the app, for this Windows user.
pub fn register_strata_links() -> Res<()> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
        let command = format!("\"{exe}\" \"%1\"");
        let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
        let current = hkcu.open_subkey(r"Software\Classes\strata\shell\open\command").ok().and_then(|k| k.get_value::<String, _>("").ok());
        if current.as_deref() == Some(command.as_str()) {
            return Ok(());
        }
        let reg = |e: std::io::Error| format!("Could not register strata:// links: {e}");
        let (key, _) = hkcu.create_subkey(r"Software\Classes\strata").map_err(reg)?;
        key.set_value("", &"URL:Strata Protocol").map_err(reg)?;
        key.set_value("URL Protocol", &"").map_err(reg)?;
        let (cmd, _) = hkcu.create_subkey(r"Software\Classes\strata\shell\open\command").map_err(reg)?;
        cmd.set_value("", &command).map_err(reg)?;
    }
    Ok(())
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
    blocking(move || {
        let rim_settings = app.state::<crate::games::rimworld::commands::AppState>().inner.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let rim = crate::games::rimworld::game::detect(&rim_settings);
        let vh = crate::games::valheim::game::detect(&app.state::<crate::games::valheim::ValheimState>().settings());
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

#[tauri::command]
pub async fn open_url(app: AppHandle, url: String) -> Res<()> {
    let ok = url.starts_with("https://") || url.starts_with("http://") || url.starts_with("steam://");
    if !ok {
        return Err("Only web and Steam links can be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_folder(app: AppHandle, path: String) -> Res<()> {
    if !PathBuf::from(&path).is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidate {
    game: GameId,
    game_name: &'static str,
    #[serde(flatten)]
    profile: crate::games::valheim::import::OtherProfile,
}

/// Other mod managers' profiles that have not been imported, for every game that has any.
/// With `new_only`, only those the start-up dialog has not offered yet, and none after the
/// user said not to ask again.
#[tauri::command]
pub async fn app_import_candidates(app: AppHandle, new_only: bool) -> Res<Vec<ImportCandidate>> {
    blocking(move || {
        let s = app.state::<Shared>().settings().clone();
        if new_only && s.import_prompt_off {
            return Ok(vec![]);
        }
        let valheim = crate::games::valheim::commands::import_candidates(&app.state::<crate::games::valheim::ValheimState>());
        Ok(valheim
            .into_iter()
            .filter(|p| !new_only || !s.import_seen.contains(&p.path.to_lowercase()))
            .map(|profile| ImportCandidate { game: GameId::Valheim, game_name: "Valheim", profile })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    game: GameId,
    path: String,
    name: String,
    manager: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportProgress {
    done: usize,
    total: usize,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameImport {
    game: GameId,
    #[serde(flatten)]
    report: crate::games::valheim::commands::ImportReport,
}

/// Imports the chosen profiles. Every profile the dialog showed (`offered`) counts as offered,
/// so the start-up dialog does not bring the unchosen ones up again.
#[tauri::command]
pub async fn app_import_profiles(app: AppHandle, items: Vec<ImportItem>, offered: Vec<String>) -> Res<Vec<GameImport>> {
    blocking(move || {
        let shared = app.state::<Shared>();
        let mut s = shared.settings().clone();
        for p in offered.iter().map(|p| p.to_lowercase()) {
            if !s.import_seen.contains(&p) {
                s.import_seen.push(p);
            }
        }
        shared.save(s)?;
        let total = items.len();
        let valheim: Vec<(String, String, String)> = items.into_iter().filter(|i| i.game == GameId::Valheim).map(|i| (i.path, i.name, i.manager)).collect();
        let progress = |done: usize, name: &str| {
            let _ = app.emit("app-import", ImportProgress { done, total, name: name.to_string() });
        };
        let report = crate::games::valheim::commands::import_many(&app.state::<crate::games::valheim::ValheimState>(), &valheim, &progress);
        let _ = app.emit("app-import", ImportProgress { done: total, total, name: String::new() });
        Ok(vec![GameImport { game: GameId::Valheim, report }])
    })
    .await
}

/// Stops the start-up dialog from offering imports again (Profiles → Import still works).
#[tauri::command]
pub async fn app_import_never(shared: State<'_, Shared>) -> Res<()> {
    let mut s = shared.settings().clone();
    s.import_prompt_off = true;
    shared.save(s)
}
