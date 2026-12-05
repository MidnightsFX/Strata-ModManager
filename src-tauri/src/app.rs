//! What belongs to the app rather than to one game: which game is active, the games found on
//! this machine, links handed to the app (nxm:// from Nexus Mods, strata:// from mod servers),
//! and imports from other mod managers.

use crate::common::game::{GameDef, GameId, Games};
use crate::common::import::{ImportItem, ImportReport, OtherProfile};
use crate::util::{blocking, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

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
    /// A SteamCMD program the user chose; otherwise the copy the app sets up is used.
    pub steamcmd_path: Option<String>,
}

pub struct Shared {
    pub root_dir: PathBuf,
    app: Mutex<AppSettings>,
    /// Links received before the UI asked for them, with the game each one is for.
    pending_links: Mutex<Vec<(GameId, String)>>,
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

    /// Where the app sets up its own copy of SteamCMD.
    pub fn steamcmd_dir(&self) -> PathBuf {
        self.root_dir.join("steamcmd")
    }

    pub fn steamcmd_exe(&self) -> PathBuf {
        self.settings()
            .steamcmd_path
            .clone()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.steamcmd_dir().join(crate::steam::steamcmd::exe_name()))
    }
}

fn is_nxm(link: &str) -> bool {
    link.trim().to_ascii_lowercase().starts_with("nxm://")
}

/// The game a link is for: an nxm:// link by its Nexus domain, a strata:// link by the community
/// it names. A link that names neither (a Mod Host sign-in), or names a game Strata does not
/// manage, goes to the active game if it takes links, else to the first game that does; that
/// game says what it cannot use.
fn game_for_link(games: &[&GameDef], link: &str, active: Option<&GameId>) -> Option<GameId> {
    let named = if is_nxm(link) {
        let domain = crate::sources::nexus::parse_nxm(link).ok().map(|l| l.game);
        games.iter().find(|g| domain.is_some() && g.nexus().map(|n| n.domain) == domain.as_deref())
    } else {
        let community = tauri::Url::parse(link.trim()).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "community").map(|(_, v)| v.into_owned()));
        games.iter().find(|g| community.is_some() && g.community == community.as_deref())
    };
    named
        .or_else(|| games.iter().find(|g| active.is_some_and(|a| a.as_str() == g.id) && g.takes_links()))
        .or_else(|| games.iter().find(|g| g.takes_links()))
        .map(|g| GameId::from(g.id))
}

/// Queues the links among a command line's arguments for the games they are for, makes the last
/// one's game active, and tells the UI which game that is.
pub fn take_links_from_args(app: &AppHandle, args: &[String]) {
    let shared = app.state::<Shared>();
    let games: Vec<&GameDef> = app.state::<Games>().iter().map(|g| g.def()).collect();
    let mut s = shared.settings().clone();
    let mut last = None;
    for link in args.iter().filter(|a| is_nxm(a) || crate::sources::is_source_link(a)) {
        let Some(game) = game_for_link(&games, link, s.active_game.as_ref()) else { continue };
        shared.pending_links.lock().unwrap_or_else(|e| e.into_inner()).push((game.clone(), link.clone()));
        last = Some(game);
    }
    let Some(game) = last else { return };
    if s.active_game.as_ref() != Some(&game) {
        s.active_game = Some(game.clone());
        let _ = shared.save(s);
    }
    let _ = app.emit("app-link", game);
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
    /// The ids of the sources `GameDef` names.
    sources: Vec<&'static str>,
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
        let games: Vec<GameInfo> = app
            .state::<Games>()
            .iter()
            .map(|g| {
                let found = g.detect(&app);
                let def = g.def();
                GameInfo { id: def.id.into(), name: def.name, installed: found.installed, dir: found.dir, sources: def.sources.iter().map(|s| s.id()).collect() }
            })
            .collect();
        let chosen = app.state::<Shared>().settings().active_game.clone().filter(|id| games.iter().any(|g| g.id == *id));
        let active = chosen.or_else(|| games.iter().find(|g| g.installed).or(games.first()).map(|g| g.id.clone())).ok_or("Strata knows no games.")?;
        Ok(AppInfo { active, games, version: app.package_info().version.to_string() })
    })
    .await
}

#[tauri::command]
pub async fn set_active_game(app: AppHandle, game: GameId) -> Res<()> {
    app.state::<Games>().get(game.as_str())?;
    let shared = app.state::<Shared>();
    let mut s = shared.settings().clone();
    s.active_game = Some(game);
    shared.save(s)
}

/// The links waiting for `game`; links for other games stay queued.
#[tauri::command]
pub async fn take_pending_links(shared: State<'_, Shared>, game: GameId) -> Res<Vec<String>> {
    let mut pending = shared.pending_links.lock().unwrap_or_else(|e| e.into_inner());
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *pending).into_iter().partition(|(g, _)| *g == game);
    *pending = rest;
    Ok(mine.into_iter().map(|(_, link)| link).collect())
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
    profile: OtherProfile,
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
        let mut out = Vec::new();
        for g in app.state::<Games>().iter() {
            let Some(importer) = g.importer() else { continue };
            let new = importer.candidates(&app).into_iter().filter(|p| !new_only || !s.import_seen.contains(&p.path.to_lowercase()));
            out.extend(new.map(|profile| ImportCandidate { game: g.def().id.into(), game_name: g.def().name, profile }));
        }
        Ok(out)
    })
    .await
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
    report: ImportReport,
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
        let progress = |done: usize, name: &str| {
            let _ = app.emit("app-import", ImportProgress { done, total, name: name.to_string() });
        };
        let mut reports = Vec::new();
        let mut done = 0;
        for g in app.state::<Games>().iter() {
            let game = GameId::from(g.def().id);
            let mine: Vec<ImportItem> = items.iter().filter(|i| i.game == game).cloned().collect();
            let Some(importer) = g.importer().filter(|_| !mine.is_empty()) else { continue };
            let report = importer.import(&app, &mine, &|i, name| progress(done + i, name));
            done += mine.len();
            reports.push(GameImport { game, report });
        }
        progress(total, "");
        Ok(reports)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_go_to_the_game_they_name_or_one_that_takes_links() {
        let games = [&crate::games::rimworld::DEF, &crate::games::valheim::DEF];
        let rim = GameId::from("rimworld");
        let at = |link: &str, active: Option<&GameId>| game_for_link(&games, link, active).map(|g| g.to_string());
        assert_eq!(at("nxm://valheim/mods/1/files/2", Some(&rim)).as_deref(), Some("valheim"));
        assert_eq!(at("strata://modpack?server=https%3A%2F%2Fmods.example&community=valheim&owner=T&name=P", Some(&rim)).as_deref(), Some("valheim"));
        assert_eq!(at("strata://auth?server=https%3A%2F%2Fmods.example&code=a&state=b", Some(&rim)).as_deref(), Some("valheim"));
        assert_eq!(at("strata://add-source?url=https%3A%2F%2Fmods.example&community=lethal-company", None).as_deref(), Some("valheim"));
        assert_eq!(at("nxm://skyrim/mods/1/files/2", Some(&"valheim".into())).as_deref(), Some("valheim"));
    }
}