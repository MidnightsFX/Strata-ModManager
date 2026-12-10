//! Skyrim's state, the commands its pages call, and the work behind the shared commands. File and
//! network work runs off the UI thread.

use super::deploy::{self, Report};
use super::fomod::{self, Choice, Installer, Selections, View};
use super::game::{self, Env, Settings};
use super::loadorder::{self, key as plugin_key, Entry, Plugin, Plugins};
use super::store::{self, Catalog, StoredMod};
use super::{loot, plugin, Edition};
use crate::common::game::{LaunchRequest, Launched};
use crate::common::mods::{emitter, Dependency, InstallResult, InstalledBy, Issue, IssueKind, LoaderInfo, ModRef, ModRow, ProgressFn, Scan, NEXUS};
use crate::common::order::SortResult;
use crate::common::profiles::{self, NewProfile, ProfileFile, ProfileHeader, ProfileSummary};
use crate::common::Severity;
use crate::sources::nexus::{self, NexusSource};
use crate::sources::resolve::{Plan, PlanItem, Reason, Request};
use crate::sources::{Acquire, ModSource};
use crate::util::{blocking, now, read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A FOMOD installer waiting for the user's choices.
struct Session {
    name: String,
    installer: Installer,
    ctx: FilesCtx,
    /// The choices made last time, to start from.
    initial: Selections,
    answer: mpsc::Sender<Option<Selections>>,
}

pub struct SkyrimState {
    pub edition: Edition,
    /// `<app data>/<game id>`.
    pub data_dir: PathBuf,
    /// `<app data>`, which holds the Nexus Mods key and Strata's copy of LOOT.
    root_dir: PathBuf,
    /// %LOCALAPPDATA%; tests give their own so they never write the game's plugins.txt.
    local_appdata: Option<PathBuf>,
    settings: Mutex<Settings>,
    /// Held while profile files, the mods folder or the game folder change.
    ops: Mutex<()>,
    /// What the last plans would install, by download address or `pending_key`.
    planned: Mutex<HashMap<String, Incoming>>,
    /// Newer versions the last update check found, by mod key.
    latest: Mutex<HashMap<String, String>>,
    sessions: Mutex<HashMap<u64, Arc<Session>>>,
    /// What the last deployment of the profile in use left undone.
    note: Mutex<Option<String>>,
}

impl SkyrimState {
    fn new(root: &Path, edition: Edition) -> Self {
        let data_dir = root.join(edition.def().id);
        let settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        SkyrimState {
            edition,
            data_dir,
            root_dir: root.to_path_buf(),
            local_appdata: std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            settings: Mutex::new(settings),
            ops: Mutex::new(()),
            planned: Mutex::default(),
            latest: Mutex::default(),
            sessions: Mutex::default(),
            note: Mutex::default(),
        }
    }

    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        guard(&self.settings)
    }

    fn save_settings(&self, s: Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), &s)?;
        *self.settings() = s;
        Ok(())
    }

    pub fn lock_ops(&self) -> MutexGuard<'_, ()> {
        guard(&self.ops)
    }

    pub fn env(&self) -> Env {
        let s = self.settings().clone();
        game::detect(self.edition, &s, &self.data_dir, self.local_appdata.as_deref())
    }

    fn active(&self) -> Option<String> {
        self.settings().active_profile.clone()
    }

    fn name(&self) -> &'static str {
        self.edition.name()
    }
}

/// Both editions' states, which Tauri keeps as one.
pub struct Editions {
    le: SkyrimState,
    se: SkyrimState,
}

impl Editions {
    pub fn new(root: &Path) -> Self {
        Editions { le: SkyrimState::new(root, Edition::Le), se: SkyrimState::new(root, Edition::Se) }
    }
}

pub fn state(app: &AppHandle, e: Edition) -> &SkyrimState {
    let all = app.state::<Editions>().inner();
    match e {
        Edition::Le => &all.le,
        Edition::Se => &all.se,
    }
}

fn st_of<'a>(app: &'a AppHandle, game: &str) -> Res<&'a SkyrimState> {
    Ok(state(app, Edition::of(game)?))
}

/// A profile: the mods it uses and its plugin load order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    /// Lowest priority first: a later mod's files win over an earlier one's.
    pub mods: Vec<ModEntry>,
    /// Plugins in load order. Plugins of mods that are off keep their place.
    pub plugins: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub key: String,
    pub enabled: bool,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

fn load_profile(st: &SkyrimState, id: &str) -> Res<Profile> {
    profiles::load(&st.data_dir, id)
}

fn save_profile(st: &SkyrimState, p: &mut Profile) -> Res<()> {
    profiles::save(&st.data_dir, p)
}

/// The profile's enabled mods whose folders are there, lowest priority first.
fn enabled_mods(env: &Env, p: &Profile) -> Vec<(String, PathBuf)> {
    let dir = env.mods_dir();
    p.mods.iter().filter(|m| m.enabled).map(|m| (m.key.clone(), dir.join(&m.key))).filter(|(_, d)| d.is_dir()).collect()
}

/// The plugins the profile can load: the game's own in Data (not those Strata put there) and its
/// enabled mods', a later mod's winning.
fn available(st: &SkyrimState, env: &Env, p: &Profile) -> Plugins {
    let mut out = Plugins::new();
    if let Some(data) = env.data_dir() {
        let placed = deploy::placed(&deploy::record_path(&st.data_dir));
        for name in game::plugin_files(&data) {
            if placed.contains_key(&format!("data/{}", name.to_lowercase())) {
                continue;
            }
            let path = data.join(&name);
            out.insert(plugin_key(&name), Plugin { header: plugin::read(&path), name, path, owner: None });
        }
    }
    for (key, dir) in enabled_mods(env, p) {
        for name in store::plugins_of(&dir) {
            let path = dir.join(&name);
            out.insert(plugin_key(&name), Plugin { header: plugin::read(&path), name, path, owner: Some(key.clone()) });
        }
    }
    out
}

/// The profile's plugin list tidied against what it can load, with the plugins it loads first.
fn plugin_list(st: &SkyrimState, env: &Env, p: &Profile) -> (Plugins, Vec<String>, Vec<Entry>) {
    let avail = available(st, env, p);
    let imp = loadorder::implicit(st.edition, env.game_dir().as_deref(), &avail);
    let list = loadorder::normalize(&p.plugins, &avail, &imp);
    (avail, imp, list)
}

fn write_plugins(st: &SkyrimState, env: &Env, p: &Profile) -> Res<Option<PathBuf>> {
    let Some(local) = env.local_dir() else { return Ok(None) };
    let (avail, imp, list) = plugin_list(st, env, p);
    loadorder::write(st.edition, &local, &list, &avail, &imp).map(Some)
}

fn set_note(st: &SkyrimState, note: Option<String>) {
    *guard(&st.note) = note;
}

fn sample(list: &[String]) -> String {
    let mut s = list.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 3 {
        s.push_str(&format!(" and {} more", list.len() - 3));
    }
    s
}

/// Puts the profile in the game folder: its enabled mods' files and its plugins.txt. While the
/// game runs, or before the game is found, nothing is touched and the Mods page says so.
fn apply(st: &SkyrimState, p: &Profile) -> Res<Report> {
    let env = st.env();
    let Some(game_dir) = env.game_dir() else {
        set_note(st, Some(format!("Strata cannot find {}, so the mods are not in the game. Set its folder in Settings.", st.name())));
        return Ok(Report::default());
    };
    if !game::running(st.edition).is_empty() {
        set_note(st, Some(format!("{} was running, so the game folder does not have the latest changes yet. They go in when the game is closed and the mods change again, or at the next launch.", st.name())));
        return Ok(Report::default());
    }
    let report = deploy::deploy(&deploy::record_path(&st.data_dir), &game_dir, &enabled_mods(&env, p), env.links)?;
    write_plugins(st, &env, p)?;
    let mut notes = Vec::new();
    if !report.blocked.is_empty() {
        notes.push(format!("{} mod file{} could not go into the game folder because something else is in the way: {}.", report.blocked.len(), if report.blocked.len() == 1 { "" } else { "s" }, sample(&report.blocked)));
    }
    if !report.left.is_empty() {
        notes.push(format!("{} file{} Strata put in the game folder changed since, so Strata left {}: {}.", report.left.len(), if report.left.len() == 1 { "" } else { "s" }, if report.left.len() == 1 { "it" } else { "them" }, sample(&report.left)));
    }
    set_note(st, (!notes.is_empty()).then(|| notes.join(" ")));
    Ok(report)
}

