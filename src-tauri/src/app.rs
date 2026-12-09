//! What belongs to the app rather than to one game: which game is active, the games found on
//! this machine and which of them the user turned off, the welcome setup of a new install, links
//! handed to the app (nxm:// from Nexus Mods, strata:// from mod servers), and imports from other
//! mod managers.

use crate::common::game::{GameDef, GameId, Games};
use crate::common::import::{ImportItem, ImportReport, OtherProfile};
use crate::util::{blocking, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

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
    /// Games the user turned off: they leave the game strip, and links and imports pass them by.
    pub disabled_games: Vec<GameId>,
    /// The welcome setup was finished or skipped. Settings saved before the setup existed lack
    /// it and count as done, so only a new install (no `app.json` yet) shows the setup.
    #[serde(default = "yes")]
    pub onboarded: bool,
}

fn yes() -> bool {
    true
}

impl AppSettings {
    pub fn game_on(&self, id: &GameId) -> bool {
        !self.disabled_games.contains(id)
    }
}

pub struct Shared {
    pub root_dir: PathBuf,
    app: Mutex<AppSettings>,
    /// Links received before the UI asked for them, with the game each one is for (None for the app's own).
    pending_links: Mutex<Vec<(Option<GameId>, AppLink)>>,
}

/// A link handed to the app (nxm:// from Nexus Mods, strata:// from Mod Host servers).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct AppLink {
    pub link: String,
    /// Why no game can open it.
    pub problem: Option<String>,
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

/// Who opens a link: the game whose Nexus domain or modpack community it names, the game whose
/// package sources a `strata://add-source` link adds to (the active one first), or the app itself
/// (None) for a Mod Host sign-in. Err says why no one can.
fn route(games: &[&GameDef], link: &str, active: Option<&GameId>) -> Result<Option<GameId>, String> {
    let id = |g: &&GameDef| Some(GameId::from(g.id));
    if is_nxm(link) {
        let domain = crate::sources::nexus::parse_nxm(link)?.game;
        return games.iter().find(|g| g.nexus().is_some_and(|n| n.domain.eq_ignore_ascii_case(&domain))).map(id).ok_or(format!("Strata does not manage {domain} mods from Nexus Mods."));
    }
    let url = tauri::Url::parse(link.trim()).map_err(|_| "Strata cannot open this link.".to_string())?;
    match url.host_str().unwrap_or_default().to_ascii_lowercase().as_str() {
        "auth" => Ok(None),
        "modpack" => {
            let community = url.query_pairs().find(|(k, _)| k == "community").map(|(_, v)| v.into_owned()).unwrap_or_default();
            games.iter().find(|g| g.community.is_some_and(|c| c == community)).map(id).ok_or(format!("Strata does not follow modpacks for {community}."))
        }
        "add-source" => {
            let takers = || games.iter().filter(|g| g.packages);
            takers().find(|g| active.is_some_and(|a| a.as_str() == g.id)).or_else(|| takers().next()).map(id).ok_or("No game in Strata takes mod sources.".into())
        }
        _ => Err("Strata cannot open this link.".into()),
    }
}

/// Who opens a link, as `route` says, unless that game is turned off.
fn route_on(games: &[&GameDef], link: &str, s: &AppSettings) -> Result<Option<GameId>, String> {
    match route(games, link, s.active_game.as_ref())? {
        Some(game) if !s.game_on(&game) => {
            let name = games.iter().find(|g| g.id == game.as_str()).map_or(game.as_str(), |g| g.name);
            Err(format!("{name} is turned off. Run the setup again from Settings → Games to turn it on."))
        }
        game => Ok(game),
    }
}

/// Queues the links among a command line's arguments for whoever opens them, makes the last
/// game one's game active, and tells the UI (the game, or null for the app's own links).
pub fn take_links_from_args(app: &AppHandle, args: &[String]) {
    let shared = app.state::<Shared>();
    let games: Vec<&GameDef> = app.state::<Games>().iter().map(|g| g.def()).collect();
    let mut s = shared.settings().clone();
    let (mut any, mut last) = (false, None);
    for link in args.iter().filter(|a| is_nxm(a) || crate::sources::is_source_link(a)) {
        let (game, problem) = match route_on(&games, link, &s) {
            Ok(game) => (game, None),
            Err(problem) => (None, Some(problem)),
        };
        shared.pending_links.lock().unwrap_or_else(|e| e.into_inner()).push((game.clone(), AppLink { link: link.clone(), problem }));
        any = true;
        last = game.or(last);
    }
    if !any {
        return;
    }
    if let Some(game) = last.as_ref().filter(|g| s.active_game.as_ref() != Some(*g)) {
        s.active_game = Some(game.clone());
        let _ = shared.save(s);
    }
    let _ = app.emit("app-link", last);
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
    /// The Steam app whose Workshop holds its mods.
    workshop: Option<u32>,
    /// Not turned off by the user.
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    active: GameId,
    games: Vec<GameInfo>,
    version: String,
    /// The welcome setup should show: the app has not run before.
    onboarding: bool,
    /// This copy can update itself from GitHub.
    updates: bool,
}

