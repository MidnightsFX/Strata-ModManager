//! Minecraft's own commands, its mod operations, and the state they share.

use super::game::{self, Env, Loader, Settings, Setup};
use super::install::{self, Planned, Target};
use super::launcher::{self, GameVersion, Installation, LoaderVersion};
use super::scan::{self, path_of, Cache, Found, Installed};
use super::{logs, DEF};
use crate::common::mods::{emitter, InstallResult, ModRef, Scan};
use crate::common::trouble;
use crate::common::profiles::{self, NewProfile, ProfileFile, ProfileHeader, ProfileSummary};
use crate::sources::curseforge::{self, CURSEFORGE};
use crate::sources::resolve::{Plan, PlanItem, Reason, Request};
use crate::sources::Fitting;
use crate::util::{blocking, now, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    pub setup: Setup,
    /// The files Strata installed in the profile folder.
    pub mods: Vec<Installed>,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

pub struct MinecraftState {
    pub data_dir: PathBuf,
    inner: Mutex<Inner>,
    /// The files the last plans would install, by download address or `install::pending_key`.
    planned: Mutex<HashMap<String, Planned>>,
    jars: Mutex<Cache>,
    /// Newer versions the last update check found, by profile and file.
    pub(super) latest: Mutex<HashMap<String, HashMap<String, String>>>,
    /// Held while a profile's files change.
    ops: Mutex<()>,
}

pub struct Inner {
    pub settings: Settings,
    pub env: Env,
}

pub(super) fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl MinecraftState {
    pub fn new(data_dir: PathBuf) -> Self {
        let settings: Settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let env = game::detect(&settings);
        MinecraftState { data_dir, inner: Mutex::new(Inner { settings, env }), planned: Mutex::default(), jars: Mutex::default(), latest: Mutex::default(), ops: Mutex::new(()) }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        guard(&self.inner)
    }

    pub fn lock_ops(&self) -> MutexGuard<'_, ()> {
        guard(&self.ops)
    }

    fn save_settings(&self, s: Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), &s)?;
        let mut g = self.lock();
        g.env = game::detect(&s);
        g.settings = s;
        Ok(())
    }

    /// The profile's folder, which the launcher installation uses as its game folder.
    pub fn dir(&self, id: &str) -> Res<PathBuf> {
        profiles::path(&self.data_dir, id)
    }
}

pub fn state(app: &AppHandle) -> State<'_, MinecraftState> {
    app.state::<MinecraftState>()
}

pub(super) fn load(st: &MinecraftState, id: &str) -> Res<Profile> {
    profiles::load(&st.data_dir, id)
}

pub(super) fn files(st: &MinecraftState, id: &str) -> Res<Vec<Found>> {
    Ok(scan::files(&st.dir(id)?, &mut guard(&st.jars)))
}

pub fn mods_scan(st: &MinecraftState, id: &str) -> Res<Scan> {
    let p = load(st, id)?;
    let latest = guard(&st.latest).get(id).cloned().unwrap_or_default();
    let mut s = scan::scan(&files(st, id)?, &p.setup, &p.mods, &latest);
    let (logged, hidden) = trouble::issues(&st.data_dir, &logs::files(&st.dir(id)?), &s.mods);
    s.issues.extend(logged);
    s.hidden = hidden;
    Ok(s)
}

fn found_of(st: &MinecraftState, id: &str, keys: &[String]) -> Res<Vec<Found>> {
    Ok(files(st, id)?.into_iter().filter(|f| keys.contains(&f.key)).collect())
}

pub fn mods_set_enabled(st: &MinecraftState, id: &str, keys: &[String], enabled: bool) -> Res<Scan> {
    let _ops = st.lock_ops();
    let dir = st.dir(id)?;
    for f in found_of(st, id, keys)?.into_iter().filter(|f| f.enabled != enabled) {
        let to = path_of(&dir, &f.file, enabled);
        std::fs::rename(&f.path, &to).map_err(|e| format!("Could not rename {}: {e}. Close Minecraft first if it is running.", f.file))?;
    }
    mods_scan(st, id)
}

