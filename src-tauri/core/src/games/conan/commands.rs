//! Conan Exiles' own commands, and the state they share.

use super::game::{self, Env, Settings, APP_ID};
use super::required::{self, Cache};
use super::scan::{self, Catalog};
use super::server::ServerOptions;
use super::{check, modlist, rules};
use crate::context::Core;
use crate::steam::steamcmd::SteamCmdInfo;
use crate::common::mods::{Issue, ModRow};
use crate::common::profiles::{self, NewProfile, ProfileFile, ProfileHeader, ProfileSummary};
use crate::steam::steamcmd::{self, DownloadOutcome};
use crate::steam::webapi;
use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::common::ops::{Ops, OpsGuard};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The mod's key: its Workshop id, or `local:<file>`.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    /// Mods in load order: a later one overrides an earlier one.
    pub mods: Vec<Entry>,
    pub server: ServerOptions,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

pub struct ConanState {
    pub data_dir: PathBuf,
    inner: Mutex<Inner>,
    ops: Ops,
}

pub struct Inner {
    pub settings: Settings,
    pub env: Env,
    pub catalog: Arc<Catalog>,
    pub required: Cache,
    /// Whether the game was detected and its mods found since the app started.
    loaded: bool,
}

impl ConanState {
    pub fn new(data_dir: PathBuf) -> Self {
        let settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let required = required::load(&data_dir);
        let ops = Ops::new(&data_dir);
        ConanState { data_dir, inner: Mutex::new(Inner { env: Env::default(), settings, catalog: Arc::default(), required, loaded: false }), ops }
    }

    /// One that has found its mods already, so a test does not look for the real game.
    #[cfg(test)]
    pub fn with_mods(data_dir: PathBuf, catalog: Catalog) -> Self {
        let st = ConanState::new(data_dir);
        {
            let mut g = st.lock();
            (g.catalog, g.loaded) = (Arc::new(catalog), true);
        }
        st
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn lock_ops(&self) -> OpsGuard<'_> {
        self.ops.lock()
    }

    fn save_settings(&self, s: Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), &s)?;
        self.lock().settings = s;
        Ok(())
    }

    pub(super) fn reread(&self) {
        let mut g = self.lock();
        if let Ok(s) = read_json(&self.data_dir.join("settings.json")) {
            g.settings = s;
        }
        g.loaded = false;
    }
}

fn state(app: &Core) -> &ConanState {
    app.state::<ConanState>()
}

fn steamcmd_content(app: &Core) -> PathBuf {
    steamcmd::content_dir(&app.state::<crate::settings::Shared>().steamcmd_exe(), APP_ID)
}

fn rescan_catalog(app: &Core) -> Arc<Catalog> {
    rescan_with(state(app), Some(&steamcmd_content(app)))
}

/// Detects the game and finds its mods.
pub fn load(st: &ConanState, steamcmd_content: Option<&Path>) -> Arc<Catalog> {
    {
        let mut g = st.lock();
        g.env = game::detect(&g.settings);
        g.loaded = true;
    }
    rescan_with(st, steamcmd_content)
}

/// The installed mods, loading the game first if nothing has: a modpack link can change a profile
/// before the game's pages were ever opened.
pub fn catalog(st: &ConanState, steamcmd_content: Option<&Path>) -> Arc<Catalog> {
    let known = {
        let g = st.lock();
        g.loaded.then(|| g.catalog.clone())
    };
    known.unwrap_or_else(|| load(st, steamcmd_content))
}

/// Finds the installed mods again, with the items SteamCMD downloaded into `steamcmd_content`.
pub fn rescan_with(st: &ConanState, steamcmd_content: Option<&Path>) -> Arc<Catalog> {
    let (env, required) = {
        let g = st.lock();
        (g.env.clone(), g.required.clone())
    };
    let c = Arc::new(scan::scan(&env, steamcmd_content, &required));
    st.lock().catalog = c.clone();
    c
}

pub fn load_profile(st: &ConanState, id: &str) -> Res<Profile> {
    let mut p: Profile = profiles::load(&st.data_dir, id)?;
    tidy_entries(&mut p.mods, &st.lock().catalog);
    Ok(p)
}

pub fn store_profile(st: &ConanState, p: &mut Profile) -> Res<()> {
    tidy_entries(&mut p.mods, &st.lock().catalog);
    profiles::save(&st.data_dir, p)
}

/// The folder of a profile's server settings files.
pub fn settings_dir(st: &ConanState, id: &str) -> PathBuf {
    profiles::dir(&st.data_dir).join(id).join("server")
}

