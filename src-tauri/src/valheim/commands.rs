//! Valheim commands the UI calls. File and network work runs off the UI thread.

use super::game::{self, doorstop_args, doorstop_major, preloader, LaunchMode, LaunchOptions, LaunchPlan, VEnv};
use super::install::{self, is_loader, loader_present, LOADER};
use super::profile::{self, InstalledMod, VProfile, VProfileSummary};
use super::scan::{self, Issue, IssueKind, Scan, Severity};
use super::server::ServerOptions;
use super::settings::VSettings;
use super::local::{self, LocalKind};
use super::import;
use super::{cfg, deploy, packages, process, SourceStatus, ValheimState};
use crate::sources::{self, index, markdown, nexus, FoundListing, SourceLink};
use crate::sources::resolve::{self, Plan, PlanItem, Reason, Request};
use crate::sources::search::{self, Details, Have, Page, Query};
use crate::util::{now, Ctx, Res};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

pub(super) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

pub(super) fn st(app: &AppHandle) -> State<'_, ValheimState> {
    app.state::<ValheimState>()
}

pub(super) fn profile_dir(st: &ValheimState, id: &str) -> Res<PathBuf> {
    profile::path(&st.data_dir, id)
}

pub fn haves(p: &VProfile) -> HashMap<String, Have> {
    p.mods.iter().map(|m| (m.full_name.to_ascii_lowercase(), Have { version: m.version.clone(), source: m.source.clone() })).collect()
}

fn summaries(st: &ValheimState) -> Vec<VProfileSummary> {
    profile::list(&st.data_dir).iter().map(VProfile::summary).collect()
}

