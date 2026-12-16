//! The commands of BepInEx games, each taking the game it is for. File and network work runs off
//! the UI thread.

use super::game::{self, doorstop_args, doorstop_major, LaunchMode, LaunchOptions, LaunchPlan, Env};
use super::install::{self, is_loader, loader_present};
use super::profile::{self, InstalledMod, Profile};
use super::scan::{self, Issue, IssueKind, Scan, Severity};
use crate::common::game::{source_on, GameId, Games, LaunchRequest, Launched, NexusGame};
use super::settings::Settings;
use super::local::{self, LocalKind};
use super::import;
use super::{deploy, logs, process, SourceStatus, BepState};
use crate::common::trouble::{self, LogFile, Watch};
use crate::common::import::{ImportItem, ImportReport, ImportedProfile, OtherProfile};
use crate::common::profiles::{NewProfile, ProfileSummary};
use crate::formats::ini::{self, Dialect};
use crate::common::mods::{emitter, InstallResult, InstalledBy, ModRef, ProgressFn, NEXUS};
use crate::sources::nexus::NexusSource;
use crate::sources::{self, index, markdown, nexus, packages, Acquire, FoundListing, ModSource, SourceLink};
use crate::sources::resolve::{self, Plan, PlanItem, Reason, Request};
use crate::sources::search::{self, Have, Page, Query};
use crate::util::{blocking, now, Ctx, Res};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

fn st<'a>(app: &'a AppHandle, game: &GameId) -> Res<&'a BepState> {
    super::state(app, game.as_str())
}

pub(crate) fn profile_dir(st: &BepState, id: &str) -> Res<PathBuf> {
    profile::path(&st.data_dir, id)
}

pub fn haves(p: &Profile) -> HashMap<String, Have> {
    p.mods.iter().map(|m| (m.full_name.to_ascii_lowercase(), Have { version: m.version.clone(), source: m.source.clone() })).collect()
}

fn summaries(st: &BepState) -> Vec<ProfileSummary> {
    crate::common::profiles::summaries(&st.data_dir, &[])
}

/// The profile's BepInEx logs, current since the game or server last started with it.
pub(crate) fn log_files(st: &BepState, p: &Profile) -> Res<Vec<LogFile>> {
    let since = p.header.last_launched.max(crate::common::server::last_start(&st.data_dir, &p.header.id));
    Ok(logs::files(&profile_dir(st, &p.header.id)?, since.map(|t| t - 5)))
}

/// The scan plus what the indexes know (newer versions and deprecated packages) and what the
/// logs say.
pub fn scan_profile(st: &BepState, p: &Profile) -> Res<Scan> {
    let dir = profile_dir(st, &p.header.id)?;
    let mut s = scan::scan(&dir, p);
    let (logged, hidden) = trouble::issues(&st.data_dir, &log_files(st, p)?, &s.mods);
    s.issues.extend(logged);
    s.hidden = hidden;
    let indexes = st.indexes();
    for m in s.mods.iter_mut().filter(|m| m.installed_by == InstalledBy::Strata) {
        let Some(f) = &m.fetch else { continue };
        let Some(pkg) = indexes.iter().find(|i| i.source.id == f.source).and_then(|i| i.get(&f.id)) else { continue };
        m.deprecated = pkg.deprecated;
        let latest = &pkg.versions[0];
        if m.version.as_deref().is_some_and(|v| latest.key > index::version_key(v)) {
            m.latest = Some(latest.number.to_string());
            s.issues.push(Issue { version: m.latest.clone(), ..Issue::new(Severity::Info, IssueKind::UpdateAvailable, Some(&m.key), format!("{} {} is out.", m.name, latest.number)) });
        }
        if pkg.deprecated {
            s.issues.push(Issue::new(Severity::Warning, IssueKind::Deprecated, Some(&m.key), format!("{} is marked deprecated by its author.", m.name)));
        }
    }
    if s.loader.as_ref().is_some_and(|l| l.managed) {
        if let Some(m) = p.mods.iter().find(|m| is_loader(&m.full_name)) {
            let newer = indexes.iter().find_map(|i| i.get(&m.full_name)).map(|pkg| &pkg.versions[0]).filter(|l| l.key > index::version_key(&m.version));
            if let Some(l) = newer {
                s.issues.push(Issue {
                    version: Some(l.number.to_string()),
                    ..Issue::new(Severity::Info, IssueKind::UpdateAvailable, Some(&m.full_name), format!("BepInEx {} is out.", l.number))
                });
            }
        }
    }
    Ok(s)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Init {
    env: Env,
    settings: Settings,
    profiles: Vec<ProfileSummary>,
    profile: Profile,
    scan: Scan,
    sources: Vec<SourceStatus>,
    data_dir: String,
}

fn allow_assets(app: &AppHandle, st: &BepState) {
    let scope = app.asset_protocol_scope();
    let _ = scope.allow_directory(&st.data_dir, true);
    for f in &st.settings().local_folders {
        let _ = scope.allow_directory(f, true);
    }
}

#[tauri::command]
pub async fn bepinex_init(app: AppHandle, game: GameId) -> Res<Init> {
    let id = st(&app, &game)?.def.game.id;
    let a = app.clone();
    let init = blocking(move || {
        let st = st(&a, &game)?;
        allow_assets(&a, st);
        let env = game::detect(st.def, &st.settings());
        let all = {
            let _ops = st.lock_ops();
            let mut all = profile::list(&st.data_dir);
            if all.is_empty() {
                all.push(profile::create(&st.data_dir, "Default")?);
            }
            all
        };
        let mut s = st.settings().clone();
        let active = s.active_profile.clone().filter(|id| all.iter().any(|p| &p.header.id == id)).unwrap_or_else(|| all[0].header.id.clone());
        if s.active_profile.as_deref() != Some(&active) {
            s.active_profile = Some(active.clone());
            st.save_settings(s.clone())?;
        }
        let profile = profile::load(&st.data_dir, &active)?;
        let scan = scan_profile(st, &profile)?;
        Ok(Init {
            env,
            settings: s,
            profiles: summaries(st),
            profile,
            scan,
            sources: st.statuses(),
            data_dir: st.data_dir.display().to_string(),
        })
    })
    .await?;
    load_indexes(app, id, false);
    Ok(init)
}

#[derive(Clone, Serialize)]
struct SourcesEvent<'a> {
    game: &'a str,
    sources: Vec<SourceStatus>,
}

fn emit_sources(app: &AppHandle, st: &BepState) {
    let _ = app.emit("bepinex-sources", SourcesEvent { game: st.def.game.id, sources: st.statuses() });
}