fn apply_if_active(st: &SkyrimState, p: &Profile) -> Res<()> {
    if st.active().as_deref() == Some(p.header.id.as_str()) {
        apply(st, p)?;
    }
    Ok(())
}

fn used_keys(st: &SkyrimState) -> HashSet<String> {
    profiles::list::<Profile>(&st.data_dir).into_iter().flat_map(|p| p.mods.into_iter().map(|m| m.key)).collect()
}

/// Removes the mods no profile uses any more.
fn collect_unused(st: &SkyrimState, env: &Env) -> Res<()> {
    store::collect(&st.data_dir, &env.mods_dir(), &used_keys(st)).map(|_| ())
}

/// The game's own plugins in the order its plugins.txt has them, to start a profile from.
fn game_plugins(st: &SkyrimState, env: &Env) -> Vec<Entry> {
    let empty = Profile::default();
    let avail = available(st, env, &empty);
    match env.local_dir().and_then(|l| loadorder::read(st.edition, &l)) {
        Some(list) => list.into_iter().filter(|e| avail.contains_key(&plugin_key(&e.name))).collect(),
        None => loadorder::first_run(st.edition, &avail),
    }
}

pub fn create_profile(st: &SkyrimState, req: &NewProfile) -> Res<String> {
    let copy = req.copy_of.as_deref().map(|id| load_profile(st, id)).transpose()?;
    let env = st.env();
    let p: Profile = profiles::create(&st.data_dir, &req.name, |p: &mut Profile, _| {
        match copy {
            Some(src) => {
                p.mods = src.mods;
                p.plugins = src.plugins;
            }
            None => p.plugins = game_plugins(st, &env),
        }
        Ok(())
    })?;
    Ok(p.header.id)
}

pub fn switch_profile(st: &SkyrimState, id: &str) -> Res<Option<String>> {
    let _ops = st.lock_ops();
    let p = load_profile(st, id)?;
    let mut s = st.settings().clone();
    s.active_profile = Some(id.to_string());
    st.save_settings(s)?;
    apply(st, &p)?;
    Ok(st.env().local_dir().map(|d| d.join("plugins.txt").display().to_string()))
}

/// Called with the profile lock held.
pub fn delete_profile(st: &SkyrimState, id: &str) -> Res<()> {
    profiles::delete(&st.data_dir, id)?;
    collect_unused(st, &st.env())
}

pub fn launch(st: &SkyrimState, id: &str, req: &LaunchRequest) -> Res<Launched> {
    let _ops = st.lock_ops();
    let env = st.env();
    let (Some(game_dir), Some(exe)) = (env.game_dir(), env.exe.clone()) else {
        return Err(env.problems.first().cloned().unwrap_or_else(|| format!("{} was not found. Set its folder in Settings.", st.name())));
    };
    if !game::running(st.edition).is_empty() {
        return Err(format!("{} is already running.", st.name()));
    }
    let mut p = load_profile(st, id)?;
    let mut warnings = Vec::new();
    if req.vanilla {
        deploy::deploy(&deploy::record_path(&st.data_dir), &game_dir, &[], env.links)?;
        set_note(st, Some("The mods were taken out of the game folder for a launch without them. Any change to the mods, or the next launch, puts them back.".into()));
    } else {
        let r = apply(st, &p)?;
        if !r.blocked.is_empty() {
            warnings.push(format!("{} mod file{} could not go into the game folder: {}.", r.blocked.len(), if r.blocked.len() == 1 { "" } else { "s" }, sample(&r.blocked)));
        }
    }
    let loader = game_dir.join(st.edition.script_extender_exe());
    let program = if !req.vanilla && !st.settings().skip_script_extender && loader.is_file() { loader } else { PathBuf::from(exe) };
    std::process::Command::new(&program).current_dir(&game_dir).spawn().map_err(|e| format!("{} could not be started: {e}", program.display()))?;
    p.header.last_launched = Some(now());
    save_profile(st, &mut p)?;
    Ok(Launched { warnings })
}

// ----- The mods of a profile -----

fn mod_row(key: &str, entry: Option<&ModEntry>, stored: Option<&StoredMod>, dir: &Path, latest: Option<String>) -> ModRow {
    let s = stored.cloned().unwrap_or_default();
    let missing = !dir.is_dir();
    ModRow {
        key: key.to_string(),
        package: key.to_string(),
        name: if s.name.is_empty() { key.to_string() } else { s.name },
        authors: s.author.into_iter().collect(),
        description: s.summary.unwrap_or_default(),
        website: s.page,
        version: Some(s.version).filter(|v| !v.is_empty()),
        latest,
        fetch: s.fetch,
        pack_key: None,
        installed_by: if stored.is_some() { InstalledBy::Strata } else { InstalledBy::User },
        enabled: entry.is_none_or(|e| e.enabled),
        deprecated: false,
        icon: None,
        preview: None,
        folders: vec![dir.display().to_string()],
        files: store::plugins_of(dir),
        dependencies: Vec::new(),
        load_after: Vec::new(),
        load_before: Vec::new(),
        incompatible_with: Vec::new(),
        supported_versions: Vec::new(),
        supports_current: true,
        installed_at: stored.map(|m| m.installed_at),
        updated: None,
        size: None,
        linked_path: None,
        problem: missing.then(|| "Its files are gone from the mods folder.".to_string()),
    }
}

pub fn scan(st: &SkyrimState, id: &str) -> Res<Scan> {
    let p = load_profile(st, id)?;
    let env = st.env();
    let c = store::load(&st.data_dir);
    let latest = guard(&st.latest).clone();
    let mods_dir = env.mods_dir();
    let name = |k: &str| c.get(k).map_or(k.to_string(), |m| m.name.clone());
    let wins = deploy::conflicts(&enabled_mods(&env, &p));
    let mut issues = Vec::new();
    let mut rows = Vec::new();
    for m in &p.mods {
        let dir = mods_dir.join(&m.key);
        let row = mod_row(&m.key, Some(m), c.get(&m.key), &dir, latest.get(&m.key).cloned());
        if row.problem.is_some() {
            issues.push(Issue::new(Severity::Error, IssueKind::NotInstalled, Some(&m.key), format!("{}'s files are gone from the mods folder. Install it again or remove it.", row.name)));
        }
        if let Some(v) = &row.latest {
            let mut i = Issue::new(Severity::Info, IssueKind::UpdateAvailable, Some(&m.key), format!("{} {v} is out.", row.name));
            i.version = Some(v.clone());
            issues.push(i);
        }
        for (other, n) in wins.get(&m.key).into_iter().flatten() {
            issues.push(Issue::new(Severity::Info, IssueKind::DuplicateFiles, Some(&m.key), format!("{} wins over {} for {n} file{}, being lower in the list.", row.name, name(other), if *n == 1 { "" } else { "s" })).other(other));
        }
        rows.push(row);
    }
    if st.active().as_deref() == Some(id) {
        if let Some(note) = guard(&st.note).clone() {
            issues.push(Issue::new(Severity::Warning, IssueKind::Unusable, None, note));
        }
    }
    let loader_name = st.edition.script_extender_exe();
    let present = env.game_dir().is_some_and(|d| d.join(loader_name).is_file());
    let managed = enabled_mods(&env, &p).iter().any(|(_, d)| crate::util::child_ci(d, super::layout::ROOT).is_some_and(|r| r.join(loader_name).is_file()));
    // Only shown when it is there: the Mods page takes a missing loader to mean no mod loads, but
    // most Skyrim mods load without the script extender.
    let loader = present.then(|| LoaderInfo {
        name: st.edition.script_extender().into(),
        present,
        version: None,
        managed,
        detail: Some(if managed { "from a mod" } else { "in the game folder" }.into()),
    });
    Ok(Scan { mods: rows, loader, issues, hidden: Vec::new() })
}

