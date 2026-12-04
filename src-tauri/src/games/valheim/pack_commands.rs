//! Following a modpack: checking for a new revision, showing what it would change in the
//! profile, and applying the changes the subscriber chose.

use super::commands::{emitter, ensure_indexes, fetch_items, haves, install_fetched, loader_item, nexus_fetch, nexus_install_into, nexus_key, profile_dir, st, view, NexusFile, ProfileView, ProgressFn};
use super::install::{self, is_loader, loader_present};
use super::modpack::{self, Definition, FileAction, ModAction, ModRef, Origin, PackLink, PackSource, Plan, Texts, NEXUS};
use super::profile::{self, VProfile};
use super::{packages, process, scan, ValheimState, COMMUNITY};
use crate::formats::cfg;
use crate::sources::index::split_dependency;
use crate::sources::modhost::{self, PackRef};
use crate::sources::nexus;
use crate::sources::resolve::{self, Request};
use crate::util::{blocking, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tauri::AppHandle;

/// A revision of a modpack with its settings files in the blob store.
struct Remote {
    revision: String,
    definition: Definition,
}

/// The newest revision's number (or package version).
fn latest(st: &ValheimState, origin: &Origin) -> Res<String> {
    match origin {
        Origin::Package { source, full_name } => {
            ensure_indexes(st);
            let idx = st.index(source).ok_or_else(|| format!("The source of {full_name} is turned off or could not be loaded."))?;
            let pkg = idx.get(full_name).ok_or_else(|| format!("{full_name} is no longer on {}.", idx.source.name))?;
            Ok(pkg.versions[0].number.to_string())
        }
        Origin::Modhost(r) => match modhost::summary(r)?.latest_revision {
            0 => Err(format!("{} has nothing published yet.", r.name)),
            n => Ok(n.to_string()),
        },
    }
}

/// A Strata Mod Host revision's definition, from the server once and from disk after that (revisions
/// never change), with its settings files in the blob store.
fn modhost_revision(st: &ValheimState, r: &PackRef, revision: &str) -> Res<Definition> {
    let n: i64 = revision.parse().map_err(|_| format!("{revision} is not a revision number."))?;
    let id = modpack::sha256_hex(format!("{}|{}|{}|{}", r.server.to_lowercase(), r.community, r.owner.to_lowercase(), r.name.to_lowercase()).as_bytes());
    let cached = st.data_dir.join("modpacks").join("revisions").join(format!("{}-{n}.json", &id[..16]));
    let definition = match crate::util::read_json::<Definition>(&cached) {
        Ok(d) => d,
        Err(_) => {
            let d = modhost::revision(r, n)?.definition;
            crate::util::write_json(&cached, &d)?;
            d
        }
    };
    for f in &definition.config {
        if !modpack::blob_path(&st.data_dir, &f.sha256).is_file() {
            modpack::store_blob(&st.data_dir, &f.sha256, &modhost::blob(&r.server, &f.sha256)?)?;
        }
    }
    Ok(definition)
}

fn fetch_remote(st: &ValheimState, origin: &Origin, revision: &str) -> Res<Remote> {
    let definition = match origin {
        Origin::Package { source, full_name } => {
            ensure_indexes(st);
            let idx = st.index(source).ok_or_else(|| format!("The source of {full_name} is turned off or could not be loaded."))?;
            let pkg = idx.get(full_name).ok_or_else(|| format!("{full_name} is no longer on {}.", idx.source.name))?;
            let v = pkg.versions.iter().find(|v| *v.number == *revision).ok_or_else(|| format!("{full_name} {revision} is no longer offered."))?;
            let dir = packages::fetch(&st.data_dir, source, full_name, revision, &idx.download_url(pkg, v), |_, _| {})?;
            let (d, blobs) = modpack::from_package(&dir, COMMUNITY, &idx.source, idx.full_name(pkg), revision)?;
            for (sha, bytes) in blobs {
                modpack::store_blob(&st.data_dir, &sha, &bytes)?;
            }
            d
        }
        Origin::Modhost(r) => modhost_revision(st, r, revision)?,
    };
    modpack::check(&definition, COMMUNITY)?;
    Ok(Remote { revision: revision.to_string(), definition })
}

/// Each mod's direct dependencies (lowercase names): for the modpack's mods those of the
/// version it names (from the indexes), for others those of the installed version.
fn needs(st: &ValheimState, dir: &Path, p: &VProfile, remote: &Definition) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let indexes = st.indexes();
    for m in remote.mods.iter().filter(|m| m.source != NEXUS) {
        if let Some((idx, pkg)) = indexes.iter().find_map(|i| i.get(&m.name).map(|p| (i, p))) {
            let v = pkg.versions.iter().find(|v| *v.number == m.version).unwrap_or(&pkg.versions[0]);
            out.insert(m.name.to_lowercase(), v.deps.iter().map(|(id, _)| idx.name(*id).to_lowercase()).collect());
        }
    }
    for row in scan::scan(dir, p).mods.into_iter().filter(|m| m.managed) {
        let deps = row.dependencies.iter().filter_map(|d| split_dependency(d)).map(|(n, _)| n.to_lowercase()).collect();
        out.entry(row.full_name.to_lowercase()).or_insert(deps);
    }
    out
}