/// The scan plus what the indexes know: newer versions and deprecated packages.
pub fn scan_profile(st: &ValheimState, p: &VProfile) -> Res<Scan> {
    let dir = profile_dir(st, &p.id)?;
    let mut s = scan::scan(&dir, p);
    let indexes = st.indexes();
    for m in s.mods.iter_mut().filter(|m| m.managed) {
        let Some(pkg) = indexes.iter().find(|i| i.source.id == m.source).and_then(|i| i.get(&m.full_name)) else { continue };
        m.deprecated = pkg.deprecated;
        let latest = &pkg.versions[0];
        if m.version.as_deref().is_some_and(|v| latest.key > index::version_key(v)) {
            m.latest = Some(latest.number.to_string());
            s.issues.push(Issue {
                severity: Severity::Info,
                key: Some(m.key.clone()),
                message: format!("{} {} is out.", m.name, latest.number),
                kind: IssueKind::UpdateAvailable { latest: latest.number.to_string() },
            });
        }
        if pkg.deprecated {
            s.issues.push(Issue {
                severity: Severity::Warning,
                key: Some(m.key.clone()),
                message: format!("{} is marked deprecated by its author.", m.name),
                kind: IssueKind::Deprecated,
            });
        }
    }
    if s.loader.managed {
        if let Some(v) = p.get(LOADER).map(|m| m.version.clone()) {
            let newer = indexes.iter().find_map(|i| i.get(LOADER)).map(|pkg| &pkg.versions[0]).filter(|l| l.key > index::version_key(&v));
            if let Some(l) = newer {
                s.issues.push(Issue {
                    severity: Severity::Info,
                    key: Some(LOADER.into()),
                    message: format!("BepInEx {} is out.", l.number),
                    kind: IssueKind::UpdateAvailable { latest: l.number.to_string() },
                });
            }
        }
    }
    Ok(s)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VInit {
    env: VEnv,
    settings: VSettings,
    profiles: Vec<VProfileSummary>,
    profile: VProfile,
    scan: Scan,
    sources: Vec<SourceStatus>,
    data_dir: String,
}

fn allow_assets(app: &AppHandle, st: &ValheimState) {
    let scope = app.asset_protocol_scope();
    let _ = scope.allow_directory(&st.data_dir, true);
    for f in &st.settings().local_folders {
        let _ = scope.allow_directory(f, true);
    }
}

#[tauri::command]
pub async fn vh_init(app: AppHandle) -> Res<VInit> {
    let a = app.clone();
    let init = blocking(move || {
        let st = st(&a);
        allow_assets(&a, &st);
        let env = game::detect(&st.settings());
        let all = {
            let _ops = st.lock_ops();
            let mut all = profile::list(&st.data_dir);
            if all.is_empty() {
                all.push(profile::create(&st.data_dir, "Default")?);
            }
            all
        };
        let mut s = st.settings().clone();
        let active = s.active_profile.clone().filter(|id| all.iter().any(|p| &p.id == id)).unwrap_or_else(|| all[0].id.clone());
        if s.active_profile.as_deref() != Some(&active) {
            s.active_profile = Some(active.clone());
            st.save_settings(s.clone())?;
        }
        let profile = profile::load(&st.data_dir, &active)?;
        let scan = scan_profile(&st, &profile)?;
        Ok(VInit {
            env,
            settings: s,
            profiles: all.iter().map(VProfile::summary).collect(),
            profile,
            scan,
            sources: st.statuses(),
            data_dir: st.data_dir.display().to_string(),
        })
    })
    .await?;
    load_indexes(app, false);
    Ok(init)
}

fn emit_sources(app: &AppHandle) {
    let _ = app.emit("vh-sources", st(app).statuses());
}

/// Loads cached indexes and refreshes the stale ones (all of them with `force`), in the
/// background; `vh-sources` events report progress.
fn load_indexes(app: AppHandle, force: bool) {
    std::thread::spawn(move || {
        let st = st(&app);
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
            emit_sources(&app);
            let mut have = st.index(&src.id);
            if have.is_none() {
                if let Some(i) = index::load_cached(&st.data_dir, src) {
                    st.set_index(i);
                    have = st.index(&src.id);
                    emit_sources(&app);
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
            emit_sources(&app);
        });
    });
}

#[tauri::command]
pub async fn vh_refresh_sources(app: AppHandle, force: bool) -> Res<Vec<SourceStatus>> {
    load_indexes(app.clone(), force);
    Ok(st(&app).statuses())
}

#[tauri::command]
pub async fn vh_save_settings(app: AppHandle, settings: VSettings) -> Res<VEnv> {
    let a = app.clone();
    let env = blocking(move || {
        let st = st(&a);
        let sources_changed = {
            let old = st.settings();
            old.sources != settings.sources || old.disabled_sources != settings.disabled_sources
        };
        st.save_settings(settings)?;
        allow_assets(&a, &st);
        if sources_changed {
            st.prune_indexes();
        }
        let env = game::detect(&st.settings());
        Ok((env, sources_changed))
    })
    .await?;
    if env.1 {
        load_indexes(app, false);
    }
    Ok(env.0)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    profile: VProfile,
    profiles: Vec<VProfileSummary>,
    scan: Scan,
}

pub(super) fn view(st: &ValheimState, p: VProfile) -> Res<ProfileView> {
    Ok(ProfileView { scan: scan_profile(st, &p)?, profiles: summaries(st), profile: p })
}

/// The newest BepInExPack: from a loaded index, or else asked of Thunderstore directly so a
/// new profile works before the index has loaded.
pub fn loader_item(st: &ValheimState) -> Res<PlanItem> {
    for idx in st.indexes() {
        if let Some(p) = idx.get(LOADER) {
            let v = &p.versions[0];
            return Ok(PlanItem {
                full_name: LOADER.into(),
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
    let p: Pkg = crate::net::get_json("https://thunderstore.io/api/experimental/package/denikson/BepInExPack_Valheim/")?;
    Ok(PlanItem {
        full_name: LOADER.into(),
        version: p.latest.version_number,
        source: crate::sources::THUNDERSTORE.into(),
        url: p.latest.download_url,
        size: 0,
        reason: Reason::Dependency,
        replaces: None,
    })
}

#[tauri::command]
pub async fn vh_create_profile(app: AppHandle, name: String, from: Option<String>) -> Res<ProfileView> {
    blocking(move || {
        let st = st(&app);
        let p = match from {
            Some(f) => profile::duplicate(&st.data_dir, &f, &name)?,
            None => {
                let p = profile::create(&st.data_dir, &name)?;
                let item = loader_item(&st)?;
                install_items(&app, &p.id, vec![item])?;
                profile::load(&st.data_dir, &p.id)?
            }
        };
        view(&st, p)
    })
    .await
}

#[tauri::command]
pub async fn vh_rename_profile(app: AppHandle, id: String, name: String) -> Res<ProfileView> {
    blocking(move || {
        let st = st(&app);
        let p = profile::rename(&st.data_dir, &id, &name)?;
        view(&st, p)
    })
    .await
}

#[tauri::command]
pub async fn vh_delete_profile(app: AppHandle, id: String) -> Res<Vec<VProfileSummary>> {
    blocking(move || {
        let st = st(&app);
        if profile::list(&st.data_dir).len() <= 1 {
            return Err("The last profile cannot be deleted.".into());
        }
        let _ops = st.lock_ops();
        process::ensure_profile_free(&profile_dir(&st, &id)?)?;
        profile::delete(&st.data_dir, &id)?;
        Ok(summaries(&st))
    })
    .await
}

#[tauri::command]
pub async fn vh_switch_profile(app: AppHandle, id: String) -> Res<ProfileView> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let mut s = st.settings().clone();
        s.active_profile = Some(id);
        st.save_settings(s)?;
        view(&st, p)
    })
    .await
}

#[tauri::command]
pub async fn vh_update_profile(app: AppHandle, id: String, launch: LaunchOptions, server: ServerOptions, notes: String) -> Res<VProfile> {
    blocking(move || {
        let st = st(&app);
        let mut p = profile::load(&st.data_dir, &id)?;
        p.launch = launch;
        p.server = server;
        p.notes = notes;
        profile::save(&st.data_dir, &mut p)?;
        Ok(p)
    })
    .await
}

#[tauri::command]
pub async fn vh_open_profile_folder(app: AppHandle, id: String) -> Res<()> {
    let dir = profile_dir(&st(&app), &id)?;
    app.opener().open_path(dir.display().to_string(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn vh_scan(app: AppHandle, id: String) -> Res<Scan> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        scan_profile(&st, &p)
    })
    .await
}

/// The files of an unmanaged entry (`local:<route>/<entry>`).
fn local_files(dir: &Path, key: &str) -> Res<(PathBuf, Vec<PathBuf>)> {
    let rel = key.strip_prefix("local:").ok_or("Not a local mod")?;
    let (route, entry) = rel.split_once('/').ok_or("Not a local mod")?;
    if !["plugins", "patchers"].contains(&route) || entry.contains(['/', '\\']) || entry.starts_with('.') {
        return Err("Not a local mod".into());
    }
    let path = dir.join("BepInEx").join(route).join(entry);
    let files = if path.is_dir() { super::files::walk(&path) } else { vec![path.clone()] };
    Ok((path, files))
}

#[tauri::command]
pub async fn vh_set_enabled(app: AppHandle, id: String, keys: Vec<String>, enabled: bool) -> Res<Scan> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        for key in &keys {
            if key.starts_with("local:") {
                let (_, files) = local_files(&dir, key)?;
                install::set_files_enabled(&files, enabled)?;
            } else if let Some(m) = p.mods.iter_mut().find(|m| m.full_name.eq_ignore_ascii_case(key)) {
                install::set_enabled(&dir, m, enabled)?;
                m.enabled = enabled;
            }
        }
        profile::save(&st.data_dir, &mut p)?;
        scan_profile(&st, &p)
    })
    .await
}

#[tauri::command]
pub async fn vh_remove(app: AppHandle, id: String, keys: Vec<String>) -> Res<Scan> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        for key in &keys {
            if key.starts_with("local:") {
                let (path, _) = local_files(&dir, key)?;
                super::files::move_to_trash(&path, &dir.join(".trash"))?;
            } else if let Some(i) = p.mods.iter().position(|m| m.full_name.eq_ignore_ascii_case(key)) {
                if is_loader(&p.mods[i].full_name) {
                    return Err("BepInEx cannot be removed from a profile; use Launch vanilla to play without mods.".into());
                }
                install::uninstall(&dir, &p.mods[i])?;
                p.mods.remove(i);
            }
        }
        profile::save(&st.data_dir, &mut p)?;
        scan_profile(&st, &p)
    })
    .await
}