pub fn set_enabled(st: &SkyrimState, id: &str, keys: &[String], enabled: bool) -> Res<Scan> {
    {
        let _ops = st.lock_ops();
        let mut p = load_profile(st, id)?;
        for m in p.mods.iter_mut().filter(|m| keys.contains(&m.key)) {
            m.enabled = enabled;
        }
        save_profile(st, &mut p)?;
        apply_if_active(st, &p)?;
    }
    scan(st, id)
}

pub fn remove(st: &SkyrimState, id: &str, keys: &[String]) -> Res<Scan> {
    {
        let _ops = st.lock_ops();
        let env = st.env();
        let mut p = load_profile(st, id)?;
        let gone: HashSet<String> = keys.iter().flat_map(|k| store::plugins_of(&env.mods_dir().join(k))).map(|n| plugin_key(&n)).collect();
        p.mods.retain(|m| !keys.contains(&m.key));
        let avail = available(st, &env, &p);
        p.plugins.retain(|e| !gone.contains(&plugin_key(&e.name)) || avail.contains_key(&plugin_key(&e.name)));
        save_profile(st, &mut p)?;
        apply_if_active(st, &p)?;
        collect_unused(st, &env)?;
    }
    scan(st, id)
}

/// Puts the profile's mods in the order of `keys`; mods it leaves out keep their place at the end.
fn order_mods(st: &SkyrimState, id: &str, keys: &[String]) -> Res<Scan> {
    {
        let _ops = st.lock_ops();
        let mut p = load_profile(st, id)?;
        let mut next: Vec<ModEntry> = keys.iter().filter_map(|k| p.mods.iter().find(|m| &m.key == k).cloned()).collect();
        next.extend(p.mods.iter().filter(|m| !keys.contains(&m.key)).cloned());
        next.dedup_by(|a, b| a.key == b.key);
        p.mods = next;
        save_profile(st, &mut p)?;
        apply_if_active(st, &p)?;
    }
    scan(st, id)
}

// ----- Installing -----

/// A mod about to be installed.
#[derive(Debug, Clone, Default)]
struct Incoming {
    name: String,
    version: String,
    fetch: Option<ModRef>,
    file_name: Option<String>,
    category: Option<String>,
    author: Option<String>,
    summary: Option<String>,
    page: Option<String>,
    size: u64,
    /// The archive's name on Nexus Mods, to keep the download under.
    archive_name: Option<String>,
    /// The mod of the profile it replaces.
    replaces: Option<String>,
    /// Its installer's choices of last time, offered again.
    initial: Option<Vec<Choice>>,
}

fn nexus_ids(fetch: &ModRef) -> Res<(u64, u64)> {
    let bad = || format!("Not a Nexus Mods file: {} {}", fetch.id, fetch.version.as_deref().unwrap_or_default());
    if fetch.source != NEXUS {
        return Err(bad());
    }
    Ok((fetch.id.parse().map_err(|_| bad())?, fetch.version.as_deref().ok_or_else(bad)?.parse().map_err(|_| bad())?))
}

fn pending_key(fetch: &ModRef) -> String {
    format!("{}:{}:{}", fetch.source, fetch.id, fetch.version.as_deref().unwrap_or_default())
}

fn nexus_game(st: &SkyrimState) -> crate::common::game::NexusGame {
    st.edition.def().nexus().expect("Skyrim is on Nexus Mods")
}

fn nexus_source(st: &SkyrimState) -> Res<NexusSource> {
    st.edition.def().source(NEXUS, &st.settings().disabled_sources)?;
    let n = nexus_game(st);
    Ok(NexusSource::new(n.domain, n.id, nexus::load_key(&st.root_dir)))
}

/// What Nexus Mods says about a file. A mod's main file takes the mod's name; another file adds
/// its own name, so a mod's optional files are mods of their own.
fn nexus_incoming(st: &SkyrimState, mod_id: u64, file_id: u64) -> Res<Incoming> {
    let n = nexus_game(st);
    let d = nexus::details(n.domain, n.id, mod_id)?;
    let f = d.files.iter().find(|f| f.file_id == file_id);
    let main = f.is_none_or(|f| f.category == "MAIN");
    let name = match f {
        Some(f) if !main && !f.name.trim().is_empty() => format!("{} - {}", d.info.name, f.name.trim()),
        _ => d.info.name.clone(),
    };
    Ok(Incoming {
        name,
        version: f.map(|f| f.version.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.info.version.clone()),
        fetch: Some(ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string()))),
        file_name: f.map(|f| f.name.clone()),
        category: f.map(|f| f.category.clone()),
        author: Some(d.info.author.clone()).filter(|a| !a.is_empty()),
        summary: Some(d.info.summary.clone()).filter(|s| !s.is_empty()),
        page: Some(d.page.clone()),
        size: f.and_then(|f| f.size_in_bytes.as_deref()?.parse().ok()).unwrap_or(0),
        archive_name: f.map(|f| f.uri.clone()).filter(|u| u.contains('.') && !u.contains('/')),
        ..Default::default()
    })
}

/// The mod of the profile a new file of the same Nexus mod replaces: the same file, or the main
/// file when both are main files.
fn replaced_key(c: &Catalog, p: &Profile, inc: &Incoming) -> Option<String> {
    if let Some(k) = inc.replaces.as_ref().filter(|k| p.mods.iter().any(|m| &m.key == *k)) {
        return Some(k.clone());
    }
    let (mod_id, _) = nexus_ids(inc.fetch.as_ref()?).ok()?;
    p.mods.iter().map(|m| &m.key).find(|k| {
        c.get(*k).is_some_and(|s| {
            s.nexus_ids().map(|x| x.0) == Some(mod_id) && ((s.file_name.is_some() && s.file_name == inc.file_name) || (s.category.as_deref() == Some("MAIN") && inc.category.as_deref() == Some("MAIN")))
        })
    }).cloned()
}

fn plan_files(st: &SkyrimState, id: &str, wants: Vec<(Request, Option<String>)>, reason: Reason) -> Res<Plan> {
    let p = load_profile(st, id)?;
    let c = store::load(&st.data_dir);
    let src = nexus_source(st)?;
    let n = nexus_game(st);
    let mut plan = Plan::default();
    for (r, replaces) in wants {
        if r.source != NEXUS {
            plan.missing.push(r.full_name);
            continue;
        }
        let mod_id: u64 = r.full_name.parse().map_err(|_| format!("Not a Nexus Mods mod id: {}", r.full_name))?;
        let file_id = match r.version.as_deref() {
            Some(v) => v.parse().map_err(|_| format!("Not a Nexus Mods file id: {v}"))?,
            None => match nexus::details(n.domain, n.id, mod_id)?.files.iter().find(|f| f.category == "MAIN") {
                Some(f) => f.file_id,
                None => {
                    plan.missing.push(format!("{} (it has no main file; pick one of its files)", r.full_name));
                    continue;
                }
            },
        };
        if reason == Reason::Requested && p.mods.iter().any(|m| c.get(&m.key).and_then(StoredMod::nexus_ids) == Some((mod_id, file_id))) {
            continue;
        }
        let mut inc = nexus_incoming(st, mod_id, file_id)?;
        inc.replaces = replaces;
        inc.replaces = replaced_key(&c, &p, &inc);
        let old = inc.replaces.as_ref().and_then(|k| c.get(k)).map(|s| s.version.clone());
        let fetch = inc.fetch.clone().unwrap_or_default();
        match src.acquire(&fetch)? {
            Acquire::Download { url } => {
                plan.items.push(PlanItem { full_name: fetch.id.clone(), name: Some(inc.name.clone()), version: inc.version.clone(), source: NEXUS.into(), url: url.clone(), size: inc.size, reason, replaces: old });
                guard(&st.planned).insert(url, inc);
            }
            Acquire::Pending(pending) => {
                guard(&st.planned).insert(pending_key(&fetch), inc);
                plan.pending.push(pending);
            }
            Acquire::Steam { .. } => return Err("Skyrim mods do not come from the Steam Workshop.".into()),
        }
    }
    Ok(plan)
}

