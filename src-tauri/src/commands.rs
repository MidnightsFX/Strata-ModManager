//! Commands the UI calls. Each one does its file and network work off the UI thread.

use crate::issues::{self, Issue};
use crate::model::{Catalog, ModSource};
use crate::profiles::{self, ExportFile, Profile, ProfileEntry, ProfileSummary, EXPORT_FORMAT};
use crate::rimworld::game::{self, GameEnv, APP_ID};
use crate::rimworld::saves::{self, SaveFolder, SaveSummary};
use crate::rimworld::{import, modsconfig, scan};
use crate::rules::{self, Rule, RulesInfo};
use crate::settings::{Settings, SortMethod};
use crate::sorter::{self, SortResult};
use crate::steam::client;
use crate::steam::steamcmd::{self, DownloadOutcome, SteamCmdInfo};
use crate::steam::webapi::{self, WorkshopItem};
use crate::util::{now, read_json, split_args, workshop_id_from, write_json, Ctx, Res};
use crate::workshop_view;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    /// `<app data>/rimworld`: settings, profiles and rules for this game.
    pub data_dir: PathBuf,
    /// `<app data>`: things shared by every game, like SteamCMD.
    pub root_dir: PathBuf,
    pub inner: Mutex<Inner>,
}

pub struct Inner {
    pub settings: Settings,
    pub env: GameEnv,
    pub catalog: Arc<Catalog>,
    pub rules: Arc<crate::rules::Rules>,
    pub web_cache: HashMap<String, WorkshopItem>,
}