/// Loads cached indexes and refreshes the stale ones (all of them with `force`), in the
/// background; `bepinex-sources` events report progress.
fn load_indexes(app: AppHandle, game: &'static str, force: bool) {
    std::thread::spawn(move || {
        let Ok(st) = super::state(&app, game) else { return };
        st.prune_indexes();
        let sources = st.sources();
        sources.par_iter().for_each(|src| {
            {
                let mut status = st.status();
                let s = status.entry(src.id.clone()).or_default();
                if s.loading {
                    return;
                }
                s.loading = true;
                s.error = None;
            }
            emit_sources(&app, st);
            let mut have = st.index(&src.id);
            if have.is_none() {
                if let Some(i) = index::load_cached(&st.data_dir, src) {
                    st.set_index(i);
                    have = st.index(&src.id);
                    emit_sources(&app, st);
                }
            }
            let stale = have.as_ref().is_none_or(|i| now() - i.fetched() > index::MAX_AGE);
            let mut error = None;
            if force || stale {
                match index::refresh(&st.data_dir, src, have.is_some()) {
                    Ok(Some(i)) => st.set_index(i),
                    Ok(None) => {
                        if let Some(old) = &have {
                            old.touch();
                        }
                    }
                    Err(e) => error = Some(e),
                }
            }
            {
                let mut status = st.status();
                let s = status.entry(src.id.clone()).or_default();
                s.loading = false;
                s.error = error;
                if let Some(i) = st.index(&src.id) {
                    s.fetched = i.fetched();
                }
            }
            emit_sources(&app, st);
        });
    });
}

#[tauri::command]
pub async fn bepinex_refresh_sources(app: AppHandle, game: GameId, force: bool) -> Res<Vec<SourceStatus>> {
    let st = st(&app, &game)?;
    load_indexes(app.clone(), st.def.game.id, force);
    Ok(st.statuses())
}

#[tauri::command]
pub async fn bepinex_save_settings(app: AppHandle, game: GameId, settings: Settings) -> Res<Env> {
    let id = st(&app, &game)?.def.game.id;
    let a = app.clone();
    let env = blocking(move || {
        let st = st(&a, &game)?;
        let sources_changed = {
            let old = st.settings();
            old.sources != settings.sources || old.disabled_sources != settings.disabled_sources
        };
        st.save_settings(settings)?;
        allow_assets(&a, st);
        if sources_changed {
            st.prune_indexes();
        }
        let env = game::detect(st.def, &st.settings());
        Ok((env, sources_changed))
    })
    .await?;
    if env.1 {
        load_indexes(app, id, false);
    }
    Ok(env.0)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    profile: Profile,
    profiles: Vec<ProfileSummary>,
}

pub(crate) fn view(st: &BepState, p: Profile) -> Res<ProfileView> {
    Ok(ProfileView { profiles: summaries(st), profile: p })
}

/// The newest of the game's BepInExPack: from a loaded index, or else asked of Thunderstore
/// directly so a new profile works before the index has loaded.
pub fn loader_item(st: &BepState) -> Res<PlanItem> {
    let loader = st.def.loader;
    for idx in st.indexes() {
        if let Some(p) = idx.get(loader) {
            let v = &p.versions[0];
            return Ok(PlanItem {
                full_name: loader.into(),
                name: None,
                version: v.number.to_string(),
                source: idx.source.id.clone(),
                url: idx.download_url(p, v),
                size: v.size,
                reason: Reason::Dependency,
                replaces: None,
            });
        }
    }
    #[derive(Deserialize)]
    struct Latest {
        version_number: String,
        download_url: String,
    }
    #[derive(Deserialize)]
    struct Pkg {
        latest: Latest,
    }
    let (owner, name) = loader.split_once('-').ok_or("The BepInEx pack has no owner in its name.")?;
    let p: Pkg = crate::net::get_json(&format!("https://thunderstore.io/api/experimental/package/{owner}/{name}/"))?;
    Ok(PlanItem {
        full_name: loader.into(),
        name: None,
        version: p.latest.version_number,
        source: crate::sources::THUNDERSTORE.into(),
        url: p.latest.download_url,
        size: 0,
        reason: Reason::Dependency,
        replaces: None,
    })
}

/// A copy of `copy_of`, or else a new profile with BepInEx installed. A failed install shows
/// on the new profile as a missing loader.
pub fn create_profile(app: &AppHandle, st: &BepState, req: &NewProfile) -> Res<String> {
    if let Some(from) = &req.copy_of {
        return Ok(profile::duplicate(&st.data_dir, from, &req.name)?.header.id);
    }
    let id = profile::create(&st.data_dir, &req.name)?.header.id;
    install_items(app, st, &id, &[loader_item(st)?])?;
    Ok(id)
}

pub fn switch_profile(st: &BepState, id: &str) -> Res<()> {
    profile::load(&st.data_dir, id)?;
    let mut s = st.settings().clone();
    s.active_profile = Some(id.to_string());
    st.save_settings(s)
}

#[tauri::command]
pub async fn bepinex_update_profile(app: AppHandle, game: GameId, id: String, launch: LaunchOptions, notes: String) -> Res<Profile> {
    blocking(move || {
        let st = st(&app, &game)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        p.launch = launch;
        p.header.notes = notes;
        profile::save(&st.data_dir, &mut p)?;
        Ok(p)
    })
    .await
}

pub(crate) fn mods_scan(st: &BepState, id: &str) -> Res<Scan> {
    scan_profile(st, &profile::load(&st.data_dir, id)?)
}

/// The files of an unmanaged entry (`local:<route>/<entry>`).
fn local_files(dir: &Path, key: &str) -> Res<(PathBuf, Vec<PathBuf>)> {
    let rel = key.strip_prefix("local:").ok_or("Not a local mod")?;
    let (route, entry) = rel.split_once('/').ok_or("Not a local mod")?;
    if !["plugins", "patchers"].contains(&route) || entry.contains(['/', '\\']) || entry.starts_with('.') {
        return Err("Not a local mod".into());
    }
    let path = dir.join("BepInEx").join(route).join(entry);
    let files = if path.is_dir() { crate::files::walk(&path) } else { vec![path.clone()] };
    Ok((path, files))
}

pub(crate) fn mods_set_enabled(st: &BepState, id: &str, keys: &[String], enabled: bool) -> Res<Scan> {
    let _ops = st.lock_ops();
    let dir = profile_dir(st, id)?;
    process::ensure_profile_free(&dir)?;
    let mut p = profile::load(&st.data_dir, id)?;
    for key in keys {
        if key.starts_with("local:") {
            let (_, files) = local_files(&dir, key)?;
            install::set_files_enabled(&files, enabled)?;
        } else if let Some(m) = p.mods.iter_mut().find(|m| m.full_name.eq_ignore_ascii_case(key)) {
            install::set_enabled(&dir, m, enabled)?;
            m.enabled = enabled;
        }
    }
    profile::save(&st.data_dir, &mut p)?;
    scan_profile(st, &p)
}