pub fn plan(st: &SkyrimState, id: &str, requests: &[Request]) -> Res<Plan> {
    plan_files(st, id, requests.iter().map(|r| (r.clone(), None)).collect(), Reason::Requested)
}

/// The profile's Nexus mods with newer files, as (current file, newer file, its version, mod key).
fn find_updates(st: &SkyrimState, id: &str, keys: Option<&[String]>) -> Res<Vec<(ModRef, String, String)>> {
    let p = load_profile(st, id)?;
    let c = store::load(&st.data_dir);
    let mine: Vec<(ModRef, String)> = p.mods.iter().filter(|m| keys.is_none_or(|k| k.contains(&m.key))).filter_map(|m| Some((c.get(&m.key)?.fetch.clone()?, m.key.clone()))).collect();
    let refs: Vec<ModRef> = mine.iter().map(|(r, _)| r.clone()).collect();
    let ups = nexus_source(st)?.updates(&refs)?;
    let mut latest = guard(&st.latest);
    let mut out = Vec::new();
    for u in ups {
        if let Some((_, key)) = mine.iter().find(|(r, _)| *r == u.current) {
            let version = if u.version.is_empty() { format!("file {}", u.latest.version.as_deref().unwrap_or_default()) } else { u.version.clone() };
            latest.insert(key.clone(), version.clone());
            out.push((u.latest, version, key.clone()));
        }
    }
    Ok(out)
}

pub fn plan_updates(st: &SkyrimState, id: &str, keys: Option<&[String]>) -> Res<Plan> {
    let wants = find_updates(st, id, keys)?.into_iter().map(|(r, _, key)| (Request { source: NEXUS.into(), full_name: r.id, version: r.version }, Some(key))).collect();
    plan_files(st, id, wants, Reason::Update)
}

/// The profile's plugins and files, which FOMOD installers ask about.
#[derive(Debug, Clone, Default)]
struct FilesCtx {
    active: HashSet<String>,
    present: HashSet<String>,
    dirs: Vec<PathBuf>,
}

impl fomod::Context for FilesCtx {
    fn file_state(&self, name: &str) -> &'static str {
        let k = name.replace('\\', "/").to_lowercase();
        if self.active.contains(&k) {
            "Active"
        } else if self.present.contains(&k) {
            "Inactive"
        } else if !plugin::is_plugin(&k) && self.dirs.iter().any(|d| d.join(&k).exists()) {
            "Active"
        } else {
            "Missing"
        }
    }
}

fn files_ctx(st: &SkyrimState, env: &Env, p: &Profile) -> FilesCtx {
    let (avail, _, list) = plugin_list(st, env, p);
    FilesCtx {
        active: loadorder::active(&list, &avail).iter().map(|n| plugin_key(n)).collect(),
        present: avail.keys().cloned().collect(),
        dirs: env.data_dir().into_iter().chain(enabled_mods(env, p).into_iter().map(|(_, d)| d)).collect(),
    }
}

static SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The installer's questions waiting for the user, sent as the `skyrim-fomod` event.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodWaiting")]
pub struct Waiting {
    pub game: String,
    pub session: u64,
    pub name: String,
    /// The choices to start from: last time's, when the mod had been installed before.
    pub selections: Selections,
}

/// The user cancelled the installer.
const CANCELLED: &str = "its installer was cancelled";

/// Asks a mod's installer's questions: (mod name, installer, what it asks about, choices to start from).
type Ask<'a> = &'a dyn Fn(&str, Installer, FilesCtx, Selections) -> Res<Selections>;

/// Asks the user the installer's questions and waits for the answer.
fn ask(app: &AppHandle, st: &SkyrimState, name: &str, installer: Installer, ctx: FilesCtx, initial: Selections) -> Res<Selections> {
    let (tx, rx) = mpsc::channel();
    let id = SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let waiting = Waiting { game: st.edition.def().id.into(), session: id, name: name.to_string(), selections: initial.clone() };
    guard(&st.sessions).insert(id, Arc::new(Session { name: name.to_string(), installer, ctx, initial, answer: tx }));
    let _ = app.emit("skyrim-fomod", waiting);
    let answer = rx.recv_timeout(Duration::from_secs(6 * 3600));
    guard(&st.sessions).remove(&id);
    match answer {
        Ok(Some(sel)) => Ok(sel),
        Ok(None) => Err(CANCELLED.into()),
        Err(_) => Err("its installer got no answer in time".into()),
    }
}

/// Unpacks an archive, asks its installer's questions if it has one, and installs the chosen
/// files as a mod of the profile, in place of the mod it replaces. Returns the mod's key.
fn install_archive(st: &SkyrimState, id: &str, archive: &Path, mut inc: Incoming, ask: Ask) -> Res<String> {
    let env = st.env();
    let mods_dir = env.mods_dir();
    let staged = store::staging_dir(&mods_dir, "unpack");
    if let Err(e) = crate::archive::extract(archive, &staged) {
        let _ = fs::remove_dir_all(&staged);
        if archive.starts_with(mods_dir.join(store::DOWNLOADS)) {
            let _ = fs::remove_file(archive);
        }
        return Err(e);
    }
    let gathered = (|| -> Res<(PathBuf, Option<Vec<Choice>>)> {
        let (files, choices) = match fomod::find(&staged) {
            Some(cfg) => {
                let installer = fomod::parse(&cfg)?;
                let p = load_profile(st, id)?;
                let c = store::load(&st.data_dir);
                inc.replaces = replaced_key(&c, &p, &inc);
                let kept = inc.initial.clone().or_else(|| inc.replaces.as_ref().and_then(|k| c.get(k)).and_then(|m| m.fomod.clone()));
                let ctx = files_ctx(st, &env, &p);
                let initial = kept.and_then(|k| installer.selections_of(&k)).unwrap_or_default();
                let sel = ask(&inc.name, installer.clone(), ctx.clone(), initial)?;
                (installer.files(&sel, &ctx)?, Some(installer.choices(&sel, &ctx)))
            }
            None => (store::plain_files(&staged)?, None),
        };
        if files.is_empty() {
            return Err("nothing in it was chosen to install".into());
        }
        let out = store::staging_dir(&mods_dir, "mod");
        if let Err(e) = store::gather(&files, &out) {
            let _ = fs::remove_dir_all(&out);
            return Err(e);
        }
        Ok((out, choices))
    })();
    let _ = fs::remove_dir_all(&staged);
    let (out, choices) = gathered?;

    let _ops = st.lock_ops();
    let mut c = store::load(&st.data_dir);
    let mut p = load_profile(st, id)?;
    let old = replaced_key(&c, &p, &inc);
    let shared = old.as_ref().is_some_and(|k| profiles::list::<Profile>(&st.data_dir).iter().any(|o| o.header.id != id && o.mods.iter().any(|m| &m.key == k)));
    let key = match &old {
        Some(k) if !shared => k.clone(),
        _ => store::new_key(&inc.name, &c, &mods_dir),
    };
    if let Err(e) = store::commit(&out, &mods_dir, &key) {
        let _ = fs::remove_dir_all(&out);
        return Err(e);
    }
    let old_archive = c.get(&key).and_then(|m| m.archive.clone());
    let archive_s = archive.display().to_string();
    c.insert(
        key.clone(),
        StoredMod {
            name: inc.name,
            version: inc.version,
            fetch: inc.fetch,
            file_name: inc.file_name,
            category: inc.category,
            author: inc.author,
            summary: inc.summary,
            page: inc.page,
            archive: Some(archive_s.clone()),
            fomod: choices,
            installed_at: now(),
        },
    );
    store::save(&st.data_dir, &c)?;
    if let Some(a) = old_archive.filter(|a| *a != archive_s && Path::new(a).starts_with(mods_dir.join(store::DOWNLOADS)) && !c.values().any(|m| m.archive.as_deref() == Some(a.as_str()))) {
        let _ = fs::remove_file(a);
    }
    match old.as_ref().and_then(|k| p.mods.iter().position(|m| &m.key == k)) {
        Some(i) => p.mods[i].key = key.clone(),
        None => p.mods.push(ModEntry { key: key.clone(), enabled: true }),
    }
    loadorder::add_new(&mut p.plugins, &store::plugins_of(&mods_dir.join(&key)));
    save_profile(st, &mut p)?;
    {
        let mut latest = guard(&st.latest);
        latest.remove(&key);
        if let Some(o) = &old {
            latest.remove(o);
        }
    }
    apply_if_active(st, &p)?;
    if old.as_ref().is_some_and(|o| *o != key) {
        collect_unused(st, &env)?;
    }
    Ok(key)
}