fn plan_for(st: &ValheimState, p: &VProfile, link: &PackLink, remote: &Definition) -> Res<Plan> {
    let dir = profile_dir(st, &p.id)?;
    let blobs: HashMap<String, String> = link.base.config.iter().chain(&remote.config).filter_map(|f| Some((f.sha256.clone(), modpack::read_blob(&st.data_dir, &f.sha256)?))).collect();
    let local: HashMap<String, String> = remote
        .config
        .iter()
        .filter_map(|f| {
            let bytes = fs::read(crate::archive::safe_join(&dir, &f.path)?).ok()?;
            Some((f.path.clone(), String::from_utf8_lossy(&bytes).into_owned()))
        })
        .collect();
    let needs = needs(st, &dir, p, remote);
    let mut plan = modpack::plan(&link.base, remote, &p.mods, &needs, &Texts { blobs: &blobs, local: &local }, link.mirror);
    if let Some(newest) = st.indexes().iter().find_map(|i| i.get(install::LOADER)).map(|pkg| pkg.versions[0].number.to_string()) {
        modpack::keep_loader_current(&mut plan, &newest);
    }
    Ok(plan)
}

/// A modpack mod that needs a download through the Nexus Mods site.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusPending {
    name: String,
    mod_id: u64,
    file_id: u64,
}

#[derive(Default)]
struct Report {
    problems: Vec<String>,
    nexus: Vec<NexusPending>,
}