pub(crate) fn mods_remove(st: &BepState, id: &str, keys: &[String]) -> Res<Scan> {
    let _ops = st.lock_ops();
    let dir = profile_dir(st, id)?;
    process::ensure_profile_free(&dir)?;
    let mut p = profile::load(&st.data_dir, id)?;
    for key in keys {
        if key.starts_with("local:") {
            let (path, _) = local_files(&dir, key)?;
            crate::files::move_to_trash(&path, &dir.join(".trash"))?;
        } else if let Some(i) = p.mods.iter().position(|m| m.full_name.eq_ignore_ascii_case(key)) {
            if is_loader(&p.mods[i].full_name) {
                return Err("BepInEx cannot be removed from a profile; use Launch vanilla to play without mods.".into());
            }
            install::uninstall(&dir, &p.mods[i])?;
            p.mods.remove(i);
        }
    }
    profile::save(&st.data_dir, &mut p)?;
    scan_profile(st, &p)
}

pub(crate) fn mods_plan(st: &BepState, id: &str, requests: &[Request]) -> Res<Plan> {
    let p = profile::load(&st.data_dir, id)?;
    let dir = profile_dir(st, id)?;
    Ok(resolve::plan(&st.indexes(), &haves(&p), install::loader(loader_present(&dir)), requests))
}

pub(crate) fn mods_plan_updates(st: &BepState, id: &str, keys: Option<&[String]>) -> Res<Plan> {
    let p = profile::load(&st.data_dir, id)?;
    let dir = profile_dir(st, id)?;
    let indexes = st.indexes();
    let have = haves(&p);
    let requests: Vec<Request> = p
        .mods
        .iter()
        .filter(|m| keys.is_none_or(|k| k.iter().any(|k| k.eq_ignore_ascii_case(&m.full_name))))
        .filter(|m| m.linked_path.is_none())
        .filter(|m| search::update_for(&indexes, &m.full_name, &have[&m.full_name.to_ascii_lowercase()]).is_some())
        .map(|m| Request { source: m.source.clone(), full_name: m.full_name.clone(), version: None })
        .collect();
    let mut plan = resolve::plan(&indexes, &have, install::loader(loader_present(&dir)), &requests);
    for it in plan.items.iter_mut().filter(|i| i.reason == Reason::Requested) {
        it.reason = Reason::Update;
    }
    Ok(plan)
}

/// Downloads plan items into the package cache, four at a time.
pub(crate) fn fetch_items(st: &BepState, items: &[PlanItem], progress: ProgressFn) -> Res<Vec<Res<PathBuf>>> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().map_err(|e| e.to_string())?;
    Ok(pool.install(|| {
        items
            .par_iter()
            .map(|it| packages::fetch(&st.data_dir, &it.source, &it.full_name, &it.version, &it.url, |done, total| progress(&it.full_name, "download", done, total)))
            .collect()
    }))
}

/// Downloads and installs plan items into a profile. Returns the packages that failed, with why.
pub fn install_into(st: &BepState, id: &str, items: &[PlanItem], progress: ProgressFn) -> Res<Vec<String>> {
    let _ops = st.lock_ops();
    let dir = profile_dir(st, id)?;
    process::ensure_profile_free(&dir)?;
    let fetched = fetch_items(st, items, progress)?;
    let mut p = profile::load(&st.data_dir, id)?;
    let errors = install_fetched(st, &dir, &mut p, items, fetched, progress)?;
    Ok(errors.into_iter().map(|(name, e)| format!("{name}: {e}")).collect())
}

/// Installs downloaded plan items, replacing other versions and keeping them on or off, and
/// saves the profile after each. The caller holds `lock_ops`. Returns (package, why) for each
/// that failed.
pub(crate) fn install_fetched(st: &BepState, dir: &Path, p: &mut Profile, items: &[PlanItem], fetched: Vec<Res<PathBuf>>, progress: ProgressFn) -> Res<Vec<(String, String)>> {
    let mut errors = Vec::new();
    for (it, pkg) in items.iter().zip(fetched) {
        let pkg = match pkg {
            Ok(d) => d,
            Err(e) => {
                errors.push((it.full_name.clone(), e));
                continue;
            }
        };
        progress(&it.full_name, "install", 0, None);
        let mut was_enabled = true;
        if let Some(i) = p.mods.iter().position(|m| m.full_name.eq_ignore_ascii_case(&it.full_name)) {
            was_enabled = p.mods[i].enabled;
            install::uninstall(dir, &p.mods[i])?;
            p.mods.remove(i);
        }
        let files = match install::install(&pkg, dir, &it.full_name) {
            Ok(f) => f,
            Err(e) => {
                errors.push((it.full_name.clone(), e));
                continue;
            }
        };
        let m = InstalledMod {
            full_name: it.full_name.clone(),
            version: it.version.clone(),
            source: it.source.clone(),
            enabled: true,
            installed_at: now(),
            files,
            ..Default::default()
        };
        if !was_enabled {
            install::set_enabled(dir, &m, false)?;
        }
        p.mods.push(InstalledMod { enabled: was_enabled, ..m });
        profile::save(&st.data_dir, p)?;
    }
    Ok(errors)
}

fn install_items(app: &AppHandle, st: &BepState, id: &str, items: &[PlanItem]) -> Res<Vec<String>> {
    let emit = emitter(app);
    let errors = install_into(st, id, items, &emit);
    emit("", "done", 0, None);
    errors
}

pub(crate) fn mods_install(app: &AppHandle, st: &BepState, id: &str, items: &[PlanItem]) -> Res<InstallResult> {
    let errors = install_items(app, st, id, items)?;
    Ok(InstallResult { scan: mods_scan(st, id)?, errors })
}

#[tauri::command]
pub async fn bepinex_install_loader(app: AppHandle, game: GameId, id: String) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app, &game)?;
        mods_install(&app, st, &id, &[loader_item(st)?])
    })
    .await
}

#[tauri::command]
pub async fn bepinex_search(app: AppHandle, game: GameId, id: String, query: Query) -> Res<Page> {
    blocking(move || {
        let st = st(&app, &game)?;
        let p = profile::load(&st.data_dir, &id)?;
        Ok(search::search(&st.indexes(), &haves(&p), &query))
    })
    .await
}