/// Downloads a Nexus file into the kept downloads, unless it is there already, and installs it.
fn fetch_and_install(app: &AppHandle, st: &SkyrimState, id: &str, url: &str, inc: Incoming, label: &str, progress: ProgressFn) -> Res<String> {
    let (mod_id, file_id) = nexus_ids(inc.fetch.as_ref().ok_or("No Nexus Mods file given")?)?;
    let path = store::download_path(&st.env().mods_dir(), mod_id, file_id, inc.archive_name.as_deref().unwrap_or("download"));
    if !path.is_file() {
        let part = PathBuf::from(format!("{}.part", path.display()));
        crate::net::download(url, &part, |done, total| progress(label, "download", done, total))?;
        fs::rename(&part, &path).ctx(|| format!("Could not keep the download at {}", path.display()))?;
    }
    progress(label, "install", 0, None);
    install_archive(st, id, &path, inc, &|name, inst, ctx, init| ask(app, st, name, inst, ctx, init))
}

pub fn install(app: &AppHandle, st: &SkyrimState, id: &str, items: &[PlanItem]) -> Res<InstallResult> {
    let emit = emitter(app);
    let mut errors = Vec::new();
    for it in items {
        let name = it.name.clone().unwrap_or_else(|| it.full_name.clone());
        let Some(inc) = guard(&st.planned).get(&it.url).cloned() else {
            errors.push(format!("{name}: plan the install again"));
            continue;
        };
        if let Err(e) = fetch_and_install(app, st, id, &it.url, inc, &it.full_name, &emit) {
            errors.push(format!("{name}: {e}"));
        }
        emit(&it.full_name, "done", 0, None);
    }
    emit("", "done", 0, None);
    Ok(InstallResult { scan: scan(st, id)?, errors })
}

/// Installs a Nexus file the user downloaded on the site.
pub fn install_downloaded(app: &AppHandle, st: &SkyrimState, id: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
    let (mod_id, file_id) = nexus_ids(fetch)?;
    let inc = match guard(&st.planned).get(&pending_key(fetch)).cloned() {
        Some(i) => i,
        None => nexus_incoming(st, mod_id, file_id)?,
    };
    install_archive(st, id, path, inc, &|name, inst, ctx, init| ask(app, st, name, inst, ctx, init))?;
    Ok(InstallResult { scan: scan(st, id)?, errors: Vec::new() })
}

// ----- Plugins -----

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimPlugin")]
pub struct PluginInfo {
    pub name: String,
    /// The game loads it with the masters, before every other plugin.
    pub master: bool,
    /// It takes no full load order slot (Special Edition).
    pub light: bool,
    pub form_version: u16,
    pub masters: Vec<String>,
    /// The mod it comes from; none for the game's own Data folder.
    pub owner: Option<String>,
    pub owner_name: Option<String>,
    /// The game always loads it, first.
    pub implicit: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimPlugins")]
pub struct PluginsView {
    /// Every plugin the profile can load, as the ordered list shows them.
    pub rows: Vec<ModRow>,
    pub info: Vec<PluginInfo>,
    /// The active plugins in load order.
    pub active: Vec<String>,
    /// The game's plugins.txt, when it has a different order than the profile: another tool or the
    /// game changed it.
    pub game_active: Option<Vec<String>>,
}

fn plugins_view(st: &SkyrimState, id: &str) -> Res<PluginsView> {
    let p = load_profile(st, id)?;
    let env = st.env();
    let c = store::load(&st.data_dir);
    let (avail, imp, list) = plugin_list(st, &env, &p);
    let active = loadorder::active(&list, &avail);
    let mut rows = Vec::new();
    let mut info = Vec::new();
    for e in list.iter().filter(|e| avail.contains_key(&plugin_key(&e.name))) {
        let pl = &avail[&plugin_key(&e.name)];
        let h = pl.header.as_ref().ok();
        let implicit = imp.iter().any(|n| plugin_key(n) == plugin_key(&pl.name));
        rows.push(ModRow {
            key: pl.name.clone(),
            package: pl.name.clone(),
            name: pl.name.clone(),
            authors: h.map(|h| h.author.clone()).filter(|a| !a.is_empty()).into_iter().collect(),
            description: h.map(|h| h.description.clone()).unwrap_or_default(),
            website: None,
            version: None,
            latest: None,
            fetch: None,
            pack_key: None,
            installed_by: match (&pl.owner, implicit) {
                (Some(_), _) => InstalledBy::Strata,
                (None, true) => InstalledBy::Game,
                (None, false) => InstalledBy::User,
            },
            enabled: true,
            deprecated: false,
            icon: None,
            preview: None,
            folders: pl.path.parent().map(|d| d.display().to_string()).into_iter().collect(),
            files: Vec::new(),
            dependencies: h.map(|h| h.masters.iter().map(|m| Dependency { key: m.clone(), name: Some(m.clone()), ..Default::default() }).collect()).unwrap_or_default(),
            load_after: Vec::new(),
            load_before: Vec::new(),
            incompatible_with: Vec::new(),
            supported_versions: Vec::new(),
            supports_current: true,
            installed_at: None,
            updated: None,
            size: fs::metadata(&pl.path).ok().map(|m| m.len()),
            linked_path: None,
            problem: pl.header.as_ref().err().map(|e| format!("It could not be read: {e}.")),
        });
        info.push(PluginInfo {
            name: pl.name.clone(),
            master: h.is_some_and(|h| h.is_master(&pl.name, st.edition)),
            light: h.is_some_and(|h| h.is_light(&pl.name, st.edition)),
            form_version: h.map_or(0, |h| h.form_version),
            masters: h.map(|h| h.masters.clone()).unwrap_or_default(),
            owner_name: pl.owner.as_ref().map(|k| c.get(k).map_or(k.clone(), |m| m.name.clone())),
            owner: pl.owner.clone(),
            implicit,
        });
    }
    let game_active = (st.active().as_deref() == Some(id))
        .then(|| env.local_dir().and_then(|l| loadorder::read(st.edition, &l)))
        .flatten()
        .map(|g| {
            let mut order: Vec<String> = imp.clone();
            order.extend(loadorder::active(&g, &avail).into_iter().filter(|n| !imp.iter().any(|i| plugin_key(i) == plugin_key(n))));
            order
        })
        .filter(|g| g.iter().map(|n| plugin_key(n)).ne(active.iter().map(|n| plugin_key(n))));
    Ok(PluginsView { rows, info, active, game_active })
}

fn save_plugins(st: &SkyrimState, id: &str, active: &[String]) -> Res<PluginsView> {
    {
        let _ops = st.lock_ops();
        let env = st.env();
        let mut p = load_profile(st, id)?;
        let (avail, imp, _) = plugin_list(st, &env, &p);
        p.plugins = loadorder::normalize(&loadorder::merge(&p.plugins, active, &avail), &avail, &imp);
        save_profile(st, &mut p)?;
        if st.active().as_deref() == Some(id) && game::running(st.edition).is_empty() {
            write_plugins(st, &env, &p)?;
        }
    }
    plugins_view(st, id)
}

fn active_profile(st: &SkyrimState) -> Res<Profile> {
    load_profile(st, &st.active().ok_or("No profile is in use.")?)
}

pub fn check_plugins(st: &SkyrimState, keys: &[String]) -> Res<Vec<Issue>> {
    let p = active_profile(st)?;
    let (avail, imp, _) = plugin_list(st, &st.env(), &p);
    Ok(loadorder::check(st.edition, &avail, &imp, keys))
}

pub fn sort_plugins(st: &SkyrimState, keys: &[String], method: Option<&str>) -> Res<SortResult> {
    let have_loot = loot::exe(&st.root_dir).is_some_and(|e| e.is_file());
    match method.unwrap_or(if have_loot { "loot" } else { "masters" }) {
        "masters" => {
            let p = active_profile(st)?;
            let (avail, imp, _) = plugin_list(st, &st.env(), &p);
            Ok(loadorder::sort_masters(st.edition, &avail, &imp, keys))
        }
        "loot" => sort_with_loot(st, keys),
        other => Err(format!("Strata cannot sort plugins by {other}.")),
    }
}

/// Lets LOOT sort the order being edited: the profile's mods go in the game folder with that
/// order in plugins.txt, LOOT sorts it, and plugins.txt gets the saved order back until the user
/// saves LOOT's.
fn sort_with_loot(st: &SkyrimState, keys: &[String]) -> Res<SortResult> {
    let exe = loot::exe(&st.root_dir).ok_or("LOOT is not set up. Set it up under Settings → LOOT, or sort by masters only.")?;
    let _ops = st.lock_ops();
    let p = active_profile(st)?;
    let env = st.env();
    let (Some(game_dir), Some(local)) = (env.game_dir(), env.local_dir()) else { return Err(format!("{} was not found. Set its folder in Settings.", st.name())) };
    if !game::running(st.edition).is_empty() {
        return Err(format!("Close {} before sorting with LOOT.", st.name()));
    }
    let (avail, imp, _) = plugin_list(st, &env, &p);
    // LOOT will not sort while a master is missing or off, and says so only in its own window.
    let blocked = loadorder::check(st.edition, &avail, &imp, keys).into_iter().find(|i| matches!(i.kind, IssueKind::MissingDependency | IssueKind::DependencyDisabled));
    if let Some(i) = blocked {
        let state = if i.kind == IssueKind::MissingDependency { "not installed" } else { "not active" };
        return Err(format!("LOOT will not sort while {} needs {}, which is {state}.", i.key.unwrap_or_default(), i.other.unwrap_or_default()));
    }
    apply(st, &p)?;
    let trial = loadorder::normalize(&loadorder::merge(&p.plugins, keys, &avail), &avail, &imp);
    loadorder::write(st.edition, &local, &trial, &avail, &imp)?;
    let ran = loot::sort(&st.root_dir, &exe, st.edition, &game_dir, &local);
    let sorted = loadorder::read(st.edition, &local);
    write_plugins(st, &env, &p)?;
    ran?;
    let sorted = sorted.ok_or("LOOT left no plugins.txt to read.")?;
    let mut order: Vec<String> = imp.iter().filter(|n| keys.iter().any(|k| plugin_key(k) == plugin_key(n))).cloned().collect();
    for n in loadorder::active(&sorted, &avail) {
        if !order.iter().any(|o| plugin_key(o) == plugin_key(&n)) && keys.iter().any(|k| plugin_key(k) == plugin_key(&n)) {
            order.push(n);
        }
    }
    let rest: Vec<String> = keys.iter().filter(|k| !order.iter().any(|o| plugin_key(o) == plugin_key(k))).cloned().collect();
    order.extend(rest);
    let moved = order.iter().zip(keys).filter(|(a, b)| plugin_key(a) != plugin_key(b)).count();
    Ok(SortResult { order, moved, ignored: Vec::new() })
}

// ----- Settings -----

/// Moves a folder, across drives if it must.
fn move_dir(from: &Path, to: &Path) -> Res<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    crate::files::copy_tree(from, to)?;
    fs::remove_dir_all(from).ctx(|| format!("Could not remove {} after copying it", from.display()))
}