/// Drops a mod listed twice, and keeps the name of each installed mod in its entry, so the list
/// can still name it when the mod is gone.
fn tidy_entries(mods: &mut Vec<Entry>, c: &Catalog) {
    let mut seen = std::collections::HashSet::new();
    mods.retain(|e| seen.insert(e.id.clone()));
    for e in mods {
        if let Some(m) = c.get(&e.id) {
            e.name = Some(m.name.clone());
        }
    }
}

/// The paks of a profile's mods in load order. `what` names where they go, for the error that
/// lists mods that are not installed.
pub fn paks(st: &ConanState, p: &Profile, what: &str) -> Res<Vec<PathBuf>> {
    let c = st.lock().catalog.clone();
    let missing: Vec<String> = p.mods.iter().filter(|e| c.pak(&e.id).is_none()).map(|e| e.name.clone().unwrap_or_else(|| check::label(&c, &e.id))).collect();
    if !missing.is_empty() {
        return Err(format!("Install these mods before starting {what}: {}.", missing.join(", ")));
    }
    Ok(p.mods.iter().filter_map(|e| c.pak(&e.id)).collect())
}

fn list_path(st: &ConanState) -> Res<PathBuf> {
    let dir = st.lock().env.mods_dir().ok_or("The game folder is unknown. Set it in Settings.")?;
    Ok(dir.join(modlist::FILE))
}

/// Writes the profile's list to the game's `modlist.txt`, leaving out mods that are not
/// installed. Returns the file written.
pub fn apply(st: &ConanState, p: &Profile) -> Res<String> {
    let c = st.lock().catalog.clone();
    let path = list_path(st)?;
    modlist::write(&path, &p.mods.iter().filter_map(|e| c.pak(&e.id)).collect::<Vec<_>>())?;
    Ok(path.display().to_string())
}

/// The keys of the mods in the game's own `modlist.txt`.
fn game_list(st: &ConanState) -> Option<Vec<String>> {
    let paks = modlist::read(&list_path(st).ok()?).ok()?;
    let c = st.lock().catalog.clone();
    Some(paks.iter().map(|p| c.key_of(p)).collect())
}

fn summaries(data: &Path) -> Vec<ProfileSummary> {
    profiles::summaries(data, &[])
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CreateOptions {
    /// `game`: the game's current mod list; `collection`: the items of a Workshop collection.
    /// Anything else: an empty list.
    start: String,
    /// The collection's link or id.
    collection: String,
}

/// The items of a Workshop collection, named.
fn collection(text: &str) -> Res<Vec<Entry>> {
    let id = crate::util::workshop_id_from(text).ok_or("Paste a collection link or its id.")?;
    let items = webapi::collection_items(&id)?;
    if items.is_empty() {
        return Err("That collection is empty, private, or not a collection.".into());
    }
    let names: HashMap<String, String> = webapi::item_details(&items).unwrap_or_default().into_iter().filter(|d| d.found).map(|d| (d.id, d.title)).collect();
    let mut list = entries(&items);
    for e in &mut list {
        e.name = names.get(&e.id).cloned();
    }
    Ok(list)
}

pub fn create_profile(st: &ConanState, req: &NewProfile) -> Res<String> {
    let opts: CreateOptions = if req.options.is_null() { CreateOptions::default() } else { serde_json::from_value(req.options.clone()).map_err(|e| e.to_string())? };
    let (mods, server) = match req.copy_of.as_deref() {
        Some(id) => {
            let src = load_profile(st, id)?;
            (src.mods, src.server)
        }
        None if opts.start == "game" => (entries(&game_list(st).ok_or("The game's mod list could not be read.")?), ServerOptions::default()),
        None if opts.start == "collection" => (collection(&opts.collection)?, ServerOptions::default()),
        None => (Vec::new(), ServerOptions::default()),
    };
    let copy_settings = req.copy_of.as_deref().map(|id| settings_dir(st, id)).filter(|d| d.is_dir());
    let mut p: Profile = profiles::create(&st.data_dir, &req.name, |p: &mut Profile, folder| {
        p.mods = mods;
        p.server = server;
        match copy_settings {
            Some(from) => crate::files::copy_tree(&from, &folder.join("server")),
            None => Ok(()),
        }
    })?;
    store_profile(st, &mut p)?;
    Ok(p.header.id)
}

fn entries(keys: &[String]) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    keys.iter().filter(|id| seen.insert(*id)).map(|id| Entry { id: id.clone(), name: None }).collect()
}