/// The README or changelog inside an installed mod's folder.
#[tauri::command]
pub async fn bepinex_local_readme(app: AppHandle, game: GameId, id: String, key: String, kind: String) -> Res<Option<String>> {
    blocking(move || {
        let st = st(&app, &game)?;
        let dir = profile_dir(st, &id)?;
        let folders: Vec<PathBuf> = if key.starts_with("local:") {
            let (path, _) = local_files(&dir, &key)?;
            vec![path]
        } else {
            install::owned_dirs(&dir, &key)
        };
        let want = if kind == "changelog" { "changelog.md" } else { "readme.md" };
        for f in folders.iter().filter(|f| f.is_dir()) {
            for e in fs::read_dir(f).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().eq_ignore_ascii_case(want) {
                    let text = fs::read_to_string(e.path()).ctx(|| "Could not read the README".to_string())?;
                    return Ok(Some(markdown::to_html(&text)));
                }
            }
        }
        Ok(None)
    })
    .await
}

#[tauri::command]
pub async fn bepinex_clean_cache(app: AppHandle, game: GameId) -> Res<(usize, u64)> {
    blocking(move || {
        let st = st(&app, &game)?;
        let _ops = st.lock_ops();
        let in_use: Vec<(String, String, String)> = profile::list(&st.data_dir)
            .into_iter()
            .flat_map(|p| p.mods.into_iter().map(|m| (m.source, m.full_name, m.version)))
            .collect();
        Ok(packages::clean(&st.data_dir, &in_use))
    })
    .await
}

/// How a profile starts. `own` and `defaults` stand in for the saved options, to preview edits.
fn launch_plan(st: &BepState, id: &str, vanilla: bool, own: Option<&LaunchOptions>, defaults: Option<&LaunchOptions>, join: bool) -> Res<(LaunchPlan, PathBuf, PathBuf, LaunchMode)> {
    let settings = st.settings().clone();
    let env = game::detect(st.def, &settings);
    let game_dir = PathBuf::from(env.game_dir.clone().ok_or_else(|| format!("{} was not found. Set its folder in Settings.", st.def.name()))?);
    let p = profile::load(&st.data_dir, id)?;
    let dir = profile_dir(st, id)?;
    let mut opts = own.unwrap_or(&p.launch).over(defaults.unwrap_or(&settings.launch));
    if join {
        let join = st.def.join.ok_or_else(|| format!("{} cannot be started straight into a server.", st.def.name()))?;
        let (address, password) = join(&p.server)?;
        opts.connect = Some(address);
        opts.password = password;
    }
    let major = doorstop_major(&dir);
    let doorstop = if vanilla {
        doorstop_args(major, None)
    } else {
        if !loader_present(&dir) {
            return Err("BepInEx is not installed in this profile. Install it on the Mods page first.".into());
        }
        doorstop_args(major, Some(&dir))
    };
    let mode = opts.mode();
    let plan = LaunchPlan::client(st.def, mode, env.steam_root.as_deref().map(Path::new), &game_dir, doorstop, opts.args())?;
    Ok((plan, dir, game_dir, mode))
}

#[tauri::command]
pub async fn bepinex_launch_command(app: AppHandle, game: GameId, id: String, vanilla: bool, own: Option<LaunchOptions>, defaults: Option<LaunchOptions>) -> Res<String> {
    blocking(move || Ok(launch_plan(st(&app, &game)?, &id, vanilla, own.as_ref(), defaults.as_ref(), false)?.0.command_line())).await
}

#[tauri::command]
pub async fn bepinex_get_profile(app: AppHandle, game: GameId, id: String) -> Res<Profile> {
    profile::load(&st(&app, &game)?.data_dir, &id)
}

pub(crate) fn launch(app: &AppHandle, st: &BepState, id: &str, req: &LaunchRequest) -> Res<Launched> {
    // The Mac game is a signed app bundle that refuses BepInEx's injected library, and Steam has
    // no `steam` program in its folder there to start it through.
    if cfg!(target_os = "macos") {
        return Err(format!("Strata can't launch {} on macOS yet. Start it from Steam.", st.def.name()));
    }
    let vanilla = req.vanilla;
    let (plan, dir, game_dir, mode) = launch_plan(st, id, vanilla, None, None, req.join)?;
    // Started directly, another copy of the game elsewhere (a test run) is no obstacle.
    let name = st.def.name();
    if mode == LaunchMode::Steam && process::game_running(st.def) {
        return Err(format!("{name} is already running. Close it first: Steam would only bring it to the front."));
    }
    let steam_up = !process::running(&[if cfg!(windows) { "steam.exe" } else { "steam" }]).is_empty();
    if mode == LaunchMode::Direct && !steam_up {
        return Err(format!("Start Steam first: started directly, {name} needs a running Steam."));
    }
    let mut warnings = Vec::new();
    if !vanilla {
        let synced = sync_linked(st, id)?;
        if !synced.is_empty() {
            warnings.push(format!("Copied in the latest build of {}.", synced.join(", ")));
        }
        let _ops = st.lock_ops();
        deploy::deploy(&st.data_dir, &dir, &game_dir, true, req.replace_foreign)?;
        if deploy::game_has_own_bepinex(&game_dir) {
            warnings.push(format!("The game folder has a BepInEx install of its own. It is not used when launching from here, but starting {name} from Steam loads it."));
        }
    }
    let through_steam = (mode == LaunchMode::Steam).then(|| Watch::started(st.def.exe));
    let child = plan.command().spawn().map_err(|e| format!("Could not start {}: {e}", plan.program.display()))?;
    trouble::after_exit(app, st.def.game.id, id, through_steam.unwrap_or(Watch::Pid(child.id())));
    let mut p = profile::load(&st.data_dir, id)?;
    p.header.last_launched = Some(now());
    profile::save(&st.data_dir, &mut p)?;
    Ok(Launched { warnings })
}

#[tauri::command]
pub async fn bepinex_restore_vanilla(app: AppHandle, game: GameId) -> Res<Vec<String>> {
    blocking(move || {
        let st = st(&app, &game)?;
        if process::game_running(st.def) || process::server_running(st.def) {
            return Err(format!("Close {} first.", if st.def.server.is_some() { format!("{} and its server", st.def.name()) } else { st.def.name().to_string() }));
        }
        deploy::restore(&st.data_dir)
    })
    .await
}

fn bepinex_cfg(dir: &Path) -> PathBuf {
    dir.join("BepInEx").join("config").join("BepInEx.cfg")
}

/// Whether BepInEx opens its console window with this profile (None: BepInEx has not written
/// its settings yet).
#[tauri::command]
pub async fn bepinex_console(app: AppHandle, game: GameId, id: String) -> Res<Option<bool>> {
    let dir = profile_dir(st(&app, &game)?, &id)?;
    let Ok(text) = fs::read_to_string(bepinex_cfg(&dir)) else { return Ok(None) };
    Ok(ini::get(Dialect::Cfg, &text, "Logging.Console", "Enabled").map(|v| v.eq_ignore_ascii_case("true")))
}