impl AppState {
    pub fn new(root_dir: PathBuf) -> Self {
        let data_dir = root_dir.join("rimworld");
        let settings: Settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let rules = rules::load(&data_dir, settings.use_community_rules);
        AppState {
            data_dir,
            root_dir,
            inner: Mutex::new(Inner {
                env: GameEnv::default(),
                settings,
                catalog: Arc::new(Catalog::default()),
                rules: Arc::new(rules),
                web_cache: HashMap::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_settings(&self, s: &Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), s)
    }

    fn steamcmd_exe(&self, s: &Settings) -> PathBuf {
        s.steamcmd_path
            .as_ref()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root_dir.join("steamcmd").join(steamcmd::exe_name()))
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

fn app_state(app: &AppHandle) -> State<'_, AppState> {
    app.state::<AppState>()
}

// ---- Startup and scanning -------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitData {
    env: GameEnv,
    settings: Settings,
    scan: scan::ScanResult,
    profiles: Vec<ProfileSummary>,
    profile: Profile,
    rules: RulesInfo,
    /// The mod list in the game's own ModsConfig.xml, to spot changes made in game.
    game_list: Option<Vec<String>>,
    steamcmd: SteamCmdInfo,
}

fn allow_assets(app: &AppHandle, env: &GameEnv) {
    let scope = app.asset_protocol_scope();
    for dir in [env.game_dir(), env.workshop_dir()].into_iter().flatten() {
        let _ = scope.allow_directory(&dir, true);
    }
}

fn do_scan(app: &AppHandle) -> scan::ScanResult {
    let state = app_state(app);
    let (env, exe) = {
        let g = state.lock();
        (g.env.clone(), state.steamcmd_exe(&g.settings))
    };
    let result = scan::scan(&env, Some(&steamcmd::content_dir(&exe, APP_ID)));
    state.lock().catalog = Arc::new(Catalog::new(result.mods.clone()));
    result
}

fn game_list(env: &GameEnv) -> Option<Vec<String>> {
    let dir = env.config_dir()?;
    modsconfig::read(&modsconfig::path_in(&dir)).ok().map(|c| c.active)
}

/// The base game and every installed expansion, in load order.
fn base_entries(catalog: &Catalog) -> Vec<ProfileEntry> {
    game::OFFICIAL_IDS
        .iter()
        .filter_map(|id| catalog.get(id))
        .map(|m| ProfileEntry { id: m.id.clone(), workshop_id: None, name: Some(m.name.clone()) })
        .collect()
}

fn ids_to_entries(ids: &[String]) -> Vec<ProfileEntry> {
    ids.iter().map(|id| ProfileEntry { id: id.clone(), ..Default::default() }).collect()
}

#[tauri::command]
pub async fn init(app: AppHandle) -> Res<InitData> {
    blocking(move || {
        let state = app_state(&app);
        let env = {
            let mut g = state.lock();
            g.env = game::detect(&g.settings);
            g.env.clone()
        };
        allow_assets(&app, &env);
        let scan = do_scan(&app);
        let (catalog, mut settings, rules_info) = {
            let g = state.lock();
            (g.catalog.clone(), g.settings.clone(), g.rules.info())
        };

        let data = &state.data_dir;
        let mut all = profiles::list(data);
        let gl = game_list(&env);
        if all.is_empty() {
            // First start: the game's current list becomes the Default profile.
            let mods = match &gl {
                Some(ids) if !ids.is_empty() => ids_to_entries(ids),
                _ => base_entries(&catalog),
            };
            let mut p = profiles::create(data, "Default", mods, false)?;
            profiles::enrich(&mut p.mods, &catalog);
            profiles::save(data, &mut p)?;
            all = vec![p];
        }
        let active_id = settings
            .active_profile
            .clone()
            .filter(|id| all.iter().any(|p| &p.id == id))
            .unwrap_or_else(|| all[0].id.clone());
        let mut profile = profiles::load(data, &active_id)?;
        profiles::enrich(&mut profile.mods, &catalog);
        if settings.active_profile.as_deref() != Some(active_id.as_str()) {
            settings.active_profile = Some(active_id);
            state.save_settings(&settings)?;
            state.lock().settings = settings.clone();
        }

        Ok(InitData {
            steamcmd: steamcmd::info(&state.steamcmd_exe(&settings)),
            env,
            settings,
            scan,
            profiles: all.iter().map(Profile::summary).collect(),
            profile,
            rules: rules_info,
            game_list: gl,
        })
    })
    .await
}

#[tauri::command]
pub async fn rescan(app: AppHandle) -> Res<scan::ScanResult> {
    blocking(move || Ok(do_scan(&app))).await
}

#[tauri::command]
pub async fn read_game_list(app: AppHandle) -> Res<Option<Vec<String>>> {
    let env = app_state(&app).lock().env.clone();
    Ok(game_list(&env))
}

// ---- Load order -----------------------------------------------------------------------------

#[tauri::command]
pub async fn check_order(state: State<'_, AppState>, ids: Vec<String>) -> Res<Vec<Issue>> {
    let (catalog, rules, version, settings) = {
        let g = state.lock();
        (g.catalog.clone(), g.rules.clone(), g.env.version.clone(), g.settings.clone())
    };
    Ok(issues::check(&ids, &catalog, &rules, &version, |p| settings.version_warning_dismissed(p, &version)))
}

/// Dismisses (or brings back) the "not marked for this game version" warning of the given mods,
/// for the installed game version. Returns the updated settings.
#[tauri::command]
pub async fn dismiss_version_warning(state: State<'_, AppState>, ids: Vec<String>, dismiss: bool) -> Res<Settings> {
    // Held throughout, so no other settings change lands between reading and writing.
    let mut g = state.lock();
    let mut settings = g.settings.clone();
    for id in &ids {
        let key = g.catalog.get(id).map(|m| m.package_id.to_lowercase()).unwrap_or_else(|| id.to_lowercase());
        if dismiss {
            settings.version_warnings_dismissed.insert(key, g.env.version.clone());
        } else {
            settings.version_warnings_dismissed.remove(&key);
        }
    }
    state.save_settings(&settings)?;
    g.settings = settings.clone();
    Ok(settings)
}

#[tauri::command]
pub async fn auto_sort(state: State<'_, AppState>, ids: Vec<String>, method: Option<SortMethod>) -> Res<SortResult> {
    let (catalog, rules, default_method) = {
        let g = state.lock();
        (g.catalog.clone(), g.rules.clone(), g.settings.sort_method)
    };
    Ok(sorter::sort(&ids, &catalog, &rules, method.unwrap_or(default_method)))
}

#[tauri::command]
pub async fn rules_info(state: State<'_, AppState>) -> Res<RulesInfo> {
    Ok(state.lock().rules.info())
}

#[tauri::command]
pub async fn update_community_rules(app: AppHandle) -> Res<RulesInfo> {
    blocking(move || {
        let state = app_state(&app);
        rules::download_community(&state.data_dir)?;
        reload_rules(&state);
        let info = state.lock().rules.info();
        Ok(info)
    })
    .await
}

fn reload_rules(state: &AppState) {
    let use_community = state.lock().settings.use_community_rules;
    let r = rules::load(&state.data_dir, use_community);
    state.lock().rules = Arc::new(r);
}

#[tauri::command]
pub async fn get_user_rule(state: State<'_, AppState>, id: String) -> Res<Rule> {
    Ok(state.lock().rules.user.get(&id.to_lowercase()).cloned().unwrap_or_default())
}

#[tauri::command]
pub async fn set_user_rule(state: State<'_, AppState>, id: String, rule: Rule) -> Res<RulesInfo> {
    rules::save_user_rule(&state.data_dir, &id, &rule)?;
    reload_rules(&state);
    Ok(state.lock().rules.info())
}

// ---- Profiles -------------------------------------------------------------------------------

fn summaries(data: &Path) -> Vec<ProfileSummary> {
    profiles::list(data).iter().map(Profile::summary).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChange {
    profile: Profile,
    profiles: Vec<ProfileSummary>,
    /// Where the mod list was written for the game, if it was.
    applied_to: Option<String>,
}

#[tauri::command]
pub async fn get_profile(state: State<'_, AppState>, id: String) -> Res<Profile> {
    let mut p = profiles::load(&state.data_dir, &id)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    Ok(p)
}

#[tauri::command]
pub async fn save_profile(app: AppHandle, profile: Profile) -> Res<ProfileChange> {
    blocking(move || {
        let state = app_state(&app);
        let mut p = profile;
        let (catalog, settings) = {
            let g = state.lock();
            (g.catalog.clone(), g.settings.clone())
        };
        profiles::enrich(&mut p.mods, &catalog);
        profiles::save(&state.data_dir, &mut p)?;
        let applied_to = if settings.apply_on_save && settings.active_profile.as_deref() == Some(p.id.as_str()) {
            Some(apply(&state, &p)?)
        } else {
            None
        };
        Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to })
    })
    .await
}

