use crate::context::Core;
use crate::games::rimworld::issues::{self, Issue};
use crate::common::game::Launched;
use crate::common::mods::InstalledBy;
use crate::games::rimworld::model::Catalog;
use crate::common::profiles::{NewProfile, ProfileSummary};
use crate::games::rimworld::profiles::{self, ExportFile, Profile, ProfileEntry, EXPORT_FORMAT, SUMMARY_FIELDS};
use crate::games::rimworld::game::{self, GameEnv, APP_ID};
use crate::games::rimworld::saves::{self, SaveFolder, SaveSummary};
use crate::games::rimworld::{import, modsconfig, scan};
use crate::games::rimworld::rules::{self, Rule, RulesInfo};
use crate::games::rimworld::settings::{Settings, SortMethod};
use crate::games::rimworld::sorter::{self, SortResult};
use crate::steam::steamcmd::SteamCmdInfo;
use crate::steam::steamcmd::{self, DownloadOutcome};
use crate::steam::webapi;
use crate::util::{now, read_json, split_args, workshop_id_from, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::common::ops::{Ops, OpsGuard};
use std::sync::{Arc, Mutex};

pub struct AppState {
    /// `<app data>/rimworld`: settings, profiles and rules for this game.
    pub data_dir: PathBuf,
    pub inner: Mutex<Inner>,
    ops: Ops,
}

pub struct Inner {
    pub settings: Settings,
    pub env: GameEnv,
    pub catalog: Arc<Catalog>,
    pub rules: Arc<crate::games::rimworld::rules::Rules>,
    /// Whether the game was detected and its mods found since the app started.
    loaded: bool,
}

impl AppState {
    pub fn new(root_dir: PathBuf) -> Self {
        let data_dir = root_dir.join("rimworld");
        let settings: Settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let rules = rules::load(&data_dir, settings.use_community_rules);
        AppState {
            data_dir,
            inner: Mutex::new(Inner {
                env: GameEnv::default(),
                settings,
                catalog: Arc::new(Catalog::default()),
                rules: Arc::new(rules),
                loaded: false,
            }),
            ops: Ops::new(&root_dir.join("rimworld")),
        }
    }

    /// One that has found its mods already, so a test does not look for the real game.
    #[cfg(test)]
    pub fn with_mods(root_dir: PathBuf, catalog: Catalog) -> Self {
        let st = AppState::new(root_dir);
        {
            let mut g = st.lock();
            (g.catalog, g.loaded) = (Arc::new(catalog), true);
            g.env.version = "1.6.4518".into();
        }
        st
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn lock_ops(&self) -> OpsGuard<'_> {
        self.ops.lock()
    }

    fn save_settings(&self, s: &Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), s)
    }

    pub(super) fn reread(&self) {
        let mut g = self.lock();
        if let Ok(s) = read_json(&self.data_dir.join("settings.json")) {
            g.settings = s;
        }
        g.loaded = false;
    }
}

fn steamcmd_exe(app: &Core) -> PathBuf {
    app.state::<crate::settings::Shared>().steamcmd_exe()
}