#[tauri::command]
pub async fn bepinex_set_console(app: AppHandle, game: GameId, id: String, on: bool) -> Res<()> {
    let dir = profile_dir(st(&app, &game)?, &id)?;
    let path = bepinex_cfg(&dir);
    let text = fs::read_to_string(&path).ctx(|| "BepInEx has not written its settings yet; start the game once first".to_string())?;
    let new = ini::set(Dialect::Cfg, &text, &[("Logging.Console".into(), "Enabled".into(), on.to_string())]);
    crate::util::write_atomic(&path, new.as_bytes())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFolder {
    folder: String,
    packages: Vec<local::LocalPackage>,
    error: Option<String>,
}

#[tauri::command]
pub async fn bepinex_local_packages(app: AppHandle, game: GameId) -> Res<Vec<LocalFolder>> {
    blocking(move || {
        let folders = st(&app, &game)?.settings().local_folders.clone();
        Ok(folders
            .into_iter()
            .map(|f| {
                let path = PathBuf::from(&f);
                if !path.is_dir() {
                    return LocalFolder { folder: f, packages: vec![], error: Some("This folder does not exist.".into()) };
                }
                LocalFolder { packages: local::find_packages(&path), folder: f, error: None }
            })
            .collect())
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRequest {
    path: String,
    kind: LocalKind,
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    dlls: Vec<String>,
}

/// Copies a linked package into the profile, replacing any earlier copy.
fn install_linked(st: &BepState, dir: &Path, p: &mut Profile, req: &LocalRequest, enabled: bool) -> Res<()> {
    let name = local::folder_name(&req.name);
    if let Some(i) = p.mods.iter().position(|m| m.full_name.eq_ignore_ascii_case(&name)) {
        install::uninstall(dir, &p.mods[i])?;
        p.mods.remove(i);
    }
    let src = PathBuf::from(&req.path);
    match req.kind {
        LocalKind::Dlls => local::install_dlls(&src, &req.dlls, dir, &name)?,
        LocalKind::Folder | LocalKind::Zip => {
            let (staged, tmp) = local::stage(&st.data_dir, &src)?;
            let r = local::install_package(&staged, dir, &name);
            if let Some(t) = tmp {
                let _ = fs::remove_dir_all(t);
            }
            r?;
        }
    }
    let mut m = InstalledMod {
        full_name: name,
        version: req.version.clone().unwrap_or_else(|| "local".into()),
        source: "local".into(),
        enabled: true,
        installed_at: now(),
        linked_path: Some(req.path.clone()),
        linked_files: if req.kind == LocalKind::Dlls { req.dlls.clone() } else { vec![] },
        ..Default::default()
    };
    m.linked_stamp = local::stamp(&m);
    if !enabled {
        install::set_enabled(dir, &m, false)?;
        m.enabled = false;
    }
    p.mods.push(m);
    Ok(())
}

#[tauri::command]
pub async fn bepinex_link_local(app: AppHandle, game: GameId, id: String, req: LocalRequest) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app, &game)?;
        let _ops = st.lock_ops();
        let dir = profile_dir(st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        install_linked(st, &dir, &mut p, &req, true)?;
        profile::save(&st.data_dir, &mut p)?;
        Ok(InstallResult { scan: scan_profile(st, &p)?, errors: vec![] })
    })
    .await
}

/// Copies in linked mods whose source changed since. Returns their names.
fn sync_linked(st: &BepState, id: &str) -> Res<Vec<String>> {
    let dir = profile_dir(st, id)?;
    let mut p = profile::load(&st.data_dir, id)?;
    let stale: Vec<InstalledMod> = p.mods.iter().filter(|m| m.linked_path.is_some() && local::stamp(m).is_some_and(|s| Some(s) != m.linked_stamp)).cloned().collect();
    if stale.is_empty() || process::profile_in_use(&dir) {
        return Ok(vec![]);
    }
    let _ops = st.lock_ops();
    let mut done = Vec::new();
    for m in stale {
        let path = PathBuf::from(m.linked_path.clone().unwrap_or_default());
        let kind = if !m.linked_files.is_empty() {
            LocalKind::Dlls
        } else if path.is_dir() {
            LocalKind::Folder
        } else {
            LocalKind::Zip
        };
        let version = match kind {
            LocalKind::Folder => scan::read_manifest(&path.join("manifest.json")).map(|x| x.version_number).filter(|v| !v.is_empty()),
            _ => None,
        };
        let req = LocalRequest { path: path.display().to_string(), kind, name: m.full_name.clone(), version: version.or(Some(m.version.clone())), dlls: m.linked_files.clone() };
        install_linked(st, &dir, &mut p, &req, m.enabled)?;
        done.push(m.full_name);
    }
    profile::save(&st.data_dir, &mut p)?;
    Ok(done)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Synced {
    synced: Vec<String>,
    scan: Scan,
}

#[tauri::command]
pub async fn bepinex_sync_linked(app: AppHandle, game: GameId, id: String) -> Res<Synced> {
    blocking(move || {
        let st = st(&app, &game)?;
        let synced = sync_linked(st, &id)?;
        let p = profile::load(&st.data_dir, &id)?;
        Ok(Synced { synced, scan: scan_profile(st, &p)? })
    })
    .await
}

#[tauri::command]
pub async fn bepinex_inspect_file(app: AppHandle, game: GameId, path: String) -> Res<local::Inspection> {
    blocking(move || {
        let st = st(&app, &game)?;
        let src = PathBuf::from(&path);
        let (staged, tmp) = local::stage(&st.data_dir, &src)?;
        let i = local::inspect(&staged, &src);
        if let Some(t) = tmp {
            let _ = fs::remove_dir_all(t);
        }
        Ok(i)
    })
    .await
}

/// Installs an archive or folder once, as a local mod.
#[tauri::command]
pub async fn bepinex_install_file(app: AppHandle, game: GameId, id: String, path: String) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app, &game)?;
        let _ops = st.lock_ops();
        let dir = profile_dir(st, &id)?;
        process::ensure_profile_free(&dir)?;
        let src = PathBuf::from(&path);
        let (staged, tmp) = local::stage(&st.data_dir, &src)?;
        let info = local::inspect(&staged, &src);
        let mut p = profile::load(&st.data_dir, &id)?;
        let result = (|| -> Res<()> {
            if let Some(i) = p.mods.iter().position(|m| m.full_name.eq_ignore_ascii_case(&info.name)) {
                install::uninstall(&dir, &p.mods[i])?;
                p.mods.remove(i);
            }
            let files = local::install_package(&staged, &dir, &info.name)?;
            p.mods.push(InstalledMod {
                full_name: info.name.clone(),
                version: info.version.clone().unwrap_or_else(|| "local".into()),
                source: "local".into(),
                enabled: true,
                installed_at: now(),
                files,
                ..Default::default()
            });
            Ok(())
        })();
        if let Some(t) = tmp {
            let _ = fs::remove_dir_all(t);
        }
        result?;
        profile::save(&st.data_dir, &mut p)?;
        Ok(InstallResult { scan: scan_profile(st, &p)?, errors: vec![] })
    })
    .await
}