pub fn switch_profile(st: &ConanState, id: &str) -> Res<Option<String>> {
    let _ops = st.lock_ops();
    let p = load_profile(st, id)?;
    let mut s = st.lock().settings.clone();
    s.active_profile = Some(id.to_string());
    st.save_settings(s)?;
    apply(st, &p).map(Some)
}

/// Writes the list and starts the game under BattlEye. With Steam running, Strata starts
/// BattlEye's launcher itself and skips Funcom's launcher; otherwise Steam starts the game, through
/// Funcom's launcher.
pub fn launch(app: &Core, profile: &str, vanilla: bool) -> Res<()> {
    let st = state(app);
    let _ops = st.lock_ops();
    if !game::running().is_empty() {
        return Err("Conan Exiles is already running. Close it first.".into());
    }
    let mut p = load_profile(st, profile)?;
    if vanilla {
        modlist::write(&list_path(st)?, &[])?;
    } else {
        apply(st, &p)?;
    }
    let battleye = st.lock().env.battleye_exe();
    let steam_up = !crate::common::process::running(&["steam.exe"]).is_empty();
    match battleye.filter(|_| steam_up) {
        // The folder matters: BattlEye's launcher reads `BattlEye\BELauncher.ini` from it.
        Some(exe) => drop(std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn().map_err(|e| format!("{} could not be started: {e}", exe.display()))?),
        None => crate::util::open_url(&format!("steam://rungameid/{APP_ID}")).map_err(|e| format!("Steam could not be asked to start the game: {e}"))?,
    }
    p.header.last_launched = Some(crate::util::now());
    store_profile(st, &mut p)
}