/// Applies a revision: the changes `choices` takes (by id; None takes the defaults), after
/// downloading everything they need. A change that fails, or a Nexus download still to come,
/// is offered again next time; one the subscriber declined is not.
fn apply(st: &ValheimState, id: &str, remote: &Remote, choices: Option<&HashMap<String, bool>>, progress: ProgressFn) -> Res<Report> {
    let p = profile::load(&st.data_dir, id)?;
    let link = p.modpack.clone().ok_or("This profile does not follow a modpack.")?;
    ensure_indexes(st);
    let plan = plan_for(st, &p, &link, &remote.definition)?;
    let defaults = plan.defaults();
    let choices = match choices {
        Some(c) if defaults.keys().any(|k| !c.contains_key(k)) => return Err("The profile or the modpack changed since you looked. Review the update again.".into()),
        Some(c) => c.clone(),
        None => defaults,
    };
    let take = |id: &str| choices.get(id).copied().unwrap_or(false);
    let r: HashMap<String, &ModRef> = remote.definition.mods.iter().map(|m| (m.key(), m)).collect();
    let mut report = Report::default();
    let mut failed_mods: HashSet<String> = HashSet::new();
    let mut failed_files: HashSet<String> = HashSet::new();

    let sources = st.sources();
    let indexes = st.indexes();
    let mut requests: Vec<Request> = Vec::new();
    let mut from_nexus: Vec<&ModRef> = Vec::new();
    let mut removals: Vec<&str> = Vec::new();
    for c in plan.mods.iter().filter(|c| take(&c.id)) {
        if c.action == ModAction::Remove {
            removals.push(&c.key);
            continue;
        }
        let (Some(v), Some(&m)) = (&c.version, r.get(&c.key)) else { continue };
        if m.source == NEXUS {
            from_nexus.push(m);
            continue;
        }
        let Some(source) = modpack::local_source(&remote.definition, &m.source, &sources) else {
            let off = modpack::local_source(&remote.definition, &m.source, &st.all_sources().into_iter().map(|(s, _)| s).collect::<Vec<_>>()).is_some();
            report.problems.push(format!("{}: its mod source is {}", m.label(), if off { "turned off" } else { "not one of yours" }));
            failed_mods.insert(c.key.clone());
            continue;
        };
        let offered = indexes.iter().find(|i| i.source.id == source).and_then(|i| i.get(&m.name)).map(|pkg| pkg.versions.iter().any(|x| *x.number == **v));
        let version = if offered == Some(false) {
            report.problems.push(format!("{} {v} is no longer offered, so the newest version is installed instead", m.label()));
            None
        } else {
            Some(v.clone())
        };
        requests.push(Request { source, full_name: m.name.clone(), version });
    }

    let dir = profile_dir(st, id)?;
    let mut have = haves(&p);
    for k in &removals {
        have.remove(*k);
    }
    // A modpack package depends on every mod in it; installed with its dependencies it would
    // bring back the ones the subscriber removed or declined.
    let pack_itself = match &link.origin {
        Origin::Package { full_name, .. } => requests.iter().position(|q| q.full_name.eq_ignore_ascii_case(full_name)).map(|i| requests.remove(i)),
        Origin::Modhost(_) => None,
    };
    let mut items = resolve::plan(&indexes, &have, install::loader(loader_present(&dir)), &requests);
    if let Some(q) = pack_itself {
        let one = resolve::plan(&indexes, &have, install::loader(true), std::slice::from_ref(&q));
        items.items.extend(one.items.into_iter().filter(|i| i.reason == resolve::Reason::Requested));
        let own = |m: &String| m.eq_ignore_ascii_case(&q.full_name) || m.to_lowercase().starts_with(&format!("{}-", q.full_name.to_lowercase()));
        items.missing.extend(one.missing.into_iter().filter(own));
        requests.push(q);
    }
    report.problems.extend(items.missing.iter().map(|m| format!("{m}: not in any source")));
    for req in requests.iter().filter(|q| !items.items.iter().any(|i| i.full_name.eq_ignore_ascii_case(&q.full_name))) {
        failed_mods.insert(req.full_name.to_lowercase());
    }
    if !loader_present(&dir) && !items.items.iter().any(|i| is_loader(&i.full_name)) {
        items.items.insert(0, loader_item(st)?);
    }
    let fetched = fetch_items(st, &items.items, progress)?;
    let mut nexus_files: Vec<(String, Res<NexusFile>)> = Vec::new();
    if !from_nexus.is_empty() {
        let premium = nexus_key(st).and_then(|k| Ok((nexus::validate(&k)?.premium, k)));
        for m in from_nexus {
            let (Some(mod_id), Some(file_id)) = (m.mod_id, m.file_id) else { continue };
            match &premium {
                Ok((true, key)) => nexus_files.push((m.key(), nexus_fetch(st, key, mod_id, file_id, None, progress))),
                _ => {
                    report.nexus.push(NexusPending { name: m.label().to_string(), mod_id, file_id });
                    failed_mods.insert(m.key());
                }
            }
        }
    }
    progress("", "done", 0, None);

    let _ops = st.lock_ops();
    process::ensure_profile_free(&dir)?;
    let mut p = profile::load(&st.data_dir, id)?;
    for key in removals {
        let Some(i) = p.mods.iter().position(|m| modpack::local_key(m) == key) else { continue };
        match install::uninstall(&dir, &p.mods[i]) {
            Ok(()) => {
                p.mods.remove(i);
            }
            Err(e) => {
                report.problems.push(e);
                failed_mods.insert(key.to_string());
            }
        }
    }
    profile::save(&st.data_dir, &mut p)?;
    for (name, e) in install_fetched(st, &dir, &mut p, &items.items, fetched, progress)? {
        report.problems.push(format!("{name}: {e}"));
        failed_mods.insert(name.to_lowercase());
    }
    for (key, f) in nexus_files {
        if let Err(e) = f.and_then(|f| nexus_install_into(&dir, &mut p, f)) {
            report.problems.push(e);
            failed_mods.insert(key);
        }
    }
    for c in plan.mods.iter().filter(|c| take(&c.id)) {
        let Some(on) = c.enabled.filter(|_| !failed_mods.contains(&c.key)) else { continue };
        let Some(m) = p.mods.iter_mut().find(|m| modpack::local_key(m) == c.key) else { continue };
        if m.enabled != on {
            match install::set_enabled(&dir, m, on) {
                Ok(()) => m.enabled = on,
                Err(e) => {
                    report.problems.push(e);
                    failed_mods.insert(c.key.clone());
                }
            }
        }
    }
    for f in &plan.files {
        let Some(path) = crate::archive::safe_join(&dir, &f.path) else { continue };
        let written = match f.action {
            FileAction::Settings => {
                let changes: Vec<(String, String, String)> = f.settings.iter().filter(|s| take(&s.id)).map(|s| (s.section.clone(), s.key.clone(), s.value.clone())).collect();
                if changes.is_empty() {
                    continue;
                }
                fs::read_to_string(&path).or_else(|_| Ok(String::new())).and_then(|text| crate::util::write_atomic(&path, cfg::upsert(&text, &changes).as_bytes()))
            }
            _ if !take(&f.id) => continue,
            _ => {
                let sha = remote.definition.config.iter().find(|c| c.path == f.path).map(|c| c.sha256.as_str()).unwrap_or_default();
                fs::read(modpack::blob_path(&st.data_dir, sha)).ctx(|| format!("The modpack's copy of {} is missing", f.path)).and_then(|bytes| crate::util::write_atomic(&path, &bytes))
            }
        };
        if let Err(e) = written {
            report.problems.push(e);
            failed_files.insert(f.path.clone());
        }
    }
    let mut link = p.modpack.clone().unwrap_or(link);
    link.base = modpack::next_base(&link.base, &remote.definition, &failed_mods, &failed_files);
    link.applied = remote.revision.clone();
    p.modpack = Some(link);
    profile::save(&st.data_dir, &mut p)?;
    remove_unused_blobs(st, &remote.definition);
    Ok(report)
}