#[tauri::command]
pub async fn vh_plan(app: AppHandle, id: String, requests: Vec<Request>) -> Res<Plan> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let dir = profile_dir(&st, &id)?;
        Ok(resolve::plan(&st.indexes(), &haves(&p), loader_present(&dir), &requests))
    })
    .await
}

/// Updates for the given mods (all managed ones when `keys` is None), with what they need.
#[tauri::command]
pub async fn vh_plan_updates(app: AppHandle, id: String, keys: Option<Vec<String>>) -> Res<Plan> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let dir = profile_dir(&st, &id)?;
        let indexes = st.indexes();
        let have = haves(&p);
        let requests: Vec<Request> = p
            .mods
            .iter()
            .filter(|m| keys.as_ref().is_none_or(|k| k.iter().any(|k| k.eq_ignore_ascii_case(&m.full_name))))
            .filter(|m| m.linked_path.is_none())
            .filter(|m| search::update_for(&indexes, &m.full_name, &have[&m.full_name.to_ascii_lowercase()]).is_some())
            .map(|m| Request { source: m.source.clone(), full_name: m.full_name.clone(), version: None })
            .collect();
        let mut plan = resolve::plan(&indexes, &have, loader_present(&dir), &requests);
        for it in plan.items.iter_mut().filter(|i| i.reason == Reason::Requested) {
            it.reason = Reason::Update;
        }
        Ok(plan)
    })
    .await
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    full_name: String,
    stage: &'static str,
    done: u64,
    total: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    scan: Scan,
    profile: VProfile,
    /// Packages that failed, with why.
    errors: Vec<String>,
}