pub fn check_order(st: &ConanState, keys: &[String]) -> Vec<Issue> {
    let g = st.lock();
    let mut issues = check::check(&g.catalog, keys);
    issues.extend(rules::check(&g.settings, keys, |k| check::label(&g.catalog, k)));
    issues
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitData {
    env: Env,
    settings: Settings,
    mods: Vec<ModRow>,
    profiles: Vec<ProfileSummary>,
    profile: Profile,
    /// The keys in the game's own `modlist.txt`, to spot changes made in game.
    game_list: Option<Vec<String>>,
    steamcmd: SteamCmdInfo,
}

pub fn init(app: &Core) -> Res<InitData> {
    let st = state(app);
    let catalog = load(st, Some(&steamcmd_content(app)));
    let env = st.lock().env.clone();
    let data = &st.data_dir;
    let gl = game_list(st);
    let mut all: Vec<Profile> = profiles::list(data);
    if all.is_empty() {
        // First start: the game's current list becomes the Default profile.
        let start = entries(gl.as_deref().unwrap_or_default());
        let mut p: Profile = profiles::create(data, "Default", |p: &mut Profile, _| {
            p.mods = start;
            Ok(())
        })?;
        store_profile(st, &mut p)?;
        all = vec![p];
    }
    let mut settings = st.lock().settings.clone();
    let active = settings.active_profile.clone().filter(|id| all.iter().any(|p| &p.header.id == id)).unwrap_or_else(|| all[0].header.id.clone());
    if settings.active_profile.as_deref() != Some(active.as_str()) {
        settings.active_profile = Some(active.clone());
        st.save_settings(settings.clone())?;
    }
    Ok(InitData {
        profile: load_profile(st, &active)?,
        steamcmd: crate::steam::steamcmd::info(app),
        env,
        settings,
        mods: catalog.mods.clone(),
        profiles: summaries(data),
        game_list: gl,
    })
}

pub fn rescan(app: &Core) -> Res<Vec<ModRow>> {
    Ok(rescan_catalog(app).mods.clone())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequiredResult {
    mods: Vec<ModRow>,
    /// Workshop items Steam did not answer for.
    failed: Vec<String>,
}

/// Asks Steam which items the installed Workshop mods require, for those not asked since the mod
/// last changed, or all of them with `refresh`.
pub fn required(app: &Core, refresh: bool) -> Res<RequiredResult> {
    let st = state(app);
    let (catalog, mut cache) = {
        let g = st.lock();
        (g.catalog.clone(), g.required.clone())
    };
    let items: Vec<(String, Option<i64>)> = catalog.mods.iter().filter_map(|m| m.workshop_id().map(|id| (id.to_string(), m.updated))).collect();
    let failed = required::fetch(&st.data_dir, &mut cache, &items, refresh)?;
    st.lock().required = cache;
    Ok(RequiredResult { mods: rescan_catalog(app).mods.clone(), failed })
}

pub fn get_profile(app: &Core, id: String) -> Res<Profile> {
    load_profile(state(app), &id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChange {
    profile: Profile,
    profiles: Vec<ProfileSummary>,
    /// Where the mod list was written for the game, if it was.
    applied_to: Option<String>,
}

/// Saves the profile's mod list, and writes it for the game when it is the profile in use.
/// `revision` is the profile's when the list was loaded.
pub fn save_profile(app: &Core, id: String, mods: Vec<Entry>, revision: Option<u64>) -> Res<ProfileChange> {
    let st = state(app);
    let (profile, applied_to) = save_mods(st, &id, mods, revision)?;
    Ok(ProfileChange { profiles: summaries(&st.data_dir), profile, applied_to })
}

/// Everything but the mod list comes from disk: the page's copy of the profile may be older than
/// a modpack update, a launch or a change to the server options.
fn save_mods(st: &ConanState, id: &str, mods: Vec<Entry>, revision: Option<u64>) -> Res<(Profile, Option<String>)> {
    let _ops = st.lock_ops();
    edit_list(st, id, |p| {
        profiles::check_revision(&p.header, revision)?;
        p.mods = mods;
        Ok(())
    })
}

pub(super) fn order(st: &ConanState, id: &str) -> Res<Vec<String>> {
    Ok(load_profile(st, id)?.mods.into_iter().map(|e| e.id).collect())
}

pub(super) fn save_order(st: &ConanState, id: &str, keys: &[String]) -> Res<()> {
    let _ops = st.lock_ops();
    edit_list(st, id, |p| {
        p.mods = crate::common::order::reorder(std::mem::take(&mut p.mods), |e| &e.id, keys)?;
        Ok(())
    })?;
    Ok(())
}

/// Changes the profile's mod list and saves it, writing it for the game when it is the profile in
/// use. Called with `lock_ops` held.
pub(super) fn edit_list(st: &ConanState, id: &str, change: impl FnOnce(&mut Profile) -> Res<()>) -> Res<(Profile, Option<String>)> {
    let mut p = load_profile(st, id)?;
    change(&mut p)?;
    store_profile(st, &mut p)?;
    let active = st.lock().settings.active_profile.as_deref() == Some(id);
    let applied_to = if active { Some(apply(st, &p)?) } else { None };
    Ok((p, applied_to))
}

pub fn read_game_list(app: &Core) -> Res<Option<Vec<String>>> {
    Ok(game_list(state(app)))
}

/// Saves the settings and finds the game again with them.
pub fn save_settings(app: &Core, settings: Settings) -> Res<Env> {
    let st = state(app);
    st.save_settings(settings.clone())?;
    let env = game::detect(&settings);
    st.lock().env = env.clone();
    rescan_catalog(app);
    Ok(env)
}

/// Downloads Workshop items with SteamCMD, without subscribing.
pub fn steamcmd_download(app: &Core, ids: Vec<String>) -> Res<Vec<DownloadOutcome>> {
    if ids.is_empty() || ids.iter().any(|id| !id.chars().all(|c| c.is_ascii_digit())) {
        return Err("Bad Workshop ids".into());
    }
    let exe = app.state::<crate::settings::Shared>().steamcmd_exe();
    let outcomes = steamcmd::download(&exe, APP_ID, &ids, super::mods::has_pak, crate::steam::steamcmd::emit_lines(app))?;
    rescan_catalog(app);
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_mods_keeps_the_rest_from_disk() {
        let data = std::env::temp_dir().join(format!("strata-conan-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let st = ConanState::new(data.clone());
        let stale: Profile = profiles::create(&data, "Main", |_: &mut Profile, _| Ok(())).unwrap();
        let mut p = load_profile(&st, &stale.header.id).unwrap();
        p.header.modpack = Some(serde_json::from_value(serde_json::json!({ "origin": { "kind": "modhost", "server": "https://example.test", "community": "c", "owner": "o", "name": "p" }, "applied": "3" })).unwrap());
        p.server.max_players = 7;
        store_profile(&st, &mut p).unwrap();

        let (saved, applied) = save_mods(&st, &stale.header.id, vec![Entry { id: "123".into(), name: None }], Some(0)).unwrap();
        assert!(save_mods(&st, &stale.header.id, vec![], Some(0)).is_err(), "a list loaded before that save");
        assert_eq!(applied, None);
        let disk = load_profile(&st, &stale.header.id).unwrap();
        for q in [&saved, &disk] {
            assert_eq!(q.mods, [Entry { id: "123".into(), name: None }]);
            assert_eq!(q.header.modpack.as_ref().map(|l| l.applied.as_str()), Some("3"));
            assert_eq!(q.server.max_players, 7);
        }
        std::fs::remove_dir_all(&data).unwrap();
    }
}