/// Writes the profile's list where the game will read it. Returns the file written.
fn apply(state: &AppState, p: &Profile) -> Res<String> {
    let (env, catalog) = {
        let g = state.lock();
        (g.env.clone(), g.catalog.clone())
    };
    let save_data = if p.isolated {
        profiles::save_data_dir(&state.data_dir, &p.id)
    } else {
        env.config_dir().ok_or("The game's data folder is unknown. Set it in Settings.")?
    };
    let path = modsconfig::path_in(&save_data);
    let active: Vec<String> = p
        .mods
        .iter()
        .filter(|e| catalog.get(&e.id).is_some_and(|m| m.problem.is_none()))
        .map(|e| e.id.clone())
        .collect();
    // Listing every installed expansion as known stops the game from switching on an
    // expansion the profile leaves off.
    let known_expansions = catalog.mods.iter().filter(|m| m.source == ModSource::Dlc).map(|m| m.id.clone()).collect();
    let existing = modsconfig::read(&path).ok();
    let cfg = modsconfig::ModsConfig {
        version: env.version_full.clone().or_else(|| existing.and_then(|e| e.version)),
        active,
        known_expansions,
    };
    modsconfig::write(&path, &cfg)?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub async fn apply_profile(app: AppHandle, id: String) -> Res<String> {
    blocking(move || {
        let state = app_state(&app);
        let p = profiles::load(&state.data_dir, &id)?;
        apply(&state, &p)
    })
    .await
}

#[tauri::command]
pub async fn launch_game(app: AppHandle, id: String) -> Res<String> {
    blocking(move || {
        let state = app_state(&app);
        let mut p = profiles::load(&state.data_dir, &id)?;
        let written = apply(&state, &p)?;
        let (env, settings) = {
            let g = state.lock();
            (g.env.clone(), g.settings.clone())
        };
        let mut args = split_args(&settings.launch_args);
        args.extend(split_args(&p.launch_args));
        let save_data = p.isolated.then(|| profiles::save_data_dir(&state.data_dir, &p.id));
        game::launch(&env, save_data.as_deref(), &args)?;
        p.last_launched = Some(now());
        profiles::save(&state.data_dir, &mut p)?;
        Ok(written)
    })
    .await
}

/// Sets a profile's own launch options without touching its mod list.
#[tauri::command]
pub async fn set_profile_launch_args(state: State<'_, AppState>, id: String, args: String) -> Res<Profile> {
    let mut p = profiles::load(&state.data_dir, &id)?;
    p.launch_args = args.trim().to_string();
    profiles::save(&state.data_dir, &mut p)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    Ok(p)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRequest {
    name: String,
    /// "base" (game and expansions), "game" (the game's current list) or a profile id to copy.
    /// Ignored when `save` is set.
    from: String,
    isolated: bool,
    /// For isolated profiles: copy mod settings into the new data folder, from the profile
    /// being copied, the save's own data folder, or else the game's.
    copy_settings: bool,
    /// A save (`.rws`) whose mod list the profile starts with.
    #[serde(default)]
    save: Option<String>,
    /// For isolated profiles made from a save: copy the save into the profile to play on there.
    #[serde(default)]
    copy_save: bool,
}

#[tauri::command]
pub async fn create_profile(app: AppHandle, req: CreateRequest) -> Res<ProfileChange> {
    blocking(move || {
        let state = app_state(&app);
        let (env, catalog) = {
            let g = state.lock();
            (g.env.clone(), g.catalog.clone())
        };
        let save = req.save.as_ref().map(PathBuf::from);
        let mut mods = match (&save, req.from.as_str()) {
            (Some(path), _) => saves::mods(path, &catalog)?,
            (None, "base") => base_entries(&catalog),
            (None, "game") => ids_to_entries(&game_list(&env).ok_or("The game's mod list could not be read.")?),
            (None, other) => profiles::load(&state.data_dir, other)?.mods,
        };
        profiles::enrich(&mut mods, &catalog);
        let mut p = profiles::create(&state.data_dir, &req.name, mods, req.isolated)?;
        let own_data = profiles::save_data_dir(&state.data_dir, &p.id);
        if req.isolated && req.copy_settings {
            let from = match &save {
                Some(path) => saves::data_dir_of(path).filter(|d| d.join("Config").is_dir()),
                None => profiles::load(&state.data_dir, &req.from)
                    .ok()
                    .filter(|src| src.isolated)
                    .map(|src| profiles::save_data_dir(&state.data_dir, &src.id)),
            };
            if let Some(from) = from.or_else(|| env.config_dir()) {
                profiles::copy_settings(&from, &own_data)?;
            }
        }
        if let (true, true, Some(path)) = (req.isolated, req.copy_save, &save) {
            let file = path.file_name().ok_or("Bad save path")?;
            let dir = own_data.join("Saves");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::copy(path, dir.join(file)).ctx(|| format!("Could not copy the save into {}", dir.display()))?;
        }
        profiles::save(&state.data_dir, &mut p)?;
        Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to: None })
    })
    .await
}