/// Takes an unmanaged folder named like a source package under the app's care, so it updates.
#[tauri::command]
pub async fn bepinex_adopt(app: AppHandle, game: GameId, id: String, key: String) -> Res<Scan> {
    blocking(move || {
        let st = st(&app, &game)?;
        let _ops = st.lock_ops();
        let dir = profile_dir(st, &id)?;
        let (path, _) = local_files(&dir, &key)?;
        if !path.is_dir() {
            return Err("Only a mod folder can be taken over.".into());
        }
        let entry = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (source, full_name) = st
            .indexes()
            .iter()
            .find_map(|i| i.get(&entry).map(|p| (i.source.id.clone(), i.full_name(p).to_string())))
            .ok_or("No source has a package of this folder's name.")?;
        let version = scan::read_manifest(&path.join("manifest.json")).map(|m| m.version_number).filter(|v| !v.is_empty()).unwrap_or_else(|| "0.0.0".into());
        let mut p = profile::load(&st.data_dir, &id)?;
        if p.get(&full_name).is_some() {
            return Err("This profile already has that package.".into());
        }
        if entry != full_name {
            fs::rename(&path, path.with_file_name(&full_name)).ctx(|| "Could not rename the folder".to_string())?;
        }
        p.mods.push(InstalledMod { full_name, version, source, enabled: true, installed_at: now(), ..Default::default() });
        profile::save(&st.data_dir, &mut p)?;
        scan_profile(st, &p)
    })
    .await
}