pub fn mods_remove(st: &MinecraftState, id: &str, keys: &[String]) -> Res<Scan> {
    let _ops = st.lock_ops();
    let dir = st.dir(id)?;
    let mut p = load(st, id)?;
    for f in found_of(st, id, keys)? {
        crate::files::move_to_trash(&f.path, &dir.join(".trash")).map_err(|e| format!("{e}. Close Minecraft first if it is running."))?;
        p.mods.retain(|r| r.file != f.file);
    }
    profiles::save(&st.data_dir, &mut p)?;
    mods_scan(st, id)
}

pub(super) fn target<'a>(st: &MinecraftState, setup: &'a Setup, found: &[Found]) -> Target<'a> {
    let off = st.lock().settings.disabled_sources.clone();
    let on: Vec<&'static str> = DEF.sources_on(&off).map(|s| s.id()).collect();
    let root = st.data_dir.parent().unwrap_or(&st.data_dir);
    let curseforge_key = on.contains(&CURSEFORGE).then(|| curseforge::load_key(root)).flatten();
    let provided: HashSet<String> = found.iter().flat_map(|f| std::iter::once(f.info.id.clone()).chain(f.info.provides.iter().cloned())).filter(|i| !i.is_empty()).collect();
    Target { setup, on, curseforge_key, provided }
}

pub(super) fn remember(st: &MinecraftState, files: Vec<(String, Planned)>) {
    guard(&st.planned).extend(files);
}

pub fn mods_plan(st: &MinecraftState, id: &str, requests: &[Request]) -> Res<Plan> {
    let p = load(st, id)?;
    let found = files(st, id)?;
    let (plan, files) = install::plan(&target(st, &p.setup, &found), &p.mods, requests)?;
    remember(st, files);
    Ok(plan)
}

/// Newer versions of the profile's files (those of `keys`, or all).
fn find_updates(st: &MinecraftState, id: &str, keys: Option<&[String]>) -> Res<Vec<(String, Request, String)>> {
    let p = load(st, id)?;
    let found = files(st, id)?;
    let chosen: Vec<&Installed> = p.mods.iter().filter(|r| keys.is_none_or(|k| found.iter().any(|f| f.file == r.file && k.contains(&f.key)))).collect();
    install::updates(&target(st, &p.setup, &found), &st.dir(id)?, &chosen)
}

pub fn mods_plan_updates(st: &MinecraftState, id: &str, keys: Option<&[String]>) -> Res<Plan> {
    let requests: Vec<Request> = find_updates(st, id, keys)?.into_iter().map(|(_, r, _)| r).collect();
    let mut plan = mods_plan(st, id, &requests)?;
    for it in plan.items.iter_mut().filter(|i| i.reason == Reason::Requested) {
        it.reason = Reason::Update;
    }
    Ok(plan)
}

pub fn mods_install(app: &AppHandle, id: &str, items: &[PlanItem]) -> Res<InstallResult> {
    let st = state(app);
    let emit = emitter(app);
    let mut errors = Vec::new();
    {
        let _ops = st.lock_ops();
        let dir = st.dir(id)?;
        let mut p = load(&st, id)?;
        let mut done = HashSet::new();
        for it in items {
            let Some(planned) = guard(&st.planned).get(&it.url).cloned() else {
                errors.push(format!("{}: plan the install again", it.name.as_deref().unwrap_or(&it.full_name)));
                continue;
            };
            match install::install(&dir, &mut p.mods, &planned, &it.url, &emit) {
                Ok(()) => {
                    profiles::save(&st.data_dir, &mut p)?;
                    done.insert(planned.record.fetch.id);
                }
                Err(e) => errors.push(format!("{}: {e}", planned.record.name)),
            }
        }
        emit("", "done", 0, None);
        if let Some(l) = guard(&st.latest).get_mut(id) {
            l.retain(|file, _| p.mods.iter().any(|r| &r.file == file && !done.contains(&r.fetch.id)));
        }
    }
    Ok(InstallResult { scan: mods_scan(&st, id)?, errors })
}