/// Reports (package, stage, bytes so far, total).
pub type ProgressFn<'a> = &'a (dyn Fn(&str, &'static str, u64, Option<u64>) + Sync);

/// Sends progress to the window as `vh-progress` events.
pub(super) fn emitter(app: &AppHandle) -> impl Fn(&str, &'static str, u64, Option<u64>) + Sync + '_ {
    move |full_name, stage, done, total| {
        let _ = app.emit("vh-progress", Progress { full_name: full_name.to_string(), stage, done, total });
    }
}

/// Downloads plan items into the package cache, four at a time.
pub(super) fn fetch_items(st: &ValheimState, items: &[PlanItem], progress: ProgressFn) -> Res<Vec<Res<PathBuf>>> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().map_err(|e| e.to_string())?;
    Ok(pool.install(|| {
        items
            .par_iter()
            .map(|it| packages::fetch(&st.data_dir, &it.source, &it.full_name, &it.version, &it.url, |done, total| progress(&it.full_name, "download", done, total)))
            .collect()
    }))
}

/// Downloads and installs plan items into a profile. Returns the packages that failed, with why.
pub fn install_into(st: &ValheimState, id: &str, items: &[PlanItem], progress: ProgressFn) -> Res<Vec<String>> {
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
pub(super) fn install_fetched(st: &ValheimState, dir: &Path, p: &mut VProfile, items: &[PlanItem], fetched: Vec<Res<PathBuf>>, progress: ProgressFn) -> Res<Vec<(String, String)>> {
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

fn install_items(app: &AppHandle, id: &str, items: Vec<PlanItem>) -> Res<Vec<String>> {
    let emit = emitter(app);
    let errors = install_into(&st(app), id, &items, &emit);
    emit("", "done", 0, None);
    errors
}

#[tauri::command]
pub async fn vh_install(app: AppHandle, id: String, items: Vec<PlanItem>) -> Res<InstallResult> {
    blocking(move || {
        let errors = install_items(&app, &id, items)?;
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        Ok(InstallResult { scan: scan_profile(&st, &p)?, profile: p, errors })
    })
    .await
}

#[tauri::command]
pub async fn vh_install_loader(app: AppHandle, id: String) -> Res<InstallResult> {
    blocking(move || {
        let item = loader_item(&st(&app))?;
        let errors = install_items(&app, &id, vec![item])?;
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        Ok(InstallResult { scan: scan_profile(&st, &p)?, profile: p, errors })
    })
    .await
}

#[tauri::command]
pub async fn vh_search(app: AppHandle, id: String, query: Query) -> Res<Page> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        Ok(search::search(&st.indexes(), &haves(&p), &query))
    })
    .await
}

#[tauri::command]
pub async fn vh_package(app: AppHandle, source: String, full_name: String) -> Res<Option<Details>> {
    Ok(search::details(&st(&app).indexes(), &source, &full_name))
}

/// A package version's README or changelog as safe HTML; None when it has none.
#[tauri::command]
pub async fn vh_readme(app: AppHandle, source: String, full_name: String, version: String, kind: String) -> Res<Option<String>> {
    blocking(move || {
        let st = st(&app);
        let file = if kind == "changelog" { "CHANGELOG.md" } else { "README.md" };
        let cached = packages::dir(&st.data_dir, &source, &full_name, &version).join(file);
        if let Ok(text) = fs::read_to_string(&cached) {
            return Ok(Some(markdown::to_html(&text)));
        }
        let idx = st.index(&source).ok_or("That source is not loaded.")?;
        let (owner, name) = full_name.rsplit_once('-').ok_or("Bad package name")?;
        #[derive(Deserialize)]
        struct Md {
            markdown: Option<String>,
        }
        let kind = if kind == "changelog" { "changelog" } else { "readme" };
        let url = format!("{}/api/experimental/package/{owner}/{name}/{version}/{kind}/", idx.source.api_base.trim_end_matches('/'));
        match crate::net::get_json::<Md>(&url) {
            Ok(md) => Ok(md.markdown.filter(|m| !m.trim().is_empty()).map(|m| markdown::to_html(&m))),
            Err(e) if e.contains("answered 404") => Ok(None),
            Err(e) => Err(e),
        }
    })
    .await
}

/// The README or changelog inside an installed mod's folder.
#[tauri::command]
pub async fn vh_local_readme(app: AppHandle, id: String, key: String, kind: String) -> Res<Option<String>> {
    blocking(move || {
        let st = st(&app);
        let dir = profile_dir(&st, &id)?;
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
pub async fn vh_clean_cache(app: AppHandle) -> Res<(usize, u64)> {
    blocking(move || {
        let st = st(&app);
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
fn launch_plan(st: &ValheimState, id: &str, vanilla: bool, own: Option<&LaunchOptions>, defaults: Option<&LaunchOptions>, join: bool) -> Res<(LaunchPlan, PathBuf, PathBuf, LaunchMode)> {
    let settings = st.settings().clone();
    let env = game::detect(&settings);
    let game_dir = PathBuf::from(env.game_dir.clone().ok_or("Valheim was not found. Set its folder in Settings.")?);
    let p = profile::load(&st.data_dir, id)?;
    let dir = profile_dir(st, id)?;
    let mut opts = own.unwrap_or(&p.launch).over(defaults.unwrap_or(&settings.launch));
    if join {
        opts.connect = Some(format!("127.0.0.1:{}", p.server.port));
        opts.password = Some(p.server.password.clone()).filter(|pw| !pw.is_empty());
    }
    let major = doorstop_major(&dir);
    let doorstop = if vanilla {
        doorstop_args(major, None)
    } else {
        if !loader_present(&dir) {
            return Err("BepInEx is not installed in this profile. Install it on the Mods page first.".into());
        }
        doorstop_args(major, Some(&preloader(&dir)))
    };
    let mode = opts.mode();
    let plan = LaunchPlan::client(mode, env.steam_root.as_deref().map(Path::new), &game_dir, doorstop, opts.args())?;
    Ok((plan, dir, game_dir, mode))
}

#[tauri::command]
pub async fn vh_launch_command(app: AppHandle, id: String, vanilla: bool, own: Option<LaunchOptions>, defaults: Option<LaunchOptions>) -> Res<String> {
    blocking(move || Ok(launch_plan(&st(&app), &id, vanilla, own.as_ref(), defaults.as_ref(), false)?.0.command_line())).await
}

#[tauri::command]
pub async fn vh_get_profile(app: AppHandle, id: String) -> Res<VProfile> {
    profile::load(&st(&app).data_dir, &id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Launched {
    command_line: String,
    warnings: Vec<String>,
}

#[tauri::command]
pub async fn vh_launch(app: AppHandle, id: String, vanilla: bool, replace_foreign: bool, join: Option<bool>) -> Res<Launched> {
    blocking(move || {
        let st = st(&app);
        let (plan, dir, game_dir, mode) = launch_plan(&st, &id, vanilla, None, None, join.unwrap_or(false))?;
        // Started directly, another copy of the game elsewhere (a test run) is no obstacle.
        if mode == LaunchMode::Steam && process::game_running() {
            return Err("Valheim is already running. Close it first: Steam would only bring it to the front.".into());
        }
        let steam_up = !process::running(&[if cfg!(windows) { "steam.exe" } else { "steam" }]).is_empty();
        if mode == LaunchMode::Direct && !steam_up {
            return Err("Start Steam first: started directly, Valheim needs a running Steam.".into());
        }
        let mut warnings = Vec::new();
        if !vanilla {
            let synced = sync_linked(&st, &id)?;
            if !synced.is_empty() {
                warnings.push(format!("Copied in the latest build of {}.", synced.join(", ")));
            }
            let _ops = st.lock_ops();
            deploy::deploy(&st.data_dir, &dir, &game_dir, replace_foreign)?;
            if deploy::game_has_own_bepinex(&game_dir) {
                warnings.push("The game folder has a BepInEx install of its own. It is not used when launching from here, but starting Valheim from Steam loads it.".into());
            }
        }
        plan.command().spawn().map_err(|e| format!("Could not start {}: {e}", plan.program.display()))?;
        let mut p = profile::load(&st.data_dir, &id)?;
        p.last_launched = Some(now());
        profile::save(&st.data_dir, &mut p)?;
        Ok(Launched { command_line: plan.command_line(), warnings })
    })
    .await
}

#[tauri::command]
pub async fn vh_restore_vanilla(app: AppHandle) -> Res<Vec<String>> {
    blocking(move || {
        if process::game_running() || process::server_running() {
            return Err("Close Valheim and its server first.".into());
        }
        deploy::restore(&st(&app).data_dir)
    })
    .await
}

fn bepinex_cfg(dir: &Path) -> PathBuf {
    dir.join("BepInEx").join("config").join("BepInEx.cfg")
}

/// Whether BepInEx opens its console window with this profile (None: BepInEx has not written
/// its settings yet).
#[tauri::command]
pub async fn vh_bepinex_console(app: AppHandle, id: String) -> Res<Option<bool>> {
    let dir = profile_dir(&st(&app), &id)?;
    let Ok(text) = fs::read_to_string(bepinex_cfg(&dir)) else { return Ok(None) };
    Ok(cfg::get(&text, "Logging.Console", "Enabled").map(|v| v.eq_ignore_ascii_case("true")))
}

#[tauri::command]
pub async fn vh_set_bepinex_console(app: AppHandle, id: String, on: bool) -> Res<()> {
    let dir = profile_dir(&st(&app), &id)?;
    let path = bepinex_cfg(&dir);
    let text = fs::read_to_string(&path).ctx(|| "BepInEx has not written its settings yet; start the game once first".to_string())?;
    let new = cfg::set(&text, &[("Logging.Console".into(), "Enabled".into(), on.to_string())]);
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
pub async fn vh_local_packages(app: AppHandle) -> Res<Vec<LocalFolder>> {
    blocking(move || {
        let folders = st(&app).settings().local_folders.clone();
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
fn install_linked(st: &ValheimState, dir: &Path, p: &mut VProfile, req: &LocalRequest, enabled: bool) -> Res<()> {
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
pub async fn vh_link_local(app: AppHandle, id: String, req: LocalRequest) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        install_linked(&st, &dir, &mut p, &req, true)?;
        profile::save(&st.data_dir, &mut p)?;
        Ok(InstallResult { scan: scan_profile(&st, &p)?, profile: p, errors: vec![] })
    })
    .await
}

/// Copies in linked mods whose source changed since. Returns their names.
fn sync_linked(st: &ValheimState, id: &str) -> Res<Vec<String>> {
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
pub async fn vh_sync_linked(app: AppHandle, id: String) -> Res<Synced> {
    blocking(move || {
        let st = st(&app);
        let synced = sync_linked(&st, &id)?;
        let p = profile::load(&st.data_dir, &id)?;
        Ok(Synced { synced, scan: scan_profile(&st, &p)? })
    })
    .await
}

#[tauri::command]
pub async fn vh_inspect_file(app: AppHandle, path: String) -> Res<local::Inspection> {
    blocking(move || {
        let st = st(&app);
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
pub async fn vh_install_file(app: AppHandle, id: String, path: String) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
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
        Ok(InstallResult { scan: scan_profile(&st, &p)?, profile: p, errors: vec![] })
    })
    .await
}

/// Takes an unmanaged folder named like a source package under the app's care, so it updates.
#[tauri::command]
pub async fn vh_adopt(app: AppHandle, id: String, key: String) -> Res<Scan> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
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
        scan_profile(&st, &p)
    })
    .await
}

#[tauri::command]
pub async fn vh_test_source(base: String, community: String) -> Res<FoundListing> {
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
pub async fn vh_source_link_info(app: AppHandle, link: String) -> Res<SourceLinkInfo> {
    blocking(move || {
        let link = sources::parse_source_link(&link)?;
        let existing = st(&app)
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
pub async fn vh_other_profiles() -> Res<Vec<import::OtherProfile>> {
    blocking(|| Ok(import::other_profiles())).await
}

/// Loads the enabled sources' indexes that are not in memory yet (from disk, else from the
/// network), so an import can tell source packages from local mods even when Valheim's pages
/// were never opened.
pub(super) fn ensure_indexes(st: &ValheimState) {
    for src in st.sources() {
        if st.index(&src.id).is_some() {
            continue;
        }
        if let Some(i) = index::load_cached(&st.data_dir, &src).or_else(|| index::refresh(&st.data_dir, &src, false).ok().flatten()) {
            st.set_index(i);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedProfile {
    id: String,
    name: String,
    /// Mods that update from a source.
    managed: usize,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    imported: Vec<ImportedProfile>,
    /// (name, why)
    failed: Vec<(String, String)>,
    /// The app's own first profile, never used, was put away in favour of the imports.
    replaced_starter: bool,
}

/// Gale and r2modman profiles that have not been imported yet.
pub fn import_candidates(st: &ValheimState) -> Vec<import::OtherProfile> {
    let done: Vec<String> = profile::list(&st.data_dir).into_iter().filter_map(|p| p.imported_from).map(|p| p.to_lowercase()).collect();
    import::other_profiles().into_iter().filter(|o| !done.contains(&o.path.to_lowercase())).collect()
}

/// Imports other managers' profiles (path, name, manager) one after another; `progress` hears
/// each one's position and name before it starts. When the only profile so far is the app's
/// own first one, never used, it makes way for the imports.
pub fn import_many(st: &ValheimState, items: &[(String, String, String)], progress: &dyn Fn(usize, &str)) -> ImportReport {
    ensure_indexes(st);
    let before = profile::list(&st.data_dir);
    let mut report = ImportReport::default();
    for (i, (path, name, manager)) in items.iter().enumerate() {
        progress(i, name);
        let _ops = st.lock_ops();
        let name = import::free_name(&st.data_dir, name, manager);
        match import::import_folder(&st.data_dir, Path::new(path), &name, &st.indexes()) {
            Ok(p) => report.imported.push(ImportedProfile { managed: p.mods.len(), id: p.id, name: p.name }),
            Err(e) => report.failed.push((name, e)),
        }
    }
    let Some(first) = report.imported.first() else { return report };
    let mut s = st.settings().clone();
    if let [starter] = before.as_slice() {
        if import::is_untouched_starter(&st.data_dir, starter) && profile::delete(&st.data_dir, &starter.id).is_ok() {
            report.replaced_starter = true;
            if s.active_profile.as_deref() == Some(starter.id.as_str()) {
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
pub async fn vh_import_folder(app: AppHandle, path: String, name: String) -> Res<ProfileView> {
    blocking(move || {
        let st = st(&app);
        ensure_indexes(&st);
        let p = {
            let _ops = st.lock_ops();
            import::import_folder(&st.data_dir, Path::new(&path), &name, &st.indexes())?
        };
        view(&st, p)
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
fn import_r2z(app: &AppHandle, bytes: &[u8], name: &str) -> Res<Imported> {
    let st = st(app);
    let r2z = import::read_r2z(bytes)?;
    let name = if name.trim().is_empty() { r2z.r2x.profile_name.clone() } else { name.to_string() };
    let p = profile::create(&st.data_dir, &name)?;
    let dir = profile_dir(&st, &p.id)?;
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
    let plan = resolve::plan(&indexes, &HashMap::new(), false, &requests);
    let mut problems: Vec<String> = plan.missing.iter().map(|m| format!("{m}: not in any source")).collect();
    let mut items = plan.items;
    if !items.iter().any(|i| is_loader(&i.full_name)) {
        items.insert(0, loader_item(&st)?);
    }
    let emit = emitter(app);
    problems.extend(install_into(&st, &p.id, &items, &emit)?);
    emit("", "done", 0, None);
    let mut p = profile::load(&st.data_dir, &p.id)?;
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
    Ok(Imported { view: view(&st, p)?, problems, configs })
}

#[tauri::command]
pub async fn vh_import_r2z(app: AppHandle, path: String, name: String) -> Res<Imported> {
    blocking(move || {
        let bytes = fs::read(&path).ctx(|| format!("Could not read {path}"))?;
        import_r2z(&app, &bytes, &name)
    })
    .await
}

#[tauri::command]
pub async fn vh_import_code(app: AppHandle, code: String, name: String) -> Res<Imported> {
    blocking(move || {
        let bases: Vec<String> = st(&app).sources().into_iter().map(|s| s.api_base).collect();
        let bytes = import::fetch_code(&code, &bases)?;
        import_r2z(&app, &bytes, &name)
    })
    .await
}

#[tauri::command]
pub async fn vh_export_r2z(app: AppHandle, id: String, path: String) -> Res<usize> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        import::write_r2z(&p, &profile_dir(&st, &id)?, Path::new(&path))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFile {
    /// Relative to `BepInEx/config`.
    path: String,
    size: u64,
    modified: i64,
    /// The installed mod it most likely belongs to.
    owner: Option<String>,
}

fn config_dir(st: &ValheimState, id: &str) -> Res<PathBuf> {
    Ok(profile_dir(st, id)?.join("BepInEx").join("config"))
}

fn config_path(st: &ValheimState, id: &str, rel: &str) -> Res<PathBuf> {
    crate::archive::safe_join(&config_dir(st, id)?, rel).ok_or_else(|| "Not a config file of this profile".to_string())
}

#[tauri::command]
pub async fn vh_config_files(app: AppHandle, id: String) -> Res<Vec<ConfigFile>> {
    blocking(move || {
        let st = st(&app);
        let dir = config_dir(&st, &id)?;
        let p = profile::load(&st.data_dir, &id)?;
        let scan = scan::scan(&profile_dir(&st, &id)?, &p);
        // Plugins name their config file after their GUID, which usually contains the mod's name.
        let names: Vec<(String, String)> = scan
            .mods
            .iter()
            .map(|m| (m.name.to_lowercase().replace([' ', '_', '-'], ""), m.name.clone()))
            .filter(|(k, _)| k.len() >= 3)
            .collect();
        let mut out: Vec<ConfigFile> = super::files::walk(&dir)
            .into_iter()
            .filter(|f| f.extension().is_some_and(|e| super::modpack::CONFIG_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x))))
            .map(|f| {
                let rel = super::files::rel(&dir, &f);
                let key = rel.to_lowercase().replace([' ', '_', '-'], "");
                let owner = if rel.eq_ignore_ascii_case("BepInEx.cfg") {
                    Some("BepInEx".to_string())
                } else {
                    names.iter().filter(|(k, _)| key.contains(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(_, n)| n.clone())
                };
                let meta = fs::metadata(&f).ok();
                ConfigFile { size: meta.as_ref().map_or(0, |m| m.len()), modified: crate::util::mtime(&f).unwrap_or(0), owner, path: rel }
            })
            .collect();
        out.sort_by_key(|c| c.path.to_lowercase());
        Ok(out)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigContent {
    text: String,
    sections: Vec<cfg::Section>,
}

#[tauri::command]
pub async fn vh_config_read(app: AppHandle, id: String, path: String) -> Res<ConfigContent> {
    let file = config_path(&st(&app), &id, &path)?;
    let text = fs::read_to_string(&file).ctx(|| format!("Could not read {path}"))?;
    let sections = if path.to_ascii_lowercase().ends_with(".cfg") { cfg::parse(&text) } else { vec![] };
    Ok(ConfigContent { text, sections })
}

/// Saves new values of settings (section, key, value), or the whole text when `text` is given.
#[tauri::command]
pub async fn vh_config_write(app: AppHandle, id: String, path: String, changes: Vec<(String, String, String)>, text: Option<String>) -> Res<ConfigContent> {
    let file = config_path(&st(&app), &id, &path)?;
    let new = match text {
        Some(t) => t,
        None => cfg::set(&fs::read_to_string(&file).ctx(|| format!("Could not read {path}"))?, &changes),
    };
    crate::util::write_atomic(&file, new.as_bytes())?;
    let sections = if path.to_ascii_lowercase().ends_with(".cfg") { cfg::parse(&new) } else { vec![] };
    Ok(ConfigContent { text: new, sections })
}

/// The server this app started, kept on disk so it is found again after the app restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerRecord {
    pid: u32,
    profile: String,
    started: i64,
    log: String,
}

fn server_record_path(st: &ValheimState) -> PathBuf {
    st.data_dir.join("server.json")
}

fn server_record(st: &ValheimState) -> Option<ServerRecord> {
    let r: ServerRecord = crate::util::read_json(&server_record_path(st)).ok()?;
    process::running(&[game::SERVER_EXE]).contains(&r.pid).then_some(r)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    running: bool,
    pid: Option<u32>,
    profile: Option<String>,
    started: Option<i64>,
    log: Option<String>,
    server_dir: Option<String>,
}

fn server_status(st: &ValheimState) -> ServerStatus {
    let r = server_record(st);
    let last_log = r.as_ref().map(|r| r.log.clone()).or_else(|| crate::util::read_json::<ServerRecord>(&server_record_path(st)).ok().map(|r| r.log));
    ServerStatus {
        running: r.is_some(),
        pid: r.as_ref().map(|r| r.pid),
        profile: r.as_ref().map(|r| r.profile.clone()),
        started: r.as_ref().map(|r| r.started),
        log: last_log,
        server_dir: game::detect(&st.settings()).server_dir,
    }
}

/// The server's program, arguments and folders for a profile.
fn server_plan(st: &ValheimState, id: &str) -> Res<(LaunchPlan, PathBuf, PathBuf, PathBuf)> {
    let env = game::detect(&st.settings());
    let server_dir = PathBuf::from(env.server_dir.ok_or("The Valheim dedicated server was not found. Install it from Steam (Library → Tools), or set its folder in Settings.")?);
    let p = profile::load(&st.data_dir, id)?;
    p.server.validate()?;
    let dir = profile_dir(st, id)?;
    if !loader_present(&dir) {
        return Err("BepInEx is not installed in this profile. Install it on the Mods page first.".into());
    }
    let save_dir = if p.server.save_dir.trim().is_empty() { dir.join("server") } else { PathBuf::from(p.server.save_dir.trim()) };
    let log = dir.join("server.log");
    let mut args = doorstop_args(doorstop_major(&dir), Some(&preloader(&dir)));
    args.extend(p.server.args(&save_dir, &log));
    let plan = LaunchPlan {
        program: server_dir.join(game::SERVER_EXE),
        args,
        cwd: server_dir.clone(),
        env: vec![("SteamAppId".into(), game::APP_ID.to_string())],
    };
    Ok((plan, dir, server_dir, log))
}

#[tauri::command]
pub async fn vh_server_status(app: AppHandle) -> Res<ServerStatus> {
    blocking(move || Ok(server_status(&st(&app)))).await
}

#[tauri::command]
pub async fn vh_server_command(app: AppHandle, id: String) -> Res<String> {
    blocking(move || Ok(server_plan(&st(&app), &id)?.0.command_line())).await
}

#[tauri::command]
pub async fn vh_server_start(app: AppHandle, id: String, replace_foreign: bool) -> Res<ServerStatus> {
    blocking(move || {
        let st = st(&app);
        if server_record(&st).is_some() || process::server_running() {
            return Err("A Valheim server is already running on this machine.".into());
        }
        let (plan, dir, server_dir, log) = server_plan(&st, &id)?;
        sync_linked(&st, &id)?;
        {
            let _ops = st.lock_ops();
            deploy::deploy(&st.data_dir, &dir, &server_dir, replace_foreign)?;
        }
        let _ = fs::remove_file(&log);
        let mut cmd = plan.command();
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // A hidden console: Ctrl+C can still be sent to it so the world is saved on stop.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn().map_err(|e| format!("Could not start the server: {e}"))?;
        let record = ServerRecord { pid: child.id(), profile: id, started: now(), log: log.display().to_string() };
        crate::util::write_json(&server_record_path(&st), &record)?;
        Ok(server_status(&st))
    })
    .await
}

/// Stops the server: Ctrl+C first, so it saves the world, then (with `force`) by killing it.
#[tauri::command]
pub async fn vh_server_stop(app: AppHandle, force: bool) -> Res<ServerStatus> {
    blocking(move || {
        let st = st(&app);
        let Some(r) = server_record(&st) else { return Ok(server_status(&st)) };
        if force {
            process::kill(r.pid)?;
        } else {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut helper = std::process::Command::new(exe);
            helper.arg("--send-ctrl-c").arg(r.pid.to_string());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                helper.creation_flags(0x0800_0000);
            }
            let status = helper.status().map_err(|e| format!("Could not signal the server: {e}"))?;
            if !status.success() {
                return Err("The server could not be asked to stop. Stop it by force?".into());
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while process::running(&[game::SERVER_EXE]).contains(&r.pid) {
                if std::time::Instant::now() > until {
                    return Err("The server is still saving or did not stop after a minute. Stop it by force?".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        Ok(server_status(&st))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogChunk {
    text: String,
    /// Where the next read starts.
    next: u64,
}

/// The server log from byte `from` on (from the start when the log was replaced).
#[tauri::command]
pub async fn vh_server_log(app: AppHandle, from: u64) -> Res<LogChunk> {
    blocking(move || {
        use std::io::{Read, Seek, SeekFrom};
        let st = st(&app);
        let Some(path) = server_status(&st).log else { return Ok(LogChunk { text: String::new(), next: 0 }) };
        let Ok(mut f) = fs::File::open(&path) else { return Ok(LogChunk { text: String::new(), next: 0 }) };
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        let start = if from > size { 0 } else { from.max(size.saturating_sub(512 * 1024)) };
        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        Ok(LogChunk { text: String::from_utf8_lossy(&buf).into_owned(), next: start + buf.len() as u64 })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusStatus {
    has_key: bool,
    account: Option<nexus::Account>,
    /// The app handles nxm:// links.
    links: bool,
    rate: nexus::RateLimit,
}

fn nexus_status(app: &AppHandle, account: Option<nexus::Account>) -> NexusStatus {
    let st = st(app);
    NexusStatus {
        has_key: nexus::load_key(&st.data_dir).is_some(),
        account,
        links: crate::app::nxm_registered(),
        rate: nexus::rate_limit(),
    }
}

#[tauri::command]
pub async fn vh_nexus_status(app: AppHandle, check: bool) -> Res<NexusStatus> {
    blocking(move || {
        let account = if check {
            match nexus::load_key(&st(&app).data_dir) {
                Some(k) => Some(nexus::validate(&k)?),
                None => None,
            }
        } else {
            None
        };
        Ok(nexus_status(&app, account))
    })
    .await
}

/// Saves the API key after Nexus accepts it (or forgets it, with None).
#[tauri::command]
pub async fn vh_nexus_set_key(app: AppHandle, key: Option<String>) -> Res<NexusStatus> {
    blocking(move || {
        let st = st(&app);
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        let account = match &key {
            Some(k) => Some(nexus::validate(k)?),
            None => None,
        };
        nexus::save_key(&st.data_dir, key.as_deref())?;
        Ok(nexus_status(&app, account))
    })
    .await
}

#[tauri::command]
pub async fn vh_nexus_set_links(app: AppHandle, on: bool) -> Res<NexusStatus> {
    blocking(move || {
        crate::app::set_nxm_handler(&app, on)?;
        Ok(nexus_status(&app, None))
    })
    .await
}

#[tauri::command]
pub async fn vh_nexus_search(text: String, sort: String, offset: usize, adult: bool) -> Res<nexus::NexusPage> {
    blocking(move || nexus::search(game::NEXUS_DOMAIN, &text, &sort, offset, 50, adult)).await
}

#[tauri::command]
pub async fn vh_nexus_details(mod_id: u64) -> Res<nexus::NexusDetails> {
    blocking(move || nexus::details(game::NEXUS_DOMAIN, game::NEXUS_GAME_ID, mod_id)).await
}

/// Opens the page whose "Mod Manager Download" button sends this file to the app.
#[tauri::command]
pub async fn vh_nexus_open_download(app: AppHandle, mod_id: u64, file_id: u64) -> Res<()> {
    app.opener().open_url(nexus::manager_download_page(game::NEXUS_DOMAIN, mod_id, file_id), None::<&str>).map_err(|e| e.to_string())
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
pub async fn vh_nexus_link_info(link: String) -> Res<LinkInfo> {
    blocking(move || {
        let l = nexus::parse_nxm(&link)?;
        if l.game != game::NEXUS_DOMAIN {
            return Err(format!("That link is for {}, not Valheim.", l.game));
        }
        let d = nexus::details(game::NEXUS_DOMAIN, game::NEXUS_GAME_ID, l.mod_id)?;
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
pub(super) struct NexusFile {
    cached: PathBuf,
    name: String,
    version: String,
    display_name: String,
    mod_id: u64,
    file_id: u64,
}

/// Downloads a Nexus file: with the key and expiry of an nxm:// link, unless the account is Premium.
pub(super) fn nexus_fetch(st: &ValheimState, key: &str, mod_id: u64, file_id: u64, link: Option<&nexus::NxmLink>, progress: ProgressFn) -> Res<NexusFile> {
    let d = nexus::details(game::NEXUS_DOMAIN, game::NEXUS_GAME_ID, mod_id)?;
    let file = d.files.iter().find(|f| f.file_id == file_id).cloned();
    let url = nexus::download_url(key, game::NEXUS_DOMAIN, mod_id, file_id, link)?;
    let label = format!("Nexus-{}", d.info.name);
    let cached = packages::fetch(&st.data_dir, "nexus", &mod_id.to_string(), &file_id.to_string(), &url, |done, total| progress(&label, "download", done, total))?;
    let original = file.as_ref().map(|f| PathBuf::from(&f.uri)).unwrap_or_default();
    let info = local::inspect(&cached, &original);
    let name = if info.thunderstore { info.name } else { local::folder_name(&d.info.name) };
    let version = file.as_ref().map(|f| f.version.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.info.version.clone());
    Ok(NexusFile { cached, name, version, display_name: d.info.name, mod_id, file_id })
}

/// Installs a downloaded Nexus file, replacing any other file of the same mod and keeping it
/// on or off. The caller holds `lock_ops` and saves the profile.
pub(super) fn nexus_install_into(dir: &Path, p: &mut VProfile, f: NexusFile) -> Res<()> {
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

pub(super) fn nexus_key(st: &ValheimState) -> Res<String> {
    nexus::load_key(&st.data_dir).ok_or_else(|| "Add your Nexus Mods API key in Settings first: Nexus Mods needs it for every download.".into())
}

#[tauri::command]
pub async fn vh_nexus_install(app: AppHandle, id: String, mod_id: u64, file_id: u64, link: Option<String>) -> Res<InstallResult> {
    blocking(move || {
        let st = st(&app);
        let key = nexus_key(&st)?;
        let nxm = link.as_deref().map(nexus::parse_nxm).transpose()?;
        let emit = emitter(&app);
        let fetched = nexus_fetch(&st, &key, mod_id, file_id, nxm.as_ref(), &emit)?;
        emit("", "done", 0, None);
        let _ops = st.lock_ops();
        let dir = profile_dir(&st, &id)?;
        process::ensure_profile_free(&dir)?;
        let mut p = profile::load(&st.data_dir, &id)?;
        nexus_install_into(&dir, &mut p, fetched)?;
        profile::save(&st.data_dir, &mut p)?;
        Ok(InstallResult { scan: scan_profile(&st, &p)?, profile: p, errors: vec![] })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusUpdate {
    key: String,
    name: String,
    mod_id: u64,
    file_id: u64,
    version: String,
}

/// Newer files of the profile's Nexus mods (one API call per mod).
#[tauri::command]
pub async fn vh_nexus_updates(app: AppHandle, id: String) -> Res<Vec<NexusUpdate>> {
    blocking(move || {
        let st = st(&app);
        let key = nexus_key(&st)?;
        let p = profile::load(&st.data_dir, &id)?;
        let mut out = Vec::new();
        for m in &p.mods {
            let Some(n) = &m.nexus else { continue };
            if let Some((file_id, version)) = nexus::newer_file(&key, game::NEXUS_DOMAIN, n.mod_id, n.file_id)? {
                out.push(NexusUpdate { key: m.full_name.clone(), name: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()), mod_id: n.mod_id, file_id, version });
            }
        }
        Ok(out)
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
        let st = ValheimState::new(&root);
        let mut s = st.settings().clone();
        s.disabled_sources = vec!["thunderstore".into(), "hexium".into()];
        let starter = profile::create(&st.data_dir, "Default").unwrap();
        s.active_profile = Some(starter.id.clone());
        st.save_settings(s).unwrap();
        for manager in ["gale", "r2"] {
            let dll = root.join(manager).join("Modtest").join("BepInEx").join("plugins").join("X").join("X.dll");
            fs::create_dir_all(dll.parent().unwrap()).unwrap();
            fs::write(dll, "x").unwrap();
        }
        let path = |m: &str| root.join(m).join("Modtest").display().to_string();
        let seen = std::sync::Mutex::new(Vec::new());
        let report = import_many(&st, &[(path("gale"), "Modtest".into(), "Gale".into()), (path("r2"), "Modtest".into(), "r2modman".into())], &|i, n| seen.lock().unwrap().push(format!("{i} {n}")));
        assert_eq!(*seen.lock().unwrap(), ["0 Modtest", "1 Modtest"]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.replaced_starter);
        let names: Vec<String> = profile::list(&st.data_dir).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Modtest", "Modtest (r2modman)"]);
        assert_eq!(st.settings().active_profile.as_deref(), Some(report.imported[0].id.as_str()));
        fs::remove_dir_all(&root).unwrap();
    }
}