#[tauri::command]
pub async fn rename_profile(state: State<'_, AppState>, id: String, name: String) -> Res<ProfileChange> {
    let p = profiles::rename(&state.data_dir, &id, &name)?;
    Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to: None })
}

#[tauri::command]
pub async fn delete_profile(state: State<'_, AppState>, id: String) -> Res<Vec<ProfileSummary>> {
    if profiles::list(&state.data_dir).len() <= 1 {
        return Err("The last profile cannot be deleted.".into());
    }
    profiles::delete(&state.data_dir, &id)?;
    Ok(summaries(&state.data_dir))
}

#[tauri::command]
pub async fn set_active_profile(app: AppHandle, id: String) -> Res<ProfileChange> {
    blocking(move || {
        let state = app_state(&app);
        let mut p = profiles::load(&state.data_dir, &id)?;
        let catalog = state.lock().catalog.clone();
        profiles::enrich(&mut p.mods, &catalog);
        let settings = {
            let mut g = state.lock();
            g.settings.active_profile = Some(id);
            g.settings.clone()
        };
        state.save_settings(&settings)?;
        let applied_to = if settings.apply_on_save { Some(apply(&state, &p)?) } else { None };
        Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to })
    })
    .await
}

#[tauri::command]
pub async fn export_profile_code(state: State<'_, AppState>, id: String) -> Res<String> {
    let mut p = profiles::load(&state.data_dir, &id)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    profiles::to_code(&p)
}