/// The game to show: the one chosen while it is on, else the first installed game that is on,
/// else the first that is on.
fn active_of(games: &[GameInfo], chosen: Option<&GameId>) -> Option<GameId> {
    let on = || games.iter().filter(|g| g.enabled);
    on().find(|g| Some(&g.id) == chosen).or_else(|| on().find(|g| g.installed)).or_else(|| on().next()).map(|g| g.id.clone())
}

#[tauri::command]
pub async fn app_info(app: AppHandle) -> Res<AppInfo> {
    blocking(move || {
        let s = app.state::<Shared>().settings().clone();
        let games: Vec<GameInfo> = app
            .state::<Games>()
            .iter()
            .map(|g| {
                let found = g.detect(&app);
                let def = g.def();
                let id = GameId::from(def.id);
                let enabled = s.game_on(&id);
                GameInfo { id, name: def.name, installed: found.installed, dir: found.dir, sources: def.sources.iter().map(|s| s.id()).collect(), workshop: def.workshop(), enabled }
            })
            .collect();
        let active = active_of(&games, s.active_game.as_ref()).ok_or("Strata knows no games.")?;
        Ok(AppInfo { active, games, version: app.package_info().version.to_string(), onboarding: !s.onboarded, updates: crate::update::SUPPORTED })
    })
    .await
}

#[tauri::command]
pub async fn set_active_game(app: AppHandle, game: GameId) -> Res<()> {
    let name = app.state::<Games>().get(game.as_str())?.def().name;
    let shared = app.state::<Shared>();
    let mut s = shared.settings().clone();
    if !s.game_on(&game) {
        return Err(format!("{name} is turned off. Run the setup again from Settings → Games to turn it on."));
    }
    s.active_game = Some(game);
    shared.save(s)
}

/// The games to turn off, known ones only and each once; Err when none would stay on.
fn games_off(all: &[&str], disabled: Vec<GameId>) -> Res<Vec<GameId>> {
    let mut off: Vec<GameId> = Vec::new();
    for id in disabled.into_iter().filter(|id| all.contains(&id.as_str())) {
        if !off.contains(&id) {
            off.push(id);
        }
    }
    if off.len() >= all.len() {
        return Err("Keep at least one game turned on.".into());
    }
    Ok(off)
}

/// Turns the games `disabled` off and every other game on. A game turned off stops being the
/// one shown; `app_info` picks another.
#[tauri::command]
pub async fn app_set_games(app: AppHandle, disabled: Vec<GameId>) -> Res<()> {
    let all: Vec<&str> = app.state::<Games>().iter().map(|g| g.def().id).collect();
    let off = games_off(&all, disabled)?;
    let shared = app.state::<Shared>();
    let mut s = shared.settings().clone();
    if s.active_game.as_ref().is_some_and(|g| off.contains(g)) {
        s.active_game = None;
    }
    s.disabled_games = off;
    shared.save(s)
}

/// The welcome setup was finished or skipped: it no longer shows at start-up.
#[tauri::command]
pub async fn app_onboarding_done(shared: State<'_, Shared>) -> Res<()> {
    let mut s = shared.settings().clone();
    s.onboarded = true;
    shared.save(s)
}