#[tauri::command]
pub async fn bepinex_test_source(base: String, community: String) -> Res<FoundListing> {
    blocking(move || sources::find_listing(&base, community.trim())).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingSource {
    id: String,
    name: String,
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLinkInfo {
    #[serde(flatten)]
    link: SourceLink,
    existing: Option<ExistingSource>,
    /// The server's listing; only looked for when no source serves it yet.
    found: Option<FoundListing>,
}

/// Reads a strata://add-source link and checks the server it names, unless a source already
/// serves that listing.
#[tauri::command]
pub async fn bepinex_source_link_info(app: AppHandle, game: GameId, link: String) -> Res<SourceLinkInfo> {
    blocking(move || {
        let link = sources::parse_source_link(&link)?;
        let existing = st(&app, &game)?
            .all_sources()
            .into_iter()
            .find(|(c, _)| link.is_listing(&c.listing_url))
            .map(|(c, enabled)| ExistingSource { id: c.id, name: c.name, enabled });
        let found = match existing {
            Some(_) => None,
            None => Some(sources::find_listing(&link.url, &link.community)?),
        };
        Ok(SourceLinkInfo { link, existing, found })
    })
    .await
}

#[tauri::command]
pub async fn bepinex_other_profiles(app: AppHandle, game: GameId) -> Res<Vec<OtherProfile>> {
    blocking(move || Ok(import::other_profiles(st(&app, &game)?.def))).await
}

/// Loads the enabled sources' indexes that are not in memory yet (from disk, else from the
/// network), so an import can tell source packages from local mods even when the game's pages
/// were never opened.
pub(crate) fn ensure_indexes(st: &BepState) {
    for src in st.sources() {
        if st.index(&src.id).is_some() {
            continue;
        }
        if let Some(i) = index::load_cached(&st.data_dir, &src).or_else(|| index::refresh(&st.data_dir, &src, false).ok().flatten()) {
            st.set_index(i);
        }
    }
}

/// Gale and r2modman profiles that have not been imported yet.
pub fn import_candidates(st: &BepState) -> Vec<OtherProfile> {
    let done: Vec<String> = profile::list(&st.data_dir).into_iter().filter_map(|p| p.header.imported_from).map(|p| p.to_lowercase()).collect();
    import::other_profiles(st.def).into_iter().filter(|o| !done.contains(&o.path.to_lowercase())).collect()
}

/// Imports other managers' profiles one after another. When the only profile so far is the
/// app's own first one, never used, it makes way for the imports.
pub fn import_many(st: &BepState, items: &[ImportItem], progress: &dyn Fn(usize, &str)) -> ImportReport {
    ensure_indexes(st);
    let before = profile::list(&st.data_dir);
    let mut report = ImportReport::default();
    for (i, item) in items.iter().enumerate() {
        progress(i, &item.name);
        let _ops = st.lock_ops();
        let name = import::free_name(&st.data_dir, &item.name, &item.manager);
        match import::import_folder(&st.data_dir, Path::new(&item.path), &name, &st.indexes()) {
            Ok(p) => report.imported.push(ImportedProfile { managed: p.mods.len(), id: p.header.id, name: p.header.name }),
            Err(e) => report.failed.push((name, e)),
        }
    }
    let Some(first) = report.imported.first() else { return report };
    let mut s = st.settings().clone();
    if let [starter] = before.as_slice() {
        if import::is_untouched_starter(&st.data_dir, starter) && profile::delete(&st.data_dir, &starter.header.id).is_ok() {
            report.replaced_starter = true;
            if s.active_profile.as_deref() == Some(starter.header.id.as_str()) {
                s.active_profile = None;
            }
        }
    }
    if s.active_profile.is_none() {
        s.active_profile = Some(first.id.clone());
        let _ = st.save_settings(s);
    }
    report
}

#[tauri::command]
pub async fn bepinex_import_folder(app: AppHandle, game: GameId, path: String, name: String) -> Res<ProfileView> {
    blocking(move || {
        let st = st(&app, &game)?;
        ensure_indexes(st);
        let p = {
            let _ops = st.lock_ops();
            import::import_folder(&st.data_dir, Path::new(&path), &name, &st.indexes())?
        };
        view(st, p)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    view: ProfileView,
    /// Mods the profile lists that no source has, or that failed to install.
    problems: Vec<String>,
    configs: usize,
}

/// A new profile from an `.r2z`: the mods it lists at their versions (and what they need),
/// turned off where they were off, with its config files.
fn import_r2z(app: &AppHandle, st: &BepState, bytes: &[u8], name: &str) -> Res<Imported> {
    let r2z = import::read_r2z(bytes)?;
    let name = if name.trim().is_empty() { r2z.r2x.profile_name.clone() } else { name.to_string() };
    let p = profile::create(&st.data_dir, &name)?;
    let dir = profile_dir(st, &p.header.id)?;
    let indexes = st.indexes();
    let requests: Vec<Request> = r2z
        .r2x
        .mods
        .iter()
        .map(|m| {
            let source = indexes.iter().find(|i| i.get(&m.name).is_some()).map(|i| i.source.id.clone()).unwrap_or_else(|| crate::sources::THUNDERSTORE.into());
            Request { source, full_name: m.name.clone(), version: Some(m.version.text()) }
        })
        .collect();
    let plan = resolve::plan(&indexes, &HashMap::new(), install::loader(false), &requests);
    let mut problems: Vec<String> = plan.missing.iter().map(|m| format!("{m}: not in any source")).collect();
    let mut items = plan.items;
    if !items.iter().any(|i| is_loader(&i.full_name)) {
        items.insert(0, loader_item(st)?);
    }
    let emit = emitter(app);
    problems.extend(install_into(st, &p.header.id, &items, &emit)?);
    emit("", "done", 0, None);
    let mut p = profile::load(&st.data_dir, &p.header.id)?;
    for m in r2z.r2x.mods.iter().filter(|m| !m.enabled) {
        if let Some(i) = p.mods.iter_mut().find(|x| x.full_name.eq_ignore_ascii_case(&m.name)) {
            if !is_loader(&i.full_name) {
                install::set_enabled(&dir, i, false)?;
                i.enabled = false;
            }
        }
    }
    profile::save(&st.data_dir, &mut p)?;
    let configs = import::write_configs(&dir, &r2z.files)?;
    Ok(Imported { view: view(st, p)?, problems, configs })
}

#[tauri::command]
pub async fn bepinex_import_r2z(app: AppHandle, game: GameId, path: String, name: String) -> Res<Imported> {
    blocking(move || {
        let bytes = fs::read(&path).ctx(|| format!("Could not read {path}"))?;
        import_r2z(&app, st(&app, &game)?, &bytes, &name)
    })
    .await
}

#[tauri::command]
pub async fn bepinex_import_code(app: AppHandle, game: GameId, code: String, name: String) -> Res<Imported> {
    blocking(move || {
        let bases: Vec<String> = st(&app, &game)?.sources().into_iter().map(|s| s.api_base).collect();
        let bytes = import::fetch_code(&code, &bases)?;
        import_r2z(&app, st(&app, &game)?, &bytes, &name)
    })
    .await
}

#[tauri::command]
pub async fn bepinex_export_r2z(app: AppHandle, game: GameId, id: String, path: String) -> Res<usize> {
    blocking(move || {
        let st = st(&app, &game)?;
        let p = profile::load(&st.data_dir, &id)?;
        import::write_r2z(&p, &profile_dir(st, &id)?, Path::new(&path))
    })
    .await
}

/// How the server starts with a profile's BepInEx, and the log it writes.
fn server_def(st: &BepState) -> Res<&'static super::ServerDef> {
    st.def.server.as_ref().ok_or_else(|| format!("{} has no dedicated server.", st.def.name()))
}

pub(crate) fn server_plan(st: &BepState, id: &str, server_dir: &Path) -> Res<(LaunchPlan, PathBuf)> {
    let sd = server_def(st)?;
    let p = profile::load(&st.data_dir, id)?;
    let dir = profile_dir(st, id)?;
    let (server_args, log) = (sd.args)(&p.server, &dir)?;
    if !loader_present(&dir) {
        return Err("BepInEx is not installed in this profile. Install it on the Mods page first.".into());
    }
    let mut args = doorstop_args(doorstop_major(&dir), Some(&dir));
    args.extend(server_args);
    let plan = LaunchPlan {
        program: server_dir.join(sd.exe),
        args,
        cwd: server_dir.to_path_buf(),
        env: vec![("SteamAppId".into(), st.def.app_id.to_string())],
    };
    Ok((plan, log))
}

/// Copies in rebuilt linked mods and puts the profile's Doorstop files in the server folder.
pub(crate) fn server_prepare(st: &BepState, id: &str, server_dir: &Path, replace_foreign: bool) -> Res<()> {
    sync_linked(st, id)?;
    let _ops = st.lock_ops();
    deploy::deploy(&st.data_dir, &profile_dir(st, id)?, server_dir, false, replace_foreign)
}

pub(crate) fn server_options(st: &BepState, id: &str) -> Res<serde_json::Value> {
    (server_def(st)?.options)(&profile::load(&st.data_dir, id)?.server)
}

pub(crate) fn set_server_options(st: &BepState, id: &str, options: serde_json::Value) -> Res<()> {
    let options = (server_def(st)?.options)(&options)?;
    let mut p = profile::load(&st.data_dir, id)?;
    p.server = options;
    profile::save(&st.data_dir, &mut p)
}

/// What an nxm:// link points at, to show before installing it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    link: nexus::NxmLink,
    mod_name: String,
    file_name: String,
    version: String,
}

#[tauri::command]
pub async fn bepinex_nexus_link_info(app: AppHandle, game: GameId, link: String) -> Res<LinkInfo> {
    blocking(move || {
        let st = st(&app, &game)?;
        let ng = nexus_on(&app, st)?;
        let l = nexus::parse_nxm(&link)?;
        if l.game != ng.domain {
            return Err(format!("That link is for {}, not {}.", l.game, st.def.name()));
        }
        let d = nexus::details(ng.domain, ng.id, l.mod_id)?;
        let file = d.files.iter().find(|f| f.file_id == l.file_id);
        Ok(LinkInfo {
            file_name: file.map(|f| f.name.clone()).unwrap_or_else(|| format!("file {}", l.file_id)),
            version: file.map(|f| f.version.clone()).unwrap_or_default(),
            mod_name: d.info.name,
            link: l,
        })
    })
    .await
}

/// A Nexus file in the package cache, with what to call it in a profile.
pub(crate) struct NexusFile {
    cached: PathBuf,
    name: String,
    version: String,
    display_name: String,
    mod_id: u64,
    file_id: u64,
}

fn nexus_game(st: &BepState) -> Res<NexusGame> {
    st.def.game.nexus().ok_or_else(|| format!("{} has no mods on Nexus Mods.", st.def.name()))
}

/// The game on Nexus Mods, unless the user turned Nexus Mods off for it.
fn nexus_on(app: &AppHandle, st: &BepState) -> Res<NexusGame> {
    source_on(app, app.state::<Games>().inner().get(st.def.game.id)?, NEXUS)?;
    nexus_game(st)
}

pub(crate) fn nexus_source(st: &BepState) -> Res<NexusSource> {
    let ng = nexus_game(st)?;
    Ok(NexusSource::new(ng.domain, ng.id, nexus::load_key(&st.root_dir)))
}

/// Downloads a Nexus file from `url`, which the API or an nxm:// link gave.
pub(crate) fn nexus_fetch(st: &BepState, mod_id: u64, file_id: u64, url: &str, progress: ProgressFn) -> Res<NexusFile> {
    let ng = nexus_game(st)?;
    let d = nexus::details(ng.domain, ng.id, mod_id)?;
    let label = format!("Nexus-{}", d.info.name);
    let cached = packages::fetch(&st.data_dir, NEXUS, &mod_id.to_string(), &file_id.to_string(), url, |done, total| progress(&label, "download", done, total))?;
    Ok(nexus_file(d, mod_id, file_id, cached))
}

fn nexus_file(d: nexus::NexusDetails, mod_id: u64, file_id: u64, cached: PathBuf) -> NexusFile {
    let file = d.files.iter().find(|f| f.file_id == file_id).cloned();
    let original = file.as_ref().map(|f| PathBuf::from(&f.uri)).unwrap_or_default();
    let info = local::inspect(&cached, &original);
    let name = if info.thunderstore { info.name } else { local::folder_name(&d.info.name) };
    let version = file.as_ref().map(|f| f.version.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.info.version.clone());
    NexusFile { cached, name, version, display_name: d.info.name, mod_id, file_id }
}

/// Installs a Nexus file the user downloaded on the site.
pub(crate) fn install_downloaded(st: &BepState, id: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
    let bad = || format!("Strata cannot install {} from a downloaded file.", fetch.id);
    let (true, Ok(mod_id), Some(Ok(file_id))) = (fetch.source == NEXUS, fetch.id.parse::<u64>(), fetch.version.as_deref().map(str::parse::<u64>)) else { return Err(bad()) };
    let cached = packages::dir(&st.data_dir, NEXUS, &mod_id.to_string(), &file_id.to_string());
    if !packages::is_cached(&cached) {
        packages::unpack_into(path, &cached)?;
    }
    let ng = nexus_game(st)?;
    let fetched = nexus_file(nexus::details(ng.domain, ng.id, mod_id)?, mod_id, file_id, cached);
    let _ops = st.lock_ops();
    let dir = profile_dir(st, id)?;
    process::ensure_profile_free(&dir)?;
    let mut p = profile::load(&st.data_dir, id)?;
    nexus_install_into(&dir, &mut p, fetched)?;
    profile::save(&st.data_dir, &mut p)?;
    Ok(InstallResult { scan: scan_profile(st, &p)?, errors: vec![] })
}

/// Installs a downloaded Nexus file, replacing any other file of the same mod and keeping it
/// on or off. The caller holds `lock_ops` and saves the profile.
pub(crate) fn nexus_install_into(dir: &Path, p: &mut Profile, f: NexusFile) -> Res<()> {
    let mut enabled = true;
    if let Some(i) = p.mods.iter().position(|m| m.nexus.as_ref().is_some_and(|n| n.mod_id == f.mod_id) || m.full_name.eq_ignore_ascii_case(&f.name)) {
        enabled = p.mods[i].enabled;
        install::uninstall(dir, &p.mods[i])?;
        p.mods.remove(i);
    }
    let files = local::install_package(&f.cached, dir, &f.name)?;
    let m = InstalledMod {
        full_name: f.name,
        version: f.version,
        source: "nexus".into(),
        enabled: true,
        installed_at: now(),
        display_name: Some(f.display_name),
        nexus: Some(super::profile::NexusRef { mod_id: f.mod_id, file_id: f.file_id }),
        files,
        ..Default::default()
    };
    if !enabled {
        install::set_enabled(dir, &m, false)?;
    }
    p.mods.push(InstalledMod { enabled, ..m });
    Ok(())
}

pub(crate) fn nexus_key(st: &BepState) -> Res<String> {
    nexus::load_key(&st.root_dir).ok_or_else(|| "Add your Nexus Mods API key in Settings first: Nexus Mods needs it for every download.".into())
}

#[tauri::command]
pub async fn bepinex_nexus_install(app: AppHandle, game: GameId, id: String, mod_id: u64, file_id: u64, link: Option<String>) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app, &game)?;
        let ng = nexus_on(&app, st)?;
        let url = match link.as_deref().map(nexus::parse_nxm).transpose()? {
            Some(l) => nexus::download_url(&nexus_key(st)?, ng.domain, mod_id, file_id, Some(&l))?,
            None => match nexus_source(st)?.acquire(&ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string())))? {
                Acquire::Download { url } => url,
                _ => return Err("Nexus Mods only lets Premium members download through the app.".into()),
            },
        };
        let emit = emitter(&app);
        let fetched = nexus_fetch(st, mod_id, file_id, &url, &emit)?;
        emit("", "done", 0, None);
        let _ops = st.lock_ops();
        let dir = profile_dir(st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        nexus_install_into(&dir, &mut p, fetched)?;
        profile::save(&st.data_dir, &mut p)?;
        Ok(InstallResult { scan: scan_profile(st, &p)?, errors: vec![] })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importing_replaces_the_unused_first_profile_and_keeps_names_apart() {
        let root = std::env::temp_dir().join(format!("strata-import-many-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let st = &BepState::new(&crate::games::valheim::BEP, &root);
        let mut s = st.settings().clone();
        s.disabled_sources = vec!["thunderstore".into(), "hexium".into()];
        let starter = profile::create(&st.data_dir, "Default").unwrap();
        s.active_profile = Some(starter.header.id.clone());
        st.save_settings(s).unwrap();
        for manager in ["gale", "r2"] {
            let dll = root.join(manager).join("Modtest").join("BepInEx").join("plugins").join("X").join("X.dll");
            fs::create_dir_all(dll.parent().unwrap()).unwrap();
            fs::write(dll, "x").unwrap();
        }
        let item = |m: &str, manager: &str| ImportItem { game: "valheim".into(), path: root.join(m).join("Modtest").display().to_string(), name: "Modtest".into(), manager: manager.into() };
        let seen = std::sync::Mutex::new(Vec::new());
        let report = import_many(st, &[item("gale", "Gale"), item("r2", "r2modman")], &|i, n| seen.lock().unwrap().push(format!("{i} {n}")));
        assert_eq!(*seen.lock().unwrap(), ["0 Modtest", "1 Modtest"]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.replaced_starter);
        let names: Vec<String> = profile::list(&st.data_dir).into_iter().map(|p| p.header.name).collect();
        assert_eq!(names, ["Modtest", "Modtest (r2modman)"]);
        assert_eq!(st.settings().active_profile.as_deref(), Some(report.imported[0].id.as_str()));
        fs::remove_dir_all(&root).unwrap();
    }
}