fn save_settings(st: &SkyrimState, mut s: Settings) -> Res<Env> {
    let _ops = st.lock_ops();
    let old = st.env();
    s.active_profile = st.active();
    let new = game::detect(st.edition, &s, &st.data_dir, st.local_appdata.as_deref());
    let (from, to) = (old.mods_dir(), new.mods_dir());
    let mut c = store::load(&st.data_dir);
    if from != to && !c.is_empty() {
        if to.starts_with(&from) || from.starts_with(&to) {
            return Err("The new mods folder cannot be inside the old one, or the other way round.".into());
        }
        // Mods leave the game folder before their folders move, and come back after.
        if let Some(game_dir) = old.game_dir() {
            deploy::deploy(&deploy::record_path(&st.data_dir), &game_dir, &[], old.links)?;
        }
        for k in c.keys().cloned().collect::<Vec<_>>() {
            if from.join(&k).is_dir() {
                move_dir(&from.join(&k), &to.join(&k))?;
            }
        }
        if from.join(store::DOWNLOADS).is_dir() {
            move_dir(&from.join(store::DOWNLOADS), &to.join(store::DOWNLOADS))?;
        }
        let old_downloads = from.join(store::DOWNLOADS);
        for m in c.values_mut() {
            if let Some(rest) = m.archive.as_ref().and_then(|a| Path::new(a).strip_prefix(&old_downloads).ok().map(Path::to_path_buf)) {
                m.archive = Some(to.join(store::DOWNLOADS).join(rest).display().to_string());
            }
        }
        store::save(&st.data_dir, &c)?;
    }
    st.save_settings(s)?;
    if let Ok(p) = active_profile(st) {
        apply(st, &p)?;
    }
    Ok(st.env())
}

fn allow_assets(app: &AppHandle, st: &SkyrimState) {
    let _ = app.asset_protocol_scope().allow_directory(st.env().mods_dir().join(store::STAGING), true);
}

// ----- Commands -----

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimInit")]
pub struct Init {
    pub settings: Settings,
    pub env: Env,
    pub profiles: Vec<ProfileSummary>,
    pub active: String,
    pub loot: loot::Info,
}

fn init(app: &AppHandle, st: &SkyrimState) -> Res<Init> {
    {
        let _ops = st.lock_ops();
        if profiles::list::<Profile>(&st.data_dir).is_empty() {
            let id = create_profile(st, &NewProfile { name: "Default".into(), copy_of: None, options: serde_json::Value::Null })?;
            let mut s = st.settings().clone();
            s.active_profile = Some(id);
            st.save_settings(s)?;
        }
        let list = profiles::list::<Profile>(&st.data_dir);
        if !list.iter().any(|p| Some(&p.header.id) == st.active().as_ref()) {
            let mut s = st.settings().clone();
            s.active_profile = list.first().map(|p| p.header.id.clone());
            st.save_settings(s)?;
        }
    }
    allow_assets(app, st);
    // Bound first: a guard taken inside the struct below would live until its end, and `env`
    // takes the same lock.
    let settings = st.settings().clone();
    Ok(Init {
        settings,
        env: st.env(),
        profiles: profiles::summaries(&st.data_dir, &[]),
        active: st.active().unwrap_or_default(),
        loot: loot::info(&st.root_dir),
    })
}

#[tauri::command]
pub async fn skyrim_init(app: AppHandle, game: String) -> Res<Init> {
    blocking(move || init(&app, st_of(&app, &game)?)).await
}

#[tauri::command]
pub async fn skyrim_save_settings(app: AppHandle, game: String, settings: Settings) -> Res<Env> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let env = save_settings(st, settings)?;
        allow_assets(&app, st);
        Ok(env)
    })
    .await
}

#[tauri::command]
pub async fn skyrim_order_mods(app: AppHandle, game: String, profile: String, keys: Vec<String>) -> Res<Scan> {
    blocking(move || order_mods(st_of(&app, &game)?, &profile, &keys)).await
}