#[tauri::command]
pub async fn export_profile_file(state: State<'_, AppState>, id: String, path: String) -> Res<()> {
    let mut p = profiles::load(&state.data_dir, &id)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    let path = PathBuf::from(path);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
        let cfg = modsconfig::ModsConfig {
            version: state.lock().env.version_full.clone(),
            active: p.mods.iter().map(|e| e.id.clone()).collect(),
            known_expansions: vec![],
        };
        return crate::util::write_atomic(&path, modsconfig::render(&cfg).as_bytes());
    }
    write_json(&path, &ExportFile { format: EXPORT_FORMAT.into(), game: "rimworld".into(), name: p.name, mods: p.mods })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    /// "code", "file" or "collection".
    kind: String,
    value: String,
    name: Option<String>,
    isolated: bool,
}

#[tauri::command]
pub async fn import_profile(app: AppHandle, req: ImportRequest) -> Res<ProfileChange> {
    blocking(move || {
        let state = app_state(&app);
        let catalog = state.lock().catalog.clone();
        let (suggested, mut mods) = match req.kind.as_str() {
            "code" => profiles::from_code(&req.value)?,
            "file" => {
                let path = PathBuf::from(&req.value);
                let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into());
                let is_json = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
                if is_json {
                    let f: ExportFile = read_json(&path)?;
                    if f.format != EXPORT_FORMAT {
                        return Err("This JSON file is not an exported profile.".into());
                    }
                    (f.name, f.mods)
                } else {
                    (stem, saves::resolve(import::entries_from_file(&path)?, &catalog))
                }
            }
            "collection" => {
                let id = workshop_id_from(&req.value).ok_or("Paste a collection link or its id.")?;
                let items = webapi::collection_items(&id)?;
                let details = webapi::item_details(std::slice::from_ref(&id)).unwrap_or_default();
                let title = details.first().map(|d| d.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Collection {id}"));
                let names: HashMap<String, String> =
                    webapi::item_details(&items).unwrap_or_default().into_iter().map(|d| (d.id, d.title)).collect();
                let mut mods = base_entries(&catalog);
                for ws in items {
                    let entry = match catalog.by_workshop_id(&ws) {
                        Some(m) => ProfileEntry { id: m.id.clone(), workshop_id: Some(ws), name: Some(m.name.clone()) },
                        None => ProfileEntry { id: format!("steam:{ws}"), name: names.get(&ws).cloned(), workshop_id: Some(ws) },
                    };
                    mods.push(entry);
                }
                (title, mods)
            }
            other => return Err(format!("Unknown import kind {other}")),
        };
        profiles::enrich(&mut mods, &catalog);
        // Pick a free name.
        let base = req.name.filter(|n| !n.trim().is_empty()).unwrap_or(suggested);
        let existing: Vec<String> = profiles::list(&state.data_dir).into_iter().map(|p| p.name.to_lowercase()).collect();
        let mut name = base.clone();
        let mut n = 2;
        while existing.contains(&name.to_lowercase()) {
            name = format!("{base} ({n})");
            n += 1;
        }
        let p = profiles::create(&state.data_dir, &name, mods, req.isolated)?;
        Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to: None })
    })
    .await
}