pub fn mods_install_file(app: &AppHandle, id: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
    let st = state(app);
    let planned = match guard(&st.planned).get(&install::pending_key(fetch)).cloned() {
        Some(p) => p,
        None => {
            let p = load(&st, id)?;
            install::planned_for(&target(&st, &p.setup, &files(&st, id)?), fetch)?
        }
    };
    {
        let _ops = st.lock_ops();
        let mut p = load(&st, id)?;
        install::install_downloaded(&st.dir(id)?, &mut p.mods, &planned, path)?;
        profiles::save(&st.data_dir, &mut p)?;
    }
    Ok(InstallResult { scan: mods_scan(&st, id)?, errors: Vec::new() })
}

fn summaries(data: &Path) -> Vec<ProfileSummary> {
    profiles::summaries(data, &["setup"])
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CreateOptions {
    setup: Setup,
}

pub fn create_profile(st: &MinecraftState, req: &NewProfile) -> Res<String> {
    let opts: CreateOptions = if req.options.is_null() { CreateOptions::default() } else { serde_json::from_value(req.options.clone()).map_err(|e| e.to_string())? };
    let copy = req.copy_of.as_deref().map(|id| Ok::<_, String>((load(st, id)?, st.dir(id)?))).transpose()?;
    let p: Profile = profiles::create(&st.data_dir, &req.name, |p: &mut Profile, folder| {
        match copy {
            Some((src, from)) => {
                p.setup = src.setup;
                p.mods = src.mods;
                crate::files::copy_tree(&from, folder)
            }
            None => {
                p.setup = opts.setup;
                Ok(())
            }
        }
    })?;
    Ok(p.header.id)
}

pub fn switch_profile(st: &MinecraftState, id: &str) -> Res<()> {
    load(st, id)?;
    let mut s = st.lock().settings.clone();
    s.active_profile = Some(id.to_string());
    st.save_settings(s)
}

fn installation_key(id: &str) -> String {
    format!("strata-{id}")
}

/// Writes the loader's version file and the profile's installation into the launcher, then opens
/// the launcher with that installation selected. The user presses Play there. A launcher that is
/// already open keeps its own selection, which the warnings say.
pub fn launch(st: &MinecraftState, id: &str) -> Res<Vec<String>> {
    let (settings, env) = {
        let g = st.lock();
        (g.settings.clone(), g.env.clone())
    };
    let mc_dir = env.minecraft_dir().ok_or_else(|| env.problems.first().cloned().unwrap_or_else(|| "The .minecraft folder is unknown.".into()))?;
    let launcher = env.launcher.clone().ok_or_else(|| env.problems.last().cloned().unwrap_or_else(|| "The Minecraft Launcher is not installed.".into()))?;
    let mut p = load(st, id)?;
    let version_id = launcher::ensure_version(&mc_dir, &p.setup)?;
    let game_dir = st.dir(id)?;
    let name = format!("{} (Strata)", p.header.name);
    let inst = Installation { key: installation_key(id), name: &name, version_id: &version_id, game_dir: &game_dir };
    let mut warnings = Vec::new();
    if !game::launcher_running(&settings) {
        launcher::write_installation(&mc_dir, &inst, now())?;
    } else if launcher::has_installation(&mc_dir, &inst) {
        warnings.push(format!("The Minecraft Launcher was already open, so Strata could not select {name} in it. Choose it there, then press Play."));
    } else {
        return Err("Close the Minecraft Launcher first: Strata adds this profile to it, and the launcher would write over the change while it is open.".into());
    }
    game::open_launcher(&launcher)?;
    p.header.last_launched = Some(now());
    profiles::save(&st.data_dir, &mut p)?;
    Ok(warnings)
}

/// Takes the profile's installation out of the launcher, when the launcher is closed.
pub fn forget_installation(st: &MinecraftState, id: &str) {
    let (settings, env) = {
        let g = st.lock();
        (g.settings.clone(), g.env.clone())
    };
    if let Some(mc_dir) = env.minecraft_dir().filter(|_| !game::launcher_running(&settings)) {
        let _ = launcher::remove_installation(&mc_dir, &installation_key(id));
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitData {
    env: Env,
    settings: Settings,
    profiles: Vec<ProfileSummary>,
    active: String,
}

#[tauri::command]
pub async fn minecraft_init(app: AppHandle) -> Res<InitData> {
    blocking(move || {
        let st = state(&app);
        let env = {
            let mut g = st.lock();
            g.env = game::detect(&g.settings);
            g.env.clone()
        };
        let data = &st.data_dir;
        let mut all: Vec<Profile> = profiles::list(data);
        if all.is_empty() {
            let p: Profile = profiles::create(data, "Default", |_: &mut Profile, _| Ok(()))?;
            all = vec![p];
        }
        let mut settings = st.lock().settings.clone();
        let active = settings.active_profile.clone().filter(|id| all.iter().any(|p| &p.header.id == id)).unwrap_or_else(|| all[0].header.id.clone());
        if settings.active_profile.as_deref() != Some(active.as_str()) {
            settings.active_profile = Some(active.clone());
            st.save_settings(settings.clone())?;
        }
        Ok(InitData { env, settings, profiles: summaries(data), active })
    })
    .await
}

#[tauri::command]
pub async fn minecraft_save_settings(app: AppHandle, settings: Settings) -> Res<Env> {
    blocking(move || {
        let st = state(&app);
        st.save_settings(settings)?;
        let env = st.lock().env.clone();
        Ok(env)
    })
    .await
}

#[tauri::command]
pub async fn minecraft_get_setup(app: AppHandle, id: String) -> Res<Setup> {
    blocking(move || Ok(load(&state(&app), &id)?.setup)).await
}

/// Changes what the profile runs. The launcher installation follows at the next launch.
#[tauri::command]
pub async fn minecraft_set_setup(app: AppHandle, id: String, setup: Setup) -> Res<Vec<ProfileSummary>> {
    blocking(move || {
        let st = state(&app);
        let _ops = st.lock_ops();
        let mut p = load(&st, &id)?;
        p.setup = setup;
        profiles::save(&st.data_dir, &mut p)?;
        guard(&st.latest).remove(&id);
        Ok(summaries(&st.data_dir))
    })
    .await
}

#[tauri::command]
pub async fn minecraft_versions() -> Res<Vec<GameVersion>> {
    blocking(launcher::game_versions).await
}

#[tauri::command]
pub async fn minecraft_loader_versions(loader: Loader, version: String) -> Res<Vec<LoaderVersion>> {
    blocking(move || launcher::loader_versions(loader, &version)).await
}

/// Asks the sources for newer versions of the profile's files, and shows them on its mods.
#[tauri::command]
pub async fn minecraft_check_updates(app: AppHandle, id: String) -> Res<Scan> {
    blocking(move || {
        let st = state(&app);
        let found = find_updates(&st, &id, None)?;
        guard(&st.latest).insert(id.clone(), found.into_iter().map(|(file, _, version)| (file, version)).collect());
        mods_scan(&st, &id)
    })
    .await
}

/// The versions of a Modrinth or CurseForge project that fit the profile.
#[tauri::command]
pub async fn minecraft_versions_for(app: AppHandle, profile: String, source: String, id: String) -> Res<Fitting> {
    blocking(move || {
        let st = state(&app);
        let p = load(&st, &profile)?;
        install::fitting(&target(&st, &p.setup, &[]), &source, &id)
    })
    .await
}