#[tauri::command]
pub async fn skyrim_plugins(app: AppHandle, game: String, profile: String) -> Res<PluginsView> {
    blocking(move || plugins_view(st_of(&app, &game)?, &profile)).await
}

#[tauri::command]
pub async fn skyrim_save_plugins(app: AppHandle, game: String, profile: String, active: Vec<String>) -> Res<PluginsView> {
    blocking(move || save_plugins(st_of(&app, &game)?, &profile, &active)).await
}

/// Asks Nexus Mods for newer files of the profile's mods; the scan shows them.
#[tauri::command]
pub async fn skyrim_check_updates(app: AppHandle, game: String, profile: String) -> Res<Scan> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        guard(&st.latest).clear();
        find_updates(st, &profile, None)?;
        scan(st, &profile)
    })
    .await
}

/// Installs an archive from disk, from no source.
#[tauri::command]
pub async fn skyrim_install_file(app: AppHandle, game: String, profile: String, path: String) -> Res<InstallResult> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let path = PathBuf::from(&path);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Mod".into());
        install_archive(st, &profile, &path, Incoming { name: stem, ..Default::default() }, &|name, inst, ctx, init| ask(&app, st, name, inst, ctx, init))?;
        Ok(InstallResult { scan: scan(st, &profile)?, errors: Vec::new() })
    })
    .await
}

/// Installs a mod again from the archive it came from, asking its installer's questions again.
#[tauri::command]
pub async fn skyrim_reinstall(app: AppHandle, game: String, profile: String, key: String) -> Res<InstallResult> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let m = store::load(&st.data_dir).get(&key).cloned().ok_or_else(|| format!("Strata did not install {key}."))?;
        let archive = m.archive.clone().map(PathBuf::from).filter(|a| a.is_file()).ok_or_else(|| format!("The archive {} came from is gone. Install it again from its source.", m.name))?;
        let inc = Incoming {
            name: m.name,
            version: m.version,
            fetch: m.fetch,
            file_name: m.file_name,
            category: m.category,
            author: m.author,
            summary: m.summary,
            page: m.page,
            replaces: Some(key),
            initial: m.fomod,
            ..Default::default()
        };
        install_archive(st, &profile, &archive, inc, &|name, inst, ctx, init| ask(&app, st, name, inst, ctx, init))?;
        Ok(InstallResult { scan: scan(st, &profile)?, errors: Vec::new() })
    })
    .await
}

/// Puts the profile in use in the game folder again.
#[tauri::command]
pub async fn skyrim_deploy(app: AppHandle, game: String) -> Res<Report> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let _ops = st.lock_ops();
        apply(st, &active_profile(st)?)
    })
    .await
}

/// Takes every mod out of the game folder, putting back what they replaced.
#[tauri::command]
pub async fn skyrim_purge(app: AppHandle, game: String) -> Res<Report> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let _ops = st.lock_ops();
        let env = st.env();
        let game_dir = env.game_dir().ok_or_else(|| format!("{} was not found.", st.name()))?;
        if !game::running(st.edition).is_empty() {
            return Err(format!("Close {} first.", st.name()));
        }
        let r = deploy::deploy(&deploy::record_path(&st.data_dir), &game_dir, &[], env.links)?;
        set_note(st, Some("The mods are out of the game folder. Any change to the mods, or the next launch, puts them back.".into()));
        Ok(r)
    })
    .await
}

#[tauri::command]
pub async fn skyrim_fomod_waiting(app: AppHandle, game: String) -> Res<Vec<Waiting>> {
    let st = st_of(&app, &game)?;
    Ok(guard(&st.sessions).iter().map(|(id, s)| Waiting { game: game.clone(), session: *id, name: s.name.clone(), selections: s.initial.clone() }).collect())
}

#[tauri::command]
pub async fn skyrim_fomod_view(app: AppHandle, game: String, session: u64, selections: Selections) -> Res<View> {
    let st = st_of(&app, &game)?;
    let s = guard(&st.sessions).get(&session).cloned().ok_or("That installer is no longer waiting.")?;
    Ok(s.installer.view(&selections, &s.ctx))
}

/// Answers an installer: the choices to install, or None to cancel.
#[tauri::command]
pub async fn skyrim_fomod_answer(app: AppHandle, game: String, session: u64, selections: Option<Selections>) -> Res<()> {
    let st = st_of(&app, &game)?;
    let s = guard(&st.sessions).get(&session).cloned().ok_or("That installer is no longer waiting.")?;
    s.answer.send(selections).map_err(|_| "That installer is no longer waiting.".to_string())
}

#[tauri::command]
pub async fn skyrim_nexus_search(app: AppHandle, game: String, text: String, sort: String, offset: usize, adult: bool) -> Res<nexus::NexusPage> {
    let n = nexus_game(st_of(&app, &game)?);
    blocking(move || nexus::search(n.domain, &text, &sort, offset, 50, adult)).await
}

#[tauri::command]
pub async fn skyrim_nexus_open_download(app: AppHandle, game: String, mod_id: u64, file_id: u64) -> Res<()> {
    let n = nexus_game(st_of(&app, &game)?);
    app.opener().open_url(nexus::manager_download_page(n.domain, mod_id, file_id), None::<&str>).map_err(|e| e.to_string())
}

/// What an nxm:// link points at, to show before installing it.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimLinkInfo")]
pub struct LinkInfo {
    pub mod_id: u64,
    pub file_id: u64,
    pub mod_name: String,
    pub file_name: String,
    pub version: String,
}

#[tauri::command]
pub async fn skyrim_nexus_link_info(app: AppHandle, game: String, link: String) -> Res<LinkInfo> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        nexus_source(st)?;
        let n = nexus_game(st);
        let l = nexus::parse_nxm(&link)?;
        if l.game != n.domain {
            return Err(format!("That link is for {}, not {}.", l.game, st.name()));
        }
        let d = nexus::details(n.domain, n.id, l.mod_id)?;
        let file = d.files.iter().find(|f| f.file_id == l.file_id);
        Ok(LinkInfo {
            mod_id: l.mod_id,
            file_id: l.file_id,
            file_name: file.map(|f| f.name.clone()).unwrap_or_else(|| format!("file {}", l.file_id)),
            version: file.map(|f| f.version.clone()).unwrap_or_default(),
            mod_name: d.info.name,
        })
    })
    .await
}

/// Installs a Nexus file: through the API for Premium members, else with the key of the nxm://
/// link the site's Mod Manager Download button sent.
#[tauri::command]
pub async fn skyrim_nexus_install(app: AppHandle, game: String, profile: String, mod_id: u64, file_id: u64, link: Option<String>) -> Res<InstallResult> {
    blocking(move || {
        let st = st_of(&app, &game)?;
        let src = nexus_source(st)?;
        let n = nexus_game(st);
        let fetch = ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string()));
        let url = match link.as_deref().map(nexus::parse_nxm).transpose()? {
            Some(l) => {
                let key = nexus::load_key(&st.root_dir).ok_or("Add your Nexus Mods API key in Settings first: Nexus Mods needs it for every download.")?;
                nexus::download_url(&key, n.domain, mod_id, file_id, Some(&l))?
            }
            None => match src.acquire(&fetch)? {
                Acquire::Download { url } => url,
                _ => return Err("Nexus Mods only lets Premium members download through the app. Use Mod Manager Download on the site.".into()),
            },
        };
        let inc = nexus_incoming(st, mod_id, file_id)?;
        let emit = emitter(&app);
        let label = inc.name.clone();
        let r = fetch_and_install(&app, st, &profile, &url, inc, &label, &emit);
        emit("", "done", 0, None);
        r?;
        Ok(InstallResult { scan: scan(st, &profile)?, errors: Vec::new() })
    })
    .await
}

#[tauri::command]
pub async fn skyrim_loot_info(app: AppHandle) -> Res<loot::Info> {
    Ok(loot::info(&state(&app, Edition::Se).root_dir))
}