/// The links waiting for `game`, or with None the app's own; others stay queued.
#[tauri::command]
pub async fn take_pending_links(shared: State<'_, Shared>, game: Option<GameId>) -> Res<Vec<AppLink>> {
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

/// Other mod managers' profiles that have not been imported, for every game that is on and has
/// any. With `new_only`, only those the start-up dialog has not offered yet, and none after the
/// user said not to ask again.
#[tauri::command]
pub async fn app_import_candidates(app: AppHandle, new_only: bool) -> Res<Vec<ImportCandidate>> {
    blocking(move || {
        let s = app.state::<Shared>().settings().clone();
        if new_only && s.import_prompt_off {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for g in app.state::<Games>().iter().filter(|g| s.game_on(&g.def().id.into())) {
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
    fn links_go_to_the_game_that_opens_them() {
        let games = [&crate::games::rimworld::DEF, &crate::games::valheim::DEF];
        let rim = GameId::from("rimworld");
        let at = |link: &str| route(&games, link, Some(&rim)).map(|g| g.map(|g| g.to_string()));
        assert_eq!(at("nxm://valheim/mods/1/files/2"), Ok(Some("valheim".into())));
        assert_eq!(at("strata://modpack?server=https%3A%2F%2Fmods.example&community=valheim&owner=T&name=P"), Ok(Some("valheim".into())));
        assert_eq!(at("strata://add-source?url=https%3A%2F%2Fmods.example&community=lethal-company"), Ok(Some("valheim".into())));
        assert_eq!(at("strata://auth?server=https%3A%2F%2Fmods.example&code=a&state=b"), Ok(None));
        assert_eq!(at("nxm://fallout4/mods/1/files/2"), Err("Strata does not manage fallout4 mods from Nexus Mods.".into()));
        let both = [&crate::games::skyrim::DEF_LE, &crate::games::skyrim::DEF_SE];
        assert_eq!(route(&both, "nxm://skyrimspecialedition/mods/1/files/2", None), Ok(Some("skyrimse".into())));
        assert_eq!(route(&both, "nxm://skyrim/mods/1/files/2", None), Ok(Some("skyrim".into())));
        assert_eq!(at("strata://modpack?server=https%3A%2F%2Fmods.example&community=lethal-company&owner=T&name=P"), Err("Strata does not follow modpacks for lethal-company.".into()));
        assert_eq!(route(&[&crate::games::rimworld::DEF], "strata://add-source?url=https%3A%2F%2Fmods.example&community=valheim", None), Err("No game in Strata takes mod sources.".into()));
    }

    #[test]
    fn a_game_turned_off_opens_no_links() {
        let games = [&crate::games::rimworld::DEF, &crate::games::valheim::DEF];
        let s = AppSettings { disabled_games: vec!["valheim".into()], ..Default::default() };
        assert_eq!(route_on(&games, "nxm://valheim/mods/1/files/2", &s), Err("Valheim is turned off. Run the setup again from Settings → Games to turn it on.".into()));
        assert_eq!(route_on(&games, "strata://auth?server=https%3A%2F%2Fmods.example&code=a&state=b", &s), Ok(None));
        assert_eq!(route_on(&games, "nxm://valheim/mods/1/files/2", &AppSettings::default()), Ok(Some("valheim".into())));
    }

    #[test]
    fn only_a_new_install_gets_the_welcome_setup() {
        assert!(!AppSettings::default().onboarded);
        assert!(serde_json::from_str::<AppSettings>(r#"{"activeGame":"valheim"}"#).unwrap().onboarded);
        assert!(!serde_json::from_str::<AppSettings>(r#"{"onboarded":false}"#).unwrap().onboarded);
        let dir = std::env::temp_dir().join(format!("strata-onboarding-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!Shared::new(dir.clone()).settings().onboarded);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn info(id: &'static str, installed: bool, enabled: bool) -> GameInfo {
        GameInfo { id: id.into(), name: id, installed, dir: None, sources: vec![], workshop: None, enabled }
    }

    #[test]
    fn the_game_shown_is_one_that_is_on() {
        let games = [info("rimworld", false, true), info("valheim", true, false), info("conan", true, true)];
        let at = |chosen: Option<&str>| active_of(&games, chosen.map(GameId::from).as_ref()).map(|g| g.to_string());
        assert_eq!(at(Some("rimworld")).as_deref(), Some("rimworld"));
        assert_eq!(at(Some("valheim")).as_deref(), Some("conan"));
        assert_eq!(at(None).as_deref(), Some("conan"));
        assert_eq!(active_of(&[info("rimworld", false, true), info("valheim", false, false)], None).map(|g| g.to_string()).as_deref(), Some("rimworld"));
    }

    #[test]
    fn one_game_stays_on() {
        let all = ["rimworld", "valheim", "conan"];
        let off = |ids: &[&str]| games_off(&all, ids.iter().map(|&i| GameId::from(i)).collect()).map(|v| v.iter().map(|g| g.to_string()).collect::<Vec<_>>());
        assert_eq!(off(&["valheim", "valheim", "skyrim"]), Ok(vec!["valheim".to_string()]));
        assert_eq!(off(&[]), Ok(vec![]));
        assert_eq!(off(&["rimworld", "valheim", "conan"]), Err("Keep at least one game turned on.".into()));
    }
}