/// Removes stored settings files no profile's modpack refers to any more (after a day, so a
/// revision being reviewed keeps its files).
fn remove_unused_blobs(st: &ValheimState, current: &Definition) {
    let mut used: HashSet<String> = current.config.iter().map(|f| f.sha256.clone()).collect();
    for p in profile::list(&st.data_dir) {
        used.extend(p.modpack.into_iter().flat_map(|l| l.base.config).map(|f| f.sha256));
    }
    let Ok(files) = fs::read_dir(modpack::blob_path(&st.data_dir, "")) else { return };
    for f in files.flatten() {
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(86400));
        if old && !used.contains(f.file_name().to_string_lossy().as_ref()) {
            let _ = fs::remove_file(f.path());
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStatus {
    origin: Origin,
    author: bool,
    applied: String,
    auto: bool,
    mirror: bool,
    /// Keys of the mods the modpack names.
    members: Vec<String>,
    /// The newest revision, when it could be checked.
    latest: Option<String>,
    /// What applying the newest revision would change.
    plan: Plan,
    /// Each change's default choice.
    choices: HashMap<String, bool>,
    /// The subscriber and the modpack changed something alike: the update is not applied
    /// without asking.
    conflicts: bool,
    error: Option<String>,
    /// Valheim is running with the profile, so nothing can be applied now.
    in_use: bool,
    /// Mod sources the newest revision uses that Strata does not have.
    missing_sources: Vec<PackSource>,
}

/// The custom sources a definition's mods come from that are not among Strata's sources.
fn missing_sources(st: &ValheimState, d: &Definition) -> Vec<PackSource> {
    let mine: Vec<_> = st.all_sources().into_iter().map(|(s, _)| s).collect();
    d.sources.iter().filter(|s| d.mods.iter().any(|m| m.source == s.id) && modpack::local_source(d, &s.id, &mine).is_none()).cloned().collect()
}

fn status(st: &ValheimState, p: &VProfile, link: &PackLink) -> PackStatus {
    let dir = profile_dir(st, &p.id).ok();
    let mut s = PackStatus {
        origin: link.origin.clone(),
        author: link.author,
        applied: link.applied.clone(),
        auto: link.auto,
        mirror: link.mirror,
        members: link.base.mods.iter().map(ModRef::key).collect(),
        latest: None,
        plan: Plan::default(),
        choices: HashMap::new(),
        conflicts: false,
        error: None,
        in_use: dir.as_deref().is_some_and(process::profile_in_use),
        missing_sources: vec![],
    };
    let checked = latest(st, &link.origin).and_then(|rev| {
        s.latest = Some(rev.clone());
        let remote = fetch_remote(st, &link.origin, &rev)?;
        s.missing_sources = missing_sources(st, &remote.definition);
        plan_for(st, p, link, &remote.definition)
    });
    match checked {
        Ok(plan) => {
            s.choices = plan.defaults();
            s.conflicts = plan.has_conflicts();
            s.plan = plan;
        }
        Err(e) => s.error = Some(e),
    }
    s
}

/// The profile's modpack and what its newest revision would change (None when it follows none).
#[tauri::command]
pub async fn valheim_pack_check(app: AppHandle, id: String) -> Res<Option<PackStatus>> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        Ok(p.modpack.as_ref().filter(|l| !l.author).map(|l| status(&st, &p, l)))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    view: ProfileView,
    /// Changes that did not work, with why; they are offered again next time.
    problems: Vec<String>,
    /// Nexus Mods files to download through the site (no Premium account).
    nexus: Vec<NexusPending>,
}

fn applied(st: &ValheimState, id: &str, report: Report) -> Res<Applied> {
    Ok(Applied { view: view(st, profile::load(&st.data_dir, id)?)?, problems: report.problems, nexus: report.nexus })
}

/// Applies a revision with the subscriber's choices (change id -> take it).
#[tauri::command]
pub async fn valheim_pack_apply(app: AppHandle, id: String, revision: String, choices: HashMap<String, bool>) -> Res<Applied> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let origin = p.modpack.as_ref().ok_or("This profile does not follow a modpack.")?.origin.clone();
        let remote = fetch_remote(&st, &origin, &revision)?;
        let report = apply(&st, &id, &remote, Some(&choices), &emitter(&app))?;
        applied(&st, &id, report)
    })
    .await
}