/// Downloads LOOT's newest release for Strata's own use.
#[tauri::command]
pub async fn skyrim_loot_setup(app: AppHandle) -> Res<loot::Info> {
    blocking(move || loot::setup(&state(&app, Edition::Se).root_dir, |_, _| {})).await
}

#[tauri::command]
pub async fn skyrim_loot_set_path(app: AppHandle, path: Option<String>) -> Res<loot::Info> {
    blocking(move || loot::set_path(&state(&app, Edition::Se).root_dir, path)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::skyrim::plugin::tests::make;

    fn write(p: &Path, bytes: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    /// A scratch game folder, mods folder and data folder, with Skyrim SE's own masters.
    fn setup(name: &str) -> (PathBuf, SkyrimState) {
        let root = std::env::temp_dir().join(format!("strata-skyrim-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("game");
        write(&game.join("SkyrimSE.exe"), b"exe");
        for m in ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm"] {
            write(&game.join("Data").join(m), &make(1, 44, &[], "Bethesda"));
        }
        let mut st = SkyrimState::new(&root.join("app"), Edition::Se);
        st.local_appdata = Some(root.join("local"));
        st.save_settings(Settings { game_dir: game.display().to_string(), ..Default::default() }).unwrap();
        (root, st)
    }

    fn add_mod(st: &SkyrimState, key: &str, files: &[(&str, Vec<u8>)]) {
        let dir = st.env().mods_dir().join(key);
        for (f, body) in files {
            write(&dir.join(f), body);
        }
        let mut c = store::load(&st.data_dir);
        c.insert(key.into(), StoredMod { name: key.into(), version: "1.0".into(), ..Default::default() });
        store::save(&st.data_dir, &c).unwrap();
    }

    #[test]
    fn profiles_deploy_their_mods_and_plugins() {
        let (root, st) = setup("profiles");
        let id = create_profile(&st, &NewProfile { name: "Main".into(), copy_of: None, options: serde_json::Value::Null }).unwrap();
        add_mod(&st, "Lib", &[("Lib.esm", make(1, 44, &["Skyrim.esm"], "a")), ("textures/a.dds", b"lib".to_vec())]);
        add_mod(&st, "Patch", &[("Patch.esp", make(0, 44, &["Lib.esm"], "b")), ("textures/a.dds", b"patch".to_vec())]);
        let mut p = load_profile(&st, &id).unwrap();
        p.mods = vec![ModEntry { key: "Patch".into(), enabled: true }, ModEntry { key: "Lib".into(), enabled: true }];
        p.plugins = vec![Entry::new("Patch.esp", true), Entry::new("Lib.esm", true)];
        save_profile(&st, &mut p).unwrap();
        switch_profile(&st, &id).unwrap();

        let game = PathBuf::from(&st.settings().game_dir);
        assert_eq!(fs::read(game.join("Data/textures/a.dds")).unwrap(), b"lib", "Lib is lower, so it wins");
        let s = scan(&st, &id).unwrap();
        assert!(s.issues.iter().any(|i| i.kind == IssueKind::DuplicateFiles && i.key.as_deref() == Some("Lib") && i.other.as_deref() == Some("Patch")));

        let view = plugins_view(&st, &id).unwrap();
        assert_eq!(view.active[..5], ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm"]);
        assert!(view.info.iter().any(|i| i.name == "Lib.esm" && i.master && i.owner.as_deref() == Some("Lib")));
        assert!(!view.rows.iter().any(|r| r.key.eq_ignore_ascii_case("lib.esm") && r.installed_by == InstalledBy::User), "a deployed plugin is the mod's, not the game's");
        let issues = check_plugins(&st, &view.active).unwrap();
        assert!(issues.iter().all(|i| i.severity == Severity::Info), "the game loads Lib.esm first as a master: {issues:?}");

        let order = order_mods(&st, &id, &["Lib".into(), "Patch".into()]).unwrap();
        assert_eq!(order.mods.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["Lib", "Patch"]);
        assert_eq!(fs::read(game.join("Data/textures/a.dds")).unwrap(), b"patch");

        set_enabled(&st, &id, &["Lib".into()], false).unwrap();
        assert!(!game.join("Data/Lib.esm").exists());
        let issues = check_plugins(&st, &plugins_view(&st, &id).unwrap().active).unwrap();
        assert!(issues.iter().any(|i| i.kind == IssueKind::MissingDependency && i.key.as_deref() == Some("Patch.esp")));

        let saved = save_plugins(&st, &id, &plugins_view(&st, &id).unwrap().active).unwrap();
        assert!(load_profile(&st, &id).unwrap().plugins.iter().any(|e| e.name == "Lib.esm" && e.active), "the plugin of a mod that is off keeps its place");
        assert!(saved.game_active.is_none());

        remove(&st, &id, &["Lib".into(), "Patch".into()]).unwrap();
        assert!(!st.env().mods_dir().join("Lib").exists(), "no profile uses it now");
        assert!(!game.join("Data/textures").exists());
        assert!(game.join("Data/Skyrim.esm").is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    fn zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (n, body) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    fn never(_: &str, _: Installer, _: FilesCtx, _: Selections) -> Res<Selections> {
        panic!("a plain archive has no installer to ask")
    }

    #[test]
    fn archives_install_as_mods_of_the_profile() {
        let (root, st) = setup("archive");
        let id = create_profile(&st, &NewProfile { name: "Main".into(), copy_of: None, options: serde_json::Value::Null }).unwrap();
        let esp = make(0, 44, &["Skyrim.esm"], "me");
        let archive = root.join("Cool Mod-123-1-0.zip");
        zip(&archive, &[("Cool Mod/Cool.esp", &esp), ("Cool Mod/meshes/cool.nif", b"nif")]);
        let key = install_archive(&st, &id, &archive, Incoming { name: "Cool Mod".into(), ..Default::default() }, &never).unwrap();
        let dir = st.env().mods_dir().join(&key);
        assert!(dir.join("Cool.esp").is_file() && dir.join("meshes/cool.nif").is_file());
        let p = load_profile(&st, &id).unwrap();
        assert_eq!(p.mods, [ModEntry { key: key.clone(), enabled: true }]);
        assert!(p.plugins.iter().any(|e| e.name == "Cool.esp" && e.active));
        let staging = st.env().mods_dir().join(store::STAGING);
        assert!(!staging.read_dir().map(|mut r| r.next().is_some()).unwrap_or(false), "nothing is left in staging");

        // An installer's choices pick the files, and are kept for next time.
        let cfg = r#"<config><moduleName>Choice</moduleName><installSteps order="Explicit"><installStep name="Pick"><optionalFileGroups order="Explicit"><group name="Which" type="SelectExactlyOne"><plugins order="Explicit">
            <plugin name="Red"><description/><files><file source="red\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
            <plugin name="Blue"><description/><files><file source="blue\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
            </plugins></group></optionalFileGroups></installStep></installSteps></config>"#;
        let with_fomod = root.join("choice.zip");
        zip(&with_fomod, &[("fomod/ModuleConfig.xml", cfg.as_bytes()), ("red/Choice.esp", b"red"), ("blue/Choice.esp", b"blue")]);
        let blue = |_: &str, _: Installer, _: FilesCtx, initial: Selections| -> Res<Selections> {
            assert!(initial.is_empty());
            Ok(Selections::from([("0.0".to_string(), vec![1])]))
        };
        let key = install_archive(&st, &id, &with_fomod, Incoming { name: "Choice".into(), ..Default::default() }, &blue).unwrap();
        assert_eq!(fs::read(st.env().mods_dir().join(&key).join("Choice.esp")).unwrap(), b"blue");
        let kept = store::load(&st.data_dir)[&key].fomod.clone().unwrap();
        assert_eq!(kept[0].options, ["Blue"]);
        let cancel = |_: &str, _: Installer, _: FilesCtx, _: Selections| -> Res<Selections> { Err(CANCELLED.into()) };
        assert!(install_archive(&st, &id, &with_fomod, Incoming { name: "Choice".into(), ..Default::default() }, &cancel).is_err());
        assert_eq!(load_profile(&st, &id).unwrap().mods.len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