#[tauri::command]
pub async fn open_profile_folder(app: AppHandle, id: String) -> Res<()> {
    let state = app_state(&app);
    let dir = profiles::dir(&state.data_dir).join(&id);
    app.opener().open_path(dir.display().to_string(), None::<&str>).map_err(|e| e.to_string())
}

// ---- Saves ----------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFolderInfo {
    /// None for the game's own data folder.
    profile_id: Option<String>,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveList {
    saves: Vec<SaveSummary>,
    folders: Vec<SaveFolderInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDetails {
    save: SaveSummary,
    /// The save's mod list in load order, matched to the mods installed now.
    mods: Vec<ProfileEntry>,
}

/// Lets the UI show the screenshots the RimSaves mod keeps next to a data folder's saves.
fn allow_previews(app: &AppHandle, data_dir: &Path) {
    let dir = saves::previews_dir(data_dir);
    if dir.is_dir() {
        let _ = app.asset_protocol_scope().allow_directory(&dir, false);
    }
}

/// Every save in the game's data folder and in each isolated profile's, newest first.
#[tauri::command]
pub async fn list_saves(app: AppHandle) -> Res<SaveList> {
    blocking(move || {
        let state = app_state(&app);
        let env = state.lock().env.clone();
        let mut folders = Vec::new();
        if let Some(dir) = env.config_dir() {
            folders.push(SaveFolder { data_dir: dir, profile_id: None });
        }
        for p in profiles::list(&state.data_dir).into_iter().filter(|p| p.isolated) {
            folders.push(SaveFolder { data_dir: profiles::save_data_dir(&state.data_dir, &p.id), profile_id: Some(p.id) });
        }
        for f in &folders {
            allow_previews(&app, &f.data_dir);
        }
        Ok(SaveList {
            saves: saves::list(&folders),
            folders: folders
                .iter()
                .map(|f| SaveFolderInfo { profile_id: f.profile_id.clone(), path: f.data_dir.join("Saves").display().to_string() })
                .collect(),
        })
    })
    .await
}

/// One save's details and mod list. Only reads the file.
#[tauri::command]
pub async fn read_save(app: AppHandle, path: String) -> Res<SaveDetails> {
    blocking(move || {
        let path = PathBuf::from(path);
        if !saves::is_save(&path) {
            return Err("That is not a RimWorld save (.rws).".into());
        }
        let state = app_state(&app);
        let catalog = state.lock().catalog.clone();
        if let Some(dir) = saves::data_dir_of(&path) {
            allow_previews(&app, &dir);
        }
        let (save, mods) = saves::details(&path, saves::profile_of(&path, &state.data_dir), &catalog)?;
        Ok(SaveDetails { save, mods })
    })
    .await
}

// ---- Settings -------------------------------------------------------------------------------

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: Settings) -> Res<()> {
    state.save_settings(&settings)?;
    let community_changed = {
        let mut g = state.lock();
        let changed = g.settings.use_community_rules != settings.use_community_rules;
        g.settings = settings;
        changed
    };
    if community_changed {
        reload_rules(&state);
    }
    Ok(())
}