fn app_state(app: &Core) -> &AppState {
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

fn allow_assets(app: &Core, env: &GameEnv) {
    for dir in [env.game_dir(), env.workshop_dir()].into_iter().flatten() {
        app.allow_files(&dir, true);
    }
}

fn do_scan(app: &Core) -> scan::ScanResult {
    rescan_with(app_state(app), Some(&steamcmd::content_dir(&steamcmd_exe(app), APP_ID)))
}

/// Finds the installed mods again, with the items SteamCMD downloaded into `steamcmd_content`.
pub fn rescan_with(state: &AppState, steamcmd_content: Option<&Path>) -> scan::ScanResult {
    let env = state.lock().env.clone();
    let result = scan::scan(&env, steamcmd_content);
    state.lock().catalog = Arc::new(Catalog::new(result.mods.clone()));
    result
}

/// Detects the game and finds its mods.
pub fn load(state: &AppState, steamcmd_content: Option<&Path>) -> scan::ScanResult {
    {
        let mut g = state.lock();
        g.env = game::detect(&g.settings);
        g.loaded = true;
    }
    rescan_with(state, steamcmd_content)
}

/// The installed mods, loading the game first if nothing has: a modpack link can change a profile
/// before the game's pages were ever opened.
pub fn catalog(state: &AppState, steamcmd_content: Option<&Path>) -> Arc<Catalog> {
    if !state.lock().loaded {
        load(state, steamcmd_content);
    }
    state.lock().catalog.clone()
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
        .map(|m| ProfileEntry { id: m.key.clone(), workshop_id: None, name: Some(m.name.clone()) })
        .collect()
}

fn ids_to_entries(ids: &[String]) -> Vec<ProfileEntry> {
    ids.iter().map(|id| ProfileEntry { id: id.clone(), ..Default::default() }).collect()
}

pub fn init(app: &Core) -> Res<InitData> {
    let state = app_state(app);
    let scan = load(state, Some(&steamcmd::content_dir(&steamcmd_exe(app), APP_ID)));
    let env = state.lock().env.clone();
    allow_assets(app, &env);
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
        .filter(|id| all.iter().any(|p| &p.header.id == id))
        .unwrap_or_else(|| all[0].header.id.clone());
    let mut profile = profiles::load(data, &active_id)?;
    profiles::enrich(&mut profile.mods, &catalog);
    if settings.active_profile.as_deref() != Some(active_id.as_str()) {
        settings.active_profile = Some(active_id);
        state.save_settings(&settings)?;
        state.lock().settings = settings.clone();
    }

    Ok(InitData {
        steamcmd: crate::steam::steamcmd::info(app),
        env,
        settings,
        scan,
        profiles: summaries(data),
        profile,
        rules: rules_info,
        game_list: gl,
    })
}

pub fn rescan(app: &Core) -> Res<scan::ScanResult> {
    Ok(do_scan(app))
}

pub fn read_game_list(app: &Core) -> Res<Option<Vec<String>>> {
    let env = app_state(app).lock().env.clone();
    Ok(game_list(&env))
}

// ---- Load order -----------------------------------------------------------------------------

pub(super) fn check_order(state: &AppState, ids: &[String]) -> Vec<Issue> {
    let (catalog, rules, version, settings) = {
        let g = state.lock();
        (g.catalog.clone(), g.rules.clone(), g.env.version.clone(), g.settings.clone())
    };
    issues::check(ids, &catalog, &rules, &version, |p| settings.version_warning_dismissed(p, &version))
}

/// Dismisses (or brings back) the "not marked for this game version" warning of the given mods,
/// for the installed game version. Returns the updated settings.
pub fn dismiss_version_warning(app: &Core, ids: Vec<String>, dismiss: bool) -> Res<Settings> {
    let state = app.state::<AppState>();
    // Held throughout, so no other settings change lands between reading and writing.
    let mut g = state.lock();
    let mut settings = g.settings.clone();
    for id in &ids {
        let key = g.catalog.get(id).map(|m| m.package.to_lowercase()).unwrap_or_else(|| id.to_lowercase());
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

pub(super) fn auto_sort(state: &AppState, ids: &[String], method: Option<&str>) -> Res<SortResult> {
    let (catalog, rules, default_method) = {
        let g = state.lock();
        (g.catalog.clone(), g.rules.clone(), g.settings.sort_method)
    };
    let method = match method {
        None => default_method,
        Some("alphabetical") => SortMethod::Alphabetical,
        Some("keepOrder") => SortMethod::KeepOrder,
        Some(m) => return Err(format!("RimWorld cannot sort by {m}.")),
    };
    Ok(sorter::sort(ids, &catalog, &rules, method))
}

pub fn rules_info(app: &Core) -> Res<RulesInfo> {
    let info = app.state::<AppState>().lock().rules.info();
    Ok(info)
}

pub fn update_community_rules(app: &Core) -> Res<RulesInfo> {
    let state = app_state(app);
    rules::download_community(&state.data_dir)?;
    reload_rules(state);
    let info = state.lock().rules.info();
    Ok(info)
}

fn reload_rules(state: &AppState) {
    let use_community = state.lock().settings.use_community_rules;
    let r = rules::load(&state.data_dir, use_community);
    state.lock().rules = Arc::new(r);
}

pub fn get_user_rule(app: &Core, id: String) -> Res<Rule> {
    let rule = app.state::<AppState>().lock().rules.user.get(&id.to_lowercase()).cloned().unwrap_or_default();
    Ok(rule)
}

pub fn set_user_rule(app: &Core, id: String, rule: Rule) -> Res<RulesInfo> {
    let state = app.state::<AppState>();
    rules::save_user_rule(&state.data_dir, &id, &rule)?;
    reload_rules(state);
    let info = state.lock().rules.info();
    Ok(info)
}

// ---- Profiles -------------------------------------------------------------------------------

fn summaries(data: &Path) -> Vec<ProfileSummary> {
    crate::common::profiles::summaries(data, SUMMARY_FIELDS)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChange {
    pub profile: Profile,
    pub profiles: Vec<ProfileSummary>,
    /// Where the mod list was written for the game, if it was.
    pub applied_to: Option<String>,
}

pub fn get_profile(app: &Core, id: String) -> Res<Profile> {
    let state = app.state::<AppState>();
    let mut p = profiles::load(&state.data_dir, &id)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    Ok(p)
}

/// Saves the profile's mod list, and writes it for the game when it is the profile in use and the
/// settings say to. `revision` is the profile's when the list was loaded.
pub fn save_profile(app: &Core, id: String, mods: Vec<ProfileEntry>, revision: Option<u64>) -> Res<ProfileChange> {
    let state = app_state(app);
    let (profile, applied_to) = save_mods(state, &id, mods, revision)?;
    Ok(ProfileChange { profiles: summaries(&state.data_dir), profile, applied_to })
}

/// Everything but the mod list comes from disk: the page's copy of the profile may be older than
/// a modpack update, a launch or a change to its launch options.
fn save_mods(state: &AppState, id: &str, mods: Vec<ProfileEntry>, revision: Option<u64>) -> Res<(Profile, Option<String>)> {
    let _ops = state.lock_ops();
    edit_list(state, id, |p| {
        crate::common::profiles::check_revision(&p.header, revision)?;
        p.mods = mods;
        Ok(())
    })
}

pub(super) fn order(state: &AppState, id: &str) -> Res<Vec<String>> {
    Ok(profiles::load(&state.data_dir, id)?.mods.into_iter().map(|e| e.id).collect())
}

pub(super) fn save_order(state: &AppState, id: &str, keys: &[String]) -> Res<()> {
    let _ops = state.lock_ops();
    edit_list(state, id, |p| {
        p.mods = crate::common::order::reorder(std::mem::take(&mut p.mods), |e| &e.id, keys)?;
        Ok(())
    })?;
    Ok(())
}

/// Changes the profile's mod list and saves it, writing it for the game when it is the profile in
/// use and the settings say to. Called with `lock_ops` held.
pub(super) fn edit_list(state: &AppState, id: &str, change: impl FnOnce(&mut Profile) -> Res<()>) -> Res<(Profile, Option<String>)> {
    let (catalog, settings) = {
        let g = state.lock();
        (g.catalog.clone(), g.settings.clone())
    };
    let mut p = profiles::load(&state.data_dir, id)?;
    change(&mut p)?;
    profiles::enrich(&mut p.mods, &catalog);
    profiles::save(&state.data_dir, &mut p)?;
    let applied_to = if settings.apply_on_save && settings.active_profile.as_deref() == Some(id) { Some(apply(state, &p)?) } else { None };
    Ok((p, applied_to))
}

/// Writes the profile's list where the game will read it. Returns the file written.
pub(super) fn apply(state: &AppState, p: &Profile) -> Res<String> {
    let (env, catalog) = {
        let g = state.lock();
        (g.env.clone(), g.catalog.clone())
    };
    let save_data = if p.isolated {
        profiles::save_data_dir(&state.data_dir, &p.header.id)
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
    let known_expansions = catalog.mods.iter().filter(|m| m.installed_by == InstalledBy::Game && m.key != game::OFFICIAL_IDS[0]).map(|m| m.key.clone()).collect();
    let existing = modsconfig::read(&path).ok();
    let cfg = modsconfig::ModsConfig {
        version: env.version_full.clone().or_else(|| existing.and_then(|e| e.version)),
        active,
        known_expansions,
    };
    modsconfig::write(&path, &cfg)?;
    Ok(path.display().to_string())
}

pub fn apply_profile(app: &Core, id: String) -> Res<String> {
    let state = app_state(app);
    let p = profiles::load(&state.data_dir, &id)?;
    apply(state, &p)
}

/// Writes the profile's list for the game and starts it.
pub(super) fn launch(state: &AppState, id: &str) -> Res<Launched> {
    let _ops = state.lock_ops();
    let mut p = profiles::load(&state.data_dir, id)?;
    apply(state, &p)?;
    let (env, settings) = {
        let g = state.lock();
        (g.env.clone(), g.settings.clone())
    };
    let mut args = split_args(&settings.launch_args);
    args.extend(split_args(&p.launch_args));
    let save_data = p.isolated.then(|| profiles::save_data_dir(&state.data_dir, &p.header.id));
    game::launch(&env, save_data.as_deref(), &args)?;
    p.header.last_launched = Some(now());
    profiles::save(&state.data_dir, &mut p)?;
    Ok(Launched::default())
}

/// Sets a profile's own launch options without touching its mod list.
pub fn set_profile_launch_args(app: &Core, id: String, args: String) -> Res<Profile> {
    let state = app.state::<AppState>();
    let _ops = state.lock_ops();
    let mut p = profiles::load(&state.data_dir, &id)?;
    p.launch_args = args.trim().to_string();
    profiles::save(&state.data_dir, &mut p)?;
    profiles::enrich(&mut p.mods, &state.lock().catalog);
    Ok(p)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct CreateOptions {
    /// "base" (the game and its expansions) or "game" (the game's current list), for a profile
    /// that copies neither a profile nor a save.
    start: String,
    /// Its own data folder. A copy follows the profile it copies; a new profile has one.
    isolated: Option<bool>,
    /// For isolated profiles: copy mod settings into the new data folder, from the profile
    /// being copied, the save's own data folder, or else the game's. On unless asked otherwise.
    copy_settings: Option<bool>,
    /// A save (`.rws`) whose mod list the profile starts with.
    save: Option<String>,
    /// For isolated profiles made from a save: copy the save into the profile to play on there.
    copy_save: bool,
}

pub fn create_profile(state: &AppState, req: &NewProfile) -> Res<String> {
    let opts: CreateOptions = if req.options.is_null() { CreateOptions::default() } else { serde_json::from_value(req.options.clone()).map_err(|e| e.to_string())? };
    let (env, catalog) = {
        let g = state.lock();
        (g.env.clone(), g.catalog.clone())
    };
    let source = req.copy_of.as_deref().map(|id| profiles::load(&state.data_dir, id)).transpose()?;
    let save = opts.save.as_ref().map(PathBuf::from);
    let mut mods = match (&save, &source) {
        (Some(path), _) => saves::mods(path, &catalog)?,
        (None, Some(src)) => src.mods.clone(),
        (None, None) if opts.start == "game" => ids_to_entries(&game_list(&env).ok_or("The game's mod list could not be read.")?),
        (None, None) => base_entries(&catalog),
    };
    profiles::enrich(&mut mods, &catalog);
    let isolated = opts.isolated.unwrap_or(source.as_ref().is_none_or(|s| s.isolated));
    let p = profiles::create(&state.data_dir, &req.name, mods, isolated)?;
    let own_data = profiles::save_data_dir(&state.data_dir, &p.header.id);
    if isolated && opts.copy_settings.unwrap_or(true) {
        let from = match (&save, &source) {
            (Some(path), _) => saves::data_dir_of(path).filter(|d| d.join("Config").is_dir()),
            (None, Some(src)) => src.isolated.then(|| profiles::save_data_dir(&state.data_dir, &src.header.id)),
            (None, None) => None,
        };
        if let Some(from) = from.or_else(|| env.config_dir()) {
            profiles::copy_settings(&from, &own_data)?;
        }
    }
    if let (true, true, Some(path)) = (isolated, opts.copy_save, &save) {
        let file = path.file_name().ok_or("Bad save path")?;
        let dir = own_data.join("Saves");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::copy(path, dir.join(file)).ctx(|| format!("Could not copy the save into {}", dir.display()))?;
    }
    Ok(p.header.id)
}

pub fn switch_profile(state: &AppState, id: &str) -> Res<Option<String>> {
    let _ops = state.lock_ops();
    let p = profiles::load(&state.data_dir, id)?;
    let settings = {
        let mut g = state.lock();
        g.settings.active_profile = Some(id.to_string());
        g.settings.clone()
    };
    state.save_settings(&settings)?;
    settings.apply_on_save.then(|| apply(state, &p)).transpose()
}

pub fn export_profile_file(app: &Core, id: String, path: String) -> Res<()> {
    let state = app.state::<AppState>();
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
    write_json(&path, &ExportFile { format: EXPORT_FORMAT.into(), game: "rimworld".into(), name: p.header.name, mods: p.mods })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    /// "code", "file" or "collection".
    pub kind: String,
    pub value: String,
    pub name: Option<String>,
    pub isolated: bool,
}

pub fn import_profile(app: &Core, req: ImportRequest) -> Res<ProfileChange> {
    let state = app_state(app);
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
                    Some(m) => ProfileEntry { id: m.key.clone(), workshop_id: Some(ws), name: Some(m.name.clone()) },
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
    let existing: Vec<String> = profiles::list(&state.data_dir).into_iter().map(|p| p.header.name.to_lowercase()).collect();
    let mut name = base.clone();
    let mut n = 2;
    while existing.contains(&name.to_lowercase()) {
        name = format!("{base} ({n})");
        n += 1;
    }
    let p = profiles::create(&state.data_dir, &name, mods, req.isolated)?;
    Ok(ProfileChange { profiles: summaries(&state.data_dir), profile: p, applied_to: None })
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
fn allow_previews(app: &Core, data_dir: &Path) {
    let dir = saves::previews_dir(data_dir);
    if dir.is_dir() {
        app.allow_files(&dir, false);
    }
}

/// Every save in the game's data folder and in each isolated profile's, newest first.
pub fn list_saves(app: &Core) -> Res<SaveList> {
    let state = app_state(app);
    let env = state.lock().env.clone();
    let mut folders = Vec::new();
    if let Some(dir) = env.config_dir() {
        folders.push(SaveFolder { data_dir: dir, profile_id: None });
    }
    for p in profiles::list(&state.data_dir).into_iter().filter(|p| p.isolated) {
        folders.push(SaveFolder { data_dir: profiles::save_data_dir(&state.data_dir, &p.header.id), profile_id: Some(p.header.id) });
    }
    for f in &folders {
        allow_previews(app, &f.data_dir);
    }
    Ok(SaveList {
        saves: saves::list(&folders),
        folders: folders
            .iter()
            .map(|f| SaveFolderInfo { profile_id: f.profile_id.clone(), path: f.data_dir.join("Saves").display().to_string() })
            .collect(),
    })
}

/// One save's details and mod list. Only reads the file.
pub fn read_save(app: &Core, path: String) -> Res<SaveDetails> {
    let path = PathBuf::from(path);
    if !saves::is_save(&path) {
        return Err("That is not a RimWorld save (.rws).".into());
    }
    let state = app_state(app);
    let catalog = state.lock().catalog.clone();
    if let Some(dir) = saves::data_dir_of(&path) {
        allow_previews(app, &dir);
    }
    let (save, mods) = saves::details(&path, saves::profile_of(&path, &state.data_dir), &catalog)?;
    Ok(SaveDetails { save, mods })
}

// ---- Settings -------------------------------------------------------------------------------

pub fn save_settings(app: &Core, settings: Settings) -> Res<()> {
    let state = app.state::<AppState>();
    state.save_settings(&settings)?;
    let community_changed = {
        let mut g = state.lock();
        let changed = g.settings.use_community_rules != settings.use_community_rules;
        g.settings = settings;
        changed
    };
    if community_changed {
        reload_rules(state);
    }
    Ok(())
}

pub fn detect_paths() -> Res<GameEnv> {
    Ok(game::detect(&Settings::default()))
}

// ---- SteamCMD -------------------------------------------------------------------------------

pub fn steamcmd_download(app: &Core, ids: Vec<String>) -> Res<Vec<DownloadOutcome>> {
    let state = app_state(app);
    if ids.is_empty() || ids.iter().any(|id| !id.chars().all(|c| c.is_ascii_digit())) {
        return Err("Bad Workshop ids".into());
    }
    let env = state.lock().env.clone();
    let exe = steamcmd_exe(app);
    let outcomes = steamcmd::download(&exe, APP_ID, &ids, super::mods::has_about, crate::steam::steamcmd::emit_lines(app))?;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_mods_keeps_the_rest_from_disk() {
        let root = std::env::temp_dir().join(format!("strata-rimworld-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let state = AppState::new(root.clone());
        let id = profiles::create(&state.data_dir, "Main", vec![], false).unwrap().header.id;
        let mut p = profiles::load(&state.data_dir, &id).unwrap();
        p.header.modpack = Some(serde_json::from_value(serde_json::json!({ "origin": { "kind": "modhost", "server": "https://example.test", "community": "c", "owner": "o", "name": "p" }, "applied": "3" })).unwrap());
        p.launch_args = "-quicktest".into();
        profiles::save(&state.data_dir, &mut p).unwrap();

        let entry = ProfileEntry { id: "ludeon.rimworld".into(), ..Default::default() };
        let (saved, applied) = save_mods(&state, &id, vec![entry.clone()], Some(0)).unwrap();
        assert_eq!(saved.header.revision, 1);
        assert!(save_mods(&state, &id, vec![], Some(0)).is_err(), "a list loaded before that save");
        assert_eq!(applied, None);
        let disk = profiles::load(&state.data_dir, &id).unwrap();
        for q in [&saved, &disk] {
            assert_eq!(q.mods, std::slice::from_ref(&entry));
            assert_eq!(q.header.modpack.as_ref().map(|l| l.applied.as_str()), Some("3"));
            assert_eq!(q.launch_args, "-quicktest");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