/// A new profile following a modpack, with its newest revision applied.
fn subscribe(st: &ValheimState, origin: Origin, name: &str, progress: ProgressFn) -> Res<(String, Report)> {
    let revision = latest(st, &origin)?;
    let remote = fetch_remote(st, &origin, &revision)?;
    let mut p = profile::create(&st.data_dir, name)?;
    let base = Definition { format: modpack::FORMAT, community: COMMUNITY.into(), ..Default::default() };
    p.modpack = Some(PackLink { origin, author: false, applied: String::new(), base, auto: true, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] });
    profile::save(&st.data_dir, &mut p)?;
    let report = apply(st, &p.id, &remote, None, progress)?;
    Ok((p.id, report))
}

#[tauri::command]
pub async fn valheim_pack_subscribe(app: AppHandle, origin: Origin, name: String) -> Res<Applied> {
    blocking(move || {
        let st = st(&app);
        if let Origin::Modhost(r) = &origin {
            modhost::check(r)?;
        }
        let (id, report) = subscribe(&st, origin, &name, &emitter(&app))?;
        applied(&st, &id, report)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackLinkInfo {
    origin: Origin,
    summary: modhost::Summary,
    /// Mod sources the modpack uses that Strata does not have yet.
    missing_sources: Vec<PackSource>,
    /// Profiles that follow it already.
    following: Vec<String>,
}

/// What a modpack link or page address points at.
#[tauri::command]
pub async fn valheim_pack_link_info(app: AppHandle, link: String) -> Res<PackLinkInfo> {
    blocking(move || {
        let st = st(&app);
        let r = modhost::parse_pack_link(&link)?;
        if r.community != COMMUNITY {
            return Err(format!("That modpack is for {}, not Valheim.", r.community));
        }
        let summary = modhost::summary(&r)?;
        let origin = Origin::Modhost(r.clone());
        let missing = match summary.latest_revision {
            0 => vec![],
            n => missing_sources(&st, &modhost_revision(&st, &r, &n.to_string())?),
        };
        let following = profile::list(&st.data_dir).into_iter().filter(|p| p.modpack.as_ref().is_some_and(|l| l.origin == origin)).map(|p| p.name).collect();
        Ok(PackLinkInfo { origin, summary, missing_sources: missing, following })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackServer {
    server: String,
    name: String,
    /// How many modpacks it has; None when it is not a Strata Mod Host server or did not answer.
    total: Option<usize>,
}

/// The turned-on mod sources that are Strata Mod Host servers, with how many modpacks each has.
#[tauri::command]
pub async fn valheim_pack_servers(app: AppHandle) -> Res<Vec<PackServer>> {
    blocking(move || {
        let st = st(&app);
        let mut custom: Vec<(String, String)> = Vec::new();
        for (c, on) in st.all_sources() {
            let server = c.api_base.trim_end_matches('/').to_string();
            if on && ![crate::sources::THUNDERSTORE, crate::sources::HEXIUM].contains(&c.id.as_str()) && !custom.iter().any(|(s, _)| s.eq_ignore_ascii_case(&server)) {
                custom.push((server, c.name));
            }
        }
        let out = std::thread::scope(|s| {
            let jobs: Vec<_> = custom.into_iter().map(|(server, name)| s.spawn(move || PackServer { total: modhost::list(&server, COMMUNITY, "", 1).ok().map(|l| l.total), server, name })).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        Ok(out)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseQuery {
    server: String,
    text: String,
    page: usize,
}

#[tauri::command]
pub async fn valheim_pack_browse(query: BrowseQuery) -> Res<modhost::Listing> {
    blocking(move || {
        crate::sources::check_url(&query.server)?;
        modhost::list(&query.server, COMMUNITY, &query.text, query.page)
    })
    .await
}

#[tauri::command]
pub async fn valheim_pack_set_options(app: AppHandle, id: String, auto: bool, mirror: bool) -> Res<()> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let mut p = profile::load(&st.data_dir, &id)?;
        let link = p.modpack.as_mut().ok_or("This profile does not follow a modpack.")?;
        link.auto = auto;
        link.mirror = mirror;
        profile::save(&st.data_dir, &mut p)
    })
    .await
}

/// Stops following the modpack; the profile keeps its mods and settings.
#[tauri::command]
pub async fn valheim_pack_unlink(app: AppHandle, id: String) -> Res<VProfile> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let mut p = profile::load(&st.data_dir, &id)?;
        p.modpack = None;
        profile::save(&st.data_dir, &mut p)?;
        Ok(p)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::{index, SourceConfig};
    use std::io::Write;

    fn package(st: &ValheimState, full_name: &str, version: &str, deps: &[&str], files: &[(&str, &str)]) -> String {
        let zip_path = st.data_dir.join(format!("{full_name}-{version}.zip"));
        fs::create_dir_all(&st.data_dir).unwrap();
        let mut w = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let manifest = serde_json::json!({"name": full_name.split_once('-').unwrap().1, "version_number": version, "dependencies": deps});
        let mut all = vec![("manifest.json".to_string(), manifest.to_string())];
        all.extend(files.iter().map(|(p, t)| (p.to_string(), t.to_string())));
        for (p, t) in all {
            w.start_file(p, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(t.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        packages::unpack_into(&zip_path, &packages::dir(&st.data_dir, "test", full_name, version)).unwrap();
        let (owner, name) = full_name.split_once('-').unwrap();
        format!(r#"{{"version_number":"{version}","dependencies":{},"download_url":"http://127.0.0.1:9/{owner}/{name}/{version}/","is_active":true}}"#, serde_json::json!(deps))
    }

    fn listing(st: &ValheimState, pack: &[(&str, Vec<&str>, &str)]) -> index::Index {
        let loader = package(st, "denikson-BepInExPack_Valheim", "5.4.0", &[], &[("BepInExPack_Valheim/winhttp.dll", "w"), ("BepInExPack_Valheim/doorstop_config.ini", "d"), ("BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll", "p")]);
        let simple = |n: &str, v: &str| package(st, n, v, &[], &[("plugins/Mod.dll", &format!("{n} {v}"))]);
        let packs: Vec<String> = pack.iter().map(|(v, deps, cfg)| package(st, "Me-Pack", v, deps, &[("config/x.cfg", cfg)])).collect();
        let json = format!(
            r#"[{{"name":"BepInExPack_Valheim","owner":"denikson","versions":[{loader}]}},
               {{"name":"A","owner":"O","versions":[{},{}]}},
               {{"name":"B","owner":"O","versions":[{}]}},
               {{"name":"C","owner":"O","versions":[{}]}},
               {{"name":"Mine","owner":"Me","versions":[{}]}},
               {{"name":"Pack","owner":"Me","categories":["Modpacks"],"versions":[{}]}}]"#,
            simple("O-A", "2.0.0"),
            simple("O-A", "1.0.0"),
            simple("O-B", "1.0.0"),
            simple("O-C", "1.0.0"),
            simple("Me-Mine", "1.0.0"),
            packs.join(",")
        );
        index::tests::fixture(st.index("test").map_or_else(source, |i| i.source.clone()), &json)
    }

    fn source() -> SourceConfig {
        SourceConfig { id: "test".into(), name: "Test".into(), listing_url: "http://127.0.0.1:9/c/valheim/api/v1/package-listing-index/".into(), api_base: "http://127.0.0.1:9".into() }
    }

    fn mods(st: &ValheimState, id: &str) -> Vec<(String, String, bool)> {
        let mut out: Vec<_> = profile::load(&st.data_dir, id).unwrap().mods.into_iter().map(|m| (m.full_name, m.version, m.enabled)).collect();
        out.sort();
        out
    }

    fn m(name: &str, version: &str, on: bool) -> (String, String, bool) {
        (name.into(), version.into(), on)
    }

    #[test]
    fn subscribers_keep_their_changes_and_mirror_matches_the_pack() {
        let root = std::env::temp_dir().join(format!("strata-pack-apply-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let st = ValheimState::new(&root);
        let mut s = st.settings().clone();
        s.disabled_sources = vec!["thunderstore".into(), "hexium".into()];
        s.sources = vec![source()];
        st.save_settings(s).unwrap();
        let noop = |_: &str, _: &'static str, _: u64, _: Option<u64>| {};
        let r1 = ("1.0.0", vec!["denikson-BepInExPack_Valheim-5.4.0", "O-A-1.0.0", "O-B-1.0.0"], "[G]\nA = 1\nB = 1\n");
        let r2 = ("2.0.0", vec!["denikson-BepInExPack_Valheim-5.4.0", "O-A-2.0.0", "O-C-1.0.0"], "[G]\nA = 2\nB = 1\n");
        st.set_index(listing(&st, std::slice::from_ref(&r1)));

        let origin = Origin::Package { source: "test".into(), full_name: "Me-Pack".into() };
        let (id, report) = subscribe(&st, origin, "Packed", &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(mods(&st, &id), [m("Me-Pack", "1.0.0", true), m("O-A", "1.0.0", true), m("O-B", "1.0.0", true), m("denikson-BepInExPack_Valheim", "5.4.0", true)]);
        let dir = profile_dir(&st, &id).unwrap();
        let cfg_path = dir.join("BepInEx/config/x.cfg");
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), r1.2);
        assert!(loader_present(&dir));

        // The subscriber turns O-A off, changes B and adds a mod of their own.
        let mut p = profile::load(&st.data_dir, &id).unwrap();
        let a = p.mods.iter_mut().find(|m| m.full_name == "O-A").unwrap();
        install::set_enabled(&dir, a, false).unwrap();
        a.enabled = false;
        profile::save(&st.data_dir, &mut p).unwrap();
        fs::write(&cfg_path, cfg::set(r1.2, &[("G".into(), "B".into(), "9".into())])).unwrap();
        let mine = resolve::plan(&st.indexes(), &haves(&p), install::loader(true), &[Request { source: "test".into(), full_name: "Me-Mine".into(), version: None }]);
        assert!(super::super::commands::install_into(&st, &id, &mine.items, &noop).unwrap().is_empty());

        st.set_index(listing(&st, &[r2.clone(), r1.clone()]));
        let p = profile::load(&st.data_dir, &id).unwrap();
        let s = status(&st, &p, p.modpack.as_ref().unwrap());
        assert_eq!(s.error, None);
        assert_eq!(s.latest.as_deref(), Some("2.0.0"));
        let changes: Vec<(&str, ModAction)> = s.plan.mods.iter().map(|c| (c.key.as_str(), c.action)).collect();
        assert_eq!(changes, [("o-a", ModAction::Update), ("o-c", ModAction::Install), ("me-pack", ModAction::Update), ("o-b", ModAction::Remove)]);
        assert_eq!(s.plan.files.len(), 1);
        assert!(!s.conflicts);
        let mut choices = s.choices.clone();
        choices.insert("mod:o-c".into(), false);
        let remote = fetch_remote(&st, &p.modpack.as_ref().unwrap().origin, "2.0.0").unwrap();
        let report = apply(&st, &id, &remote, Some(&choices), &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(mods(&st, &id), [m("Me-Mine", "1.0.0", true), m("Me-Pack", "2.0.0", true), m("O-A", "2.0.0", false), m("denikson-BepInExPack_Valheim", "5.4.0", true)]);
        assert!(dir.join("BepInEx/plugins/O-A/Mod.dll.old").is_file(), "O-A stays off");
        assert!(!dir.join("BepInEx/plugins/O-B").exists());
        let text = fs::read_to_string(&cfg_path).unwrap();
        assert_eq!((cfg::get(&text, "G", "A").as_deref(), cfg::get(&text, "G", "B").as_deref()), (Some("2"), Some("9")));

        let p = profile::load(&st.data_dir, &id).unwrap();
        assert_eq!(p.modpack.as_ref().unwrap().applied, "2.0.0");
        let s = status(&st, &p, p.modpack.as_ref().unwrap());
        assert!(s.plan.mods.is_empty() && s.plan.files.is_empty(), "declined and applied changes are not offered again: {:?}", s.plan);

        let mut p = profile::load(&st.data_dir, &id).unwrap();
        p.modpack.as_mut().unwrap().mirror = true;
        profile::save(&st.data_dir, &mut p).unwrap();
        let report = apply(&st, &id, &remote, None, &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(mods(&st, &id), [m("Me-Pack", "2.0.0", true), m("O-A", "2.0.0", true), m("O-C", "1.0.0", true), m("denikson-BepInExPack_Valheim", "5.4.0", true)]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), r2.2);
        fs::remove_dir_all(&root).unwrap();
    }
}

/// Follows a small real Thunderstore modpack: applies an older version, edits one of its
/// settings, then updates to the newest. Writes only into `STRATA_TEST_DIR`.
#[cfg(test)]
mod live {
    use super::*;
    use crate::sources::{builtin, index};

    #[test]
    #[ignore]
    fn live_thunderstore_modpack() {
        let root = std::env::var_os("STRATA_TEST_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-valheim-live"));
        let st = ValheimState::new(&root);
        let ts = builtin(COMMUNITY).remove(0);
        let idx = index::load_cached(&st.data_dir, &ts).or_else(|| index::refresh(&st.data_dir, &ts, false).unwrap()).expect("Thunderstore listing");
        let size = |v: &index::Version| -> u64 { v.deps.iter().filter_map(|(id, _)| idx.get(idx.name(*id))).map(|p| p.versions[0].size).sum() };
        let all_there = |v: &index::Version| v.deps.iter().all(|(id, _)| idx.get(idx.name(*id)).is_some());
        let mut candidates: Vec<(u64, String, String, String)> = idx
            .packages
            .iter()
            .filter(|p| idx.category_names(p).iter().any(|c| c == "Modpacks") && !p.deprecated && p.versions.len() >= 2)
            .filter(|p| all_there(&p.versions[0]) && all_there(&p.versions[1]) && p.versions[0].deps.iter().any(|(id, _)| install::is_loader(idx.name(*id))))
            .filter(|p| (3..=12).contains(&p.versions[0].deps.len()) && p.versions[0].deps != p.versions[1].deps)
            .filter(|p| size(&p.versions[0]) < 40 << 20)
            .map(|p| (size(&p.versions[0]) + size(&p.versions[1]), idx.full_name(p).to_string(), p.versions[1].number.to_string(), p.versions[0].number.to_string()))
            .collect();
        candidates.sort();
        st.set_index(idx);
        // The smallest pack that carries settings files, so their merge runs on real files.
        let (full_name, old, new) = candidates
            .into_iter()
            .take(25)
            .find_map(|(_, name, old, new)| {
                let origin = Origin::Package { source: "thunderstore".into(), full_name: name.clone() };
                let has_cfg = |v: &str| fetch_remote(&st, &origin, v).is_ok_and(|r| r.definition.config.iter().any(|f| f.path.ends_with(".cfg")));
                (has_cfg(&old) && has_cfg(&new)).then_some((name, old, new))
            })
            .expect("a small modpack with settings files and two versions");
        println!("modpack {full_name}: {old} -> {new}");

        let noop = |_: &str, _: &'static str, _: u64, _: Option<u64>| {};
        let origin = Origin::Package { source: "thunderstore".into(), full_name: full_name.clone() };
        let mut p = profile::create(&st.data_dir, &format!("Pack {}", crate::util::now())).unwrap();
        let base = Definition { format: modpack::FORMAT, community: COMMUNITY.into(), ..Default::default() };
        p.modpack = Some(PackLink { origin: origin.clone(), author: false, applied: String::new(), base, auto: true, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] });
        profile::save(&st.data_dir, &mut p).unwrap();
        let r_old = fetch_remote(&st, &origin, &old).unwrap();
        let report = apply(&st, &p.id, &r_old, None, &noop).unwrap();
        println!("applied {old}: problems {:?}", report.problems);
        let dir = profile_dir(&st, &p.id).unwrap();
        assert!(loader_present(&dir));

        let edited = r_old.definition.config.iter().filter(|f| f.path.ends_with(".cfg")).find_map(|f| {
            let path = crate::archive::safe_join(&dir, &f.path)?;
            let text = fs::read_to_string(&path).ok()?;
            let s = cfg::parse(&text).into_iter().find(|s| !s.entries.is_empty())?;
            let e = &s.entries[0];
            let value = if e.value.eq_ignore_ascii_case("true") { "false".to_string() } else if e.value.eq_ignore_ascii_case("false") { "true".to_string() } else { format!("{}1", e.value) };
            fs::write(&path, cfg::set(&text, &[(s.name.clone(), e.key.clone(), value.clone())])).ok()?;
            Some((path, s.name.clone(), e.key.clone(), value))
        });
        println!("edited setting: {edited:?}");

        let p = profile::load(&st.data_dir, &p.id).unwrap();
        let s = status(&st, &p, p.modpack.as_ref().unwrap());
        assert_eq!(s.error, None);
        for c in &s.plan.mods {
            println!("  {:?} {} {:?} -> {:?} enabled {:?} conflict {}", c.action, c.name, c.local, c.version, c.enabled, c.conflict);
        }
        for f in &s.plan.files {
            println!("  {:?} {} ({} settings, conflict {})", f.action, f.path, f.settings.len(), f.conflict);
        }
        let r_new = fetch_remote(&st, &origin, &new).unwrap();
        let report = apply(&st, &p.id, &r_new, Some(&s.choices), &noop).unwrap();
        println!("applied {new}: problems {:?}", report.problems);
        let p = profile::load(&st.data_dir, &p.id).unwrap();
        assert_eq!(p.modpack.as_ref().unwrap().applied, new);
        let have: HashMap<String, &str> = p.mods.iter().map(|m| (m.full_name.to_lowercase(), m.version.as_str())).collect();
        for m in &r_new.definition.mods {
            let offered = st.index("thunderstore").and_then(|i| i.get(&m.name).map(|pkg| pkg.versions.iter().any(|v| *v.number == m.version))).unwrap_or(false);
            let got = have.get(&m.name.to_lowercase()).copied();
            if offered && is_loader(&m.name) {
                assert!(got.is_some_and(|v| index::version_key(v) >= index::version_key(&m.version)), "{} at {got:?}, not older than the pinned {}", m.name, m.version);
            } else if offered {
                assert_eq!(got, Some(m.version.as_str()), "{} at the pinned version", m.name);
            }
        }
        if let Some((path, section, key, value)) = edited {
            let changed_by_pack = s.plan.files.iter().flat_map(|f| &f.settings).any(|x| x.section == section && x.key == key);
            let now = cfg::get(&fs::read_to_string(path).unwrap(), &section, &key);
            println!("edited setting after the update: {now:?} (pack changed it too: {changed_by_pack})");
            if !changed_by_pack {
                assert_eq!(now.as_deref(), Some(value.as_str()), "the subscriber's edit is kept");
            }
        }
        let again = status(&st, &p, p.modpack.as_ref().unwrap());
        assert!(again.plan.mods.is_empty() && again.plan.files.is_empty(), "nothing left: {:?}", again.plan);
        fs::write(dir.join("valheim-autotest.txt"), "Test profile made by the Strata modpack live test.\n").unwrap();
        println!("profile folder: {}", dir.display());
    }
}