#[tauri::command]
pub async fn detect_paths() -> Res<GameEnv> {
    Ok(game::detect(&Settings::default()))
}

// ---- Steam and the Workshop -----------------------------------------------------------------

#[tauri::command]
pub async fn workshop_details(app: AppHandle, ids: Vec<String>, refresh: bool) -> Res<Vec<WorkshopItem>> {
    blocking(move || {
        let state = app_state(&app);
        let missing: Vec<String> = {
            let g = state.lock();
            ids.iter().filter(|id| refresh || !g.web_cache.contains_key(*id)).cloned().collect()
        };
        if !missing.is_empty() {
            let fetched = webapi::item_details(&missing)?;
            let mut g = state.lock();
            for item in fetched {
                g.web_cache.insert(item.id.clone(), item);
            }
        }
        let g = state.lock();
        Ok(ids.iter().filter_map(|id| g.web_cache.get(id).cloned()).collect())
    })
    .await
}

#[tauri::command]
pub async fn workshop_show(app: AppHandle, x: f64, y: f64, width: f64, height: f64, url: Option<String>) -> Res<()> {
    workshop_view::show(&app, x, y, width, height, url.unwrap_or_else(|| workshop_view::home_url(APP_ID)))
}

#[tauri::command]
pub async fn workshop_hide(app: AppHandle) -> Res<()> {
    workshop_view::hide(&app)
}

#[tauri::command]
pub async fn workshop_navigate(app: AppHandle, url: String) -> Res<()> {
    workshop_view::navigate(&app, &url)
}

#[tauri::command]
pub async fn workshop_history(app: AppHandle, action: String) -> Res<()> {
    workshop_view::history(&app, &action)
}

/// Opens an item's page in the Steam client, where it can be subscribed to.
#[tauri::command]
pub async fn open_in_steam(app: AppHandle, workshop_id: String) -> Res<()> {
    if !workshop_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Bad Workshop id".into());
    }
    let url = format!("steam://url/CommunityFilePage/{workshop_id}");
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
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
    let p = PathBuf::from(&path);
    if !p.is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

#[derive(Clone, Serialize)]
struct LineEvent {
    line: String,
}

#[tauri::command]
pub async fn steamcmd_setup(app: AppHandle) -> Res<SteamCmdInfo> {
    blocking(move || {
        let state = app_state(&app);
        let dir = state.root_dir.join("steamcmd");
        let emitter = app.clone();
        let exe = steamcmd::install(&dir, |line| {
            let _ = emitter.emit("steamcmd-line", LineEvent { line: line.to_string() });
        })?;
        Ok(steamcmd::info(&exe))
    })
    .await
}

#[tauri::command]
pub async fn steamcmd_download(app: AppHandle, ids: Vec<String>) -> Res<Vec<DownloadOutcome>> {
    blocking(move || {
        let state = app_state(&app);
        if ids.is_empty() || ids.iter().any(|id| !id.chars().all(|c| c.is_ascii_digit())) {
            return Err("Bad Workshop ids".into());
        }
        let (exe, env) = {
            let g = state.lock();
            (state.steamcmd_exe(&g.settings), g.env.clone())
        };
        let emitter = app.clone();
        let outcomes = steamcmd::download(&exe, APP_ID, &ids, |line| {
            let _ = emitter.emit("steamcmd-line", LineEvent { line: line.to_string() });
        })?;
        let mods_dir = env.game_dir().ok_or("The game folder is unknown.")?.join("Mods");
        let content = steamcmd::content_dir(&exe, APP_ID);
        let mut result = Vec::new();
        for mut o in outcomes {
            if o.ok {
                if let Err(e) = steamcmd::link_into(&mods_dir, &content.join(&o.id), &o.id) {
                    o.ok = false;
                    o.message = e;
                }
            }
            result.push(o);
        }
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn steamcmd_info(state: State<'_, AppState>) -> Res<SteamCmdInfo> {
    let s = state.lock().settings.clone();
    Ok(steamcmd::info(&state.steamcmd_exe(&s)))
}

// ---- Steam client (subscriptions) -----------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamOutcome {
    id: String,
    ok: bool,
    /// For subscribe and update: the files are on disk now.
    installed: bool,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribedItem {
    id: String,
    installed: bool,
    needs_update: bool,
    downloading: bool,
}

/// Runs a Steam worker job, passing its progress to the UI as `steam-progress` events.
fn steam_job(app: &AppHandle, op: &str, ids: &[String]) -> Res<Vec<client::WorkerEvent>> {
    let emitter = app.clone();
    client::run(op, APP_ID, ids, |e| {
        let _ = emitter.emit("steam-progress", e);
    })
}

fn outcomes(ids: &[String], events: &[client::WorkerEvent], expect_answer: bool) -> Vec<SteamOutcome> {
    use client::WorkerEvent as E;
    ids.iter()
        .map(|id| {
            let answer = events.iter().find_map(|e| match e {
                E::Result { id: i, ok, message } if i == id => Some((*ok, message.clone())),
                _ => None,
            });
            let installed = events.iter().any(|e| matches!(e, E::Installed { id: i, .. } if i == id));
            let pending = events.iter().any(|e| matches!(e, E::Pending { id: i } if i == id));
            let (ok, message) = match answer {
                Some((false, m)) => (false, m),
                None if expect_answer => (false, "Steam did not answer.".into()),
                _ if installed => (true, "Installed".into()),
                _ if pending => (true, "Steam is still downloading it.".into()),
                _ => (true, String::new()),
            };
            SteamOutcome { id: id.clone(), ok, installed, message }
        })
        .collect()
}

#[tauri::command]
pub async fn steam_status(app: AppHandle) -> Res<Vec<SubscribedItem>> {
    blocking(move || {
        let events = steam_job(&app, "status", &[])?;
        Ok(events
            .into_iter()
            .filter_map(|e| match e {
                client::WorkerEvent::Item { id, installed, needs_update, downloading } => {
                    Some(SubscribedItem { id, installed, needs_update, downloading })
                }
                _ => None,
            })
            .collect())
    })
    .await
}

/// Subscribes to items and waits for Steam to download them.
#[tauri::command]
pub async fn steam_subscribe(app: AppHandle, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let events = steam_job(&app, "subscribe", &ids)?;
        Ok(outcomes(&ids, &events, true))
    })
    .await
}

/// Unsubscribes, then removes the files.
///
/// Steam accepts the unsubscribe at once but leaves the files on disk until it gets round to
/// it (minutes, or the next restart). The game stops loading the mod right away, so the files
/// are removed here to keep the mod list truthful. Only `<workshop>/<id>` is ever deleted.
#[tauri::command]
pub async fn steam_unsubscribe(app: AppHandle, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let events = steam_job(&app, "unsubscribe", &ids)?;
        let mut result = outcomes(&ids, &events, true);
        let workshop = app_state(&app).lock().env.workshop_dir();
        if let Some(dir) = workshop {
            for o in result.iter_mut().filter(|o| o.ok) {
                let folder = dir.join(&o.id);
                // `run` already checked the id is all digits, so this stays inside the folder.
                if folder.is_dir() {
                    if let Err(e) = std::fs::remove_dir_all(&folder) {
                        o.message = format!("Unsubscribed, but its files could not be removed yet: {e}");
                    }
                }
            }
        }
        Ok(result)
    })
    .await
}

/// Asks Steam to download the latest version of installed items now.
#[tauri::command]
pub async fn steam_update(app: AppHandle, ids: Vec<String>) -> Res<Vec<SteamOutcome>> {
    blocking(move || {
        let events = steam_job(&app, "update", &ids)?;
        Ok(outcomes(&ids, &events, false))
    })
    .await
}
