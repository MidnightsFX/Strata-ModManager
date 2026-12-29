//! Modpacks of these games: settings files are the ones in the loader's settings folder,
//! installed mods are known by their Thunderstore name or Nexus id, and a Thunderstore modpack
//! package can be followed like a Mod Host modpack.

use super::commands::{ensure_indexes, fetch_items, haves, install_fetched, loader_item, nexus_fetch, nexus_game, nexus_install_into, nexus_source, profile_dir, NexusFile};
use super::install::{self, route, Dest};
use super::loader::{ModLoader, Mods};
use super::profile::{self, InstalledMod};
use super::{process, scan, BepGame, BepState};
use crate::common::mods::{InstalledBy, ModRef, ProgressFn};
use crate::context::Core;
use crate::files::{rel, walk};
use crate::modpack::engine::{self, Commit, Cx, Job, Outcome, PackGame, SnapshotMods};
use crate::modpack::*;
use crate::sources::index::{split_dependency, version_key, Index};
use crate::sources::pending::Pending;
use crate::sources::resolve::{self, PlanItem, Request};
use crate::sources::{nexus, packages, Acquire, ModSource, SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::{Ctx, Res};
use memchr::memmem;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;
use std::sync::Arc;

pub fn local_mods(mods: &[InstalledMod]) -> Vec<LocalMod> {
    mods.iter()
        .map(|m| LocalMod {
            key: m.pack_key(),
            name: m.full_name.clone(),
            label: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()),
            version: m.version.clone(),
            file: m.nexus.as_ref().map(|n| n.file_id.to_string()),
            enabled: m.enabled,
            from_source: m.from_source(),
        })
        .collect()
}

/// Old loader packs stop starting the game after a game update, while new ones still run old
/// plugins, so a modpack never puts a loader older than `newest` in place.
pub fn keep_loader_current(l: &ModLoader, plan: &mut Plan, newest: &str) {
    let floor = version_key(newest);
    plan.mods.retain_mut(|c| match &c.version {
        Some(v) if l.is_loader(&c.key) && version_key(v) < floor => {
            let current = c.local.as_deref().is_some_and(|l| version_key(l) >= floor);
            c.version = (!current).then(|| newest.to_string());
            c.version.is_some() || c.enabled.is_some()
        }
        _ => true,
    });
}

/// Why a mod cannot be in a modpack, if it cannot.
pub fn unshareable(m: &InstalledMod, sources: &[SourceConfig]) -> Option<&'static str> {
    if m.linked_path.is_some() {
        Some("It is kept in step with a folder on this computer.")
    } else if m.source == "local" {
        Some("It was installed from a file, so others could not download it.")
    } else if m.source == NEXUS && m.nexus.is_none() {
        Some("Strata does not know its Nexus Mods file.")
    } else if !RESERVED.contains(&m.source.as_str()) && !sources.iter().any(|s| s.id == m.source) {
        Some("Its mod source is no longer one of yours.")
    } else {
        None
    }
}

/// The profile's mods as a modpack names them, with the custom sources they come from.
pub fn snapshot_mods(mods: &[InstalledMod], sources: &[SourceConfig]) -> SnapshotMods {
    let mut out = SnapshotMods::default();
    for m in mods {
        if unshareable(m, sources).is_some() {
            out.unshareable.push((m.pack_key(), m.display_name.clone().unwrap_or_else(|| m.full_name.clone())));
            continue;
        }
        let builtin = RESERVED.contains(&m.source.as_str());
        if let Some(s) = sources.iter().find(|s| !builtin && s.id == m.source && !out.sources.iter().any(|x| x.id == s.id)) {
            out.sources.push(PackSource { id: s.id.clone(), name: s.name.clone(), listing_url: s.listing_url.clone(), api_base: s.api_base.clone() });
        }
        let entry = PackMod { source: m.source.clone(), version: m.version.clone(), enabled: m.enabled, name: m.display_name.clone(), ..Default::default() };
        out.mods.push(match &m.nexus {
            Some(n) => PackMod { id: n.mod_id.to_string(), file: Some(n.file_id.to_string()), folder: Some(m.full_name.clone()), ..entry },
            None => PackMod { id: m.full_name.clone(), ..entry },
        });
    }
    out
}

/// The profile's mods for choosing what to share, the ones put in by hand last.
pub fn share_mods(st: &BepState, profile: &str) -> Res<Vec<ShareMod>> {
    let sources = st.all_sources().into_iter().map(|(s, _)| s).collect::<Vec<_>>();
    let p = profile::load(&st.data_dir, profile)?;
    let scan = scan::scan(st.def.loader, &profile_dir(st, profile)?, &p).mods;
    let shown = |m: &InstalledMod| match scan.iter().find(|r| r.key == m.full_name) {
        Some(r) => r.name.clone(),
        None => m.full_name.rsplit_once('-').map_or(m.full_name.as_str(), |(_, n)| n).replace('_', " "),
    };
    let mut out: Vec<ShareMod> = p.mods.iter().map(|m| ShareMod { key: m.pack_key(), name: shown(m), version: m.version.clone(), unshareable: unshareable(m, &sources), needed_by: vec![] }).collect();
    let by_hand = scan.iter().filter(|m| m.installed_by == InstalledBy::User);
    out.extend(by_hand.map(|m| ShareMod { key: m.key.clone(), name: m.name.clone(), version: m.version.clone().unwrap_or_default(), unshareable: Some("It was put in the profile's folder by hand, so others could not download it."), needed_by: vec![] }));
    Ok(out)
}

/// The definition a Thunderstore-style modpack package stands for: its dependencies at the
/// versions it names, itself, and the config files it carries (returned with their contents).
pub fn from_package(g: &BepGame, dir: &Path, source: &SourceConfig, full_name: &str, version: &str) -> Res<(Definition, Blobs)> {
    let manifest = scan::read_manifest(&dir.join("manifest.json")).ok_or_else(|| format!("{full_name} has no manifest.json"))?;
    let mut d = Definition { community: g.community().to_string(), ..Default::default() };
    if ![THUNDERSTORE, HEXIUM].contains(&source.id.as_str()) {
        d.sources.push(PackSource { id: source.id.clone(), name: source.name.clone(), listing_url: source.listing_url.clone(), api_base: source.api_base.clone() });
    }
    let mut seen = HashSet::new();
    let deps = manifest.dependencies.iter().filter_map(|dep| split_dependency(dep));
    for (name, v) in deps.chain([(full_name, version)]) {
        if seen.insert(name.to_lowercase()) {
            d.mods.push(PackMod { source: source.id.clone(), id: name.to_string(), version: v.to_string(), enabled: true, ..Default::default() });
        }
    }
    let mut blobs = Vec::new();
    for f in walk(dir) {
        let Dest::Config(path) = route(g.def.loader, &rel(dir, &f), full_name) else { continue };
        if !engine::is_config_path(g, &path) || fs::metadata(&f).map_or(true, |m| m.len() > MAX_FILE) {
            continue;
        }
        let bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.push((sha, bytes));
    }
    d.config.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((d, blobs))
}

/// Each mod's direct dependencies (lowercase names): for the modpack's mods those of the
/// version it names (from the indexes), for others those of the installed version.
fn needs(st: &BepState, id: &str, remote: &Definition) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let indexes = st.indexes();
    for m in remote.mods.iter().filter(|m| m.kind() == Kind::Package) {
        if let Some((idx, pkg)) = indexes.iter().find_map(|i| i.get(&m.id).map(|p| (i, p))) {
            let v = pkg.versions.iter().find(|v| *v.number == m.version).unwrap_or(&pkg.versions[0]);
            out.insert(m.id.to_lowercase(), v.deps.iter().map(|(id, _)| idx.name(*id).to_lowercase()).collect());
        }
    }
    let (Ok(p), Ok(dir)) = (profile::load(&st.data_dir, id), profile_dir(st, id)) else { return out };
    for row in scan::scan(st.def.loader, &dir, &p).mods.into_iter().filter(|m| m.installed_by == InstalledBy::Strata) {
        let deps = row.dependencies.iter().filter(|d| d.version.is_some()).map(|d| d.key.to_lowercase()).collect();
        out.entry(row.package.to_lowercase()).or_insert(deps);
    }
    out
}

/// Which settings files name a mod that made them and is not in the profile's folder, on or off.
fn leftovers(l: &ModLoader, dir: &Path, files: &[(String, String)]) -> HashSet<String> {
    let owner = |text: &str| text.trim_start_matches('\u{feff}').lines().take(4).find_map(|line| line.strip_prefix(l.mods.owner_line())).map(|id| id.trim().to_string());
    let mut owned: Vec<(&String, String)> = files.iter().filter_map(|(path, text)| Some((path, owner(text).filter(|id| !id.is_empty())?))).collect();
    let root = dir.join(l.root);
    match l.mods {
        Mods::Lua => owned.retain(|(_, id)| !l.is_loader(id) && !l.mod_routes.iter().any(|r| root.join(r).join(id).is_dir())),
        Mods::Dlls => {
            let is_dll = |f: &PathBuf| [".dll", ".dll.old"].iter().any(|e| f.to_string_lossy().to_lowercase().ends_with(e));
            let mut dlls: Vec<PathBuf> = l.routes.iter().flat_map(|r| walk(&root.join(r))).filter(is_dll).collect();
            // Some mods carry hundreds of MB of assets in their DLL: with those last, most searches end before them.
            dlls.sort_by_cached_key(|f| fs::metadata(f).map_or(0, |m| m.len()));
            // A DLL holds its GUID as UTF-8 in the plugin's attribute, or as UTF-16 where code uses it.
            let holds = |dll: &[u8], id: &str| memmem::find(dll, id.as_bytes()).is_some() || memmem::find(dll, &id.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()).is_some();
            for f in dlls {
                if owned.is_empty() {
                    break;
                }
                // One that cannot be read could be the owner of any of them.
                let Ok(dll) = fs::read(&f) else { return HashSet::new() };
                owned = owned.into_par_iter().filter(|(_, id)| !holds(&dll, id)).collect();
            }
        }
    }
    owned.into_iter().map(|(path, _)| path.clone()).collect()
}

/// The index of a modpack package's source, which must still list it.
fn package_index(st: &BepState, source: &str, full_name: &str) -> Res<Arc<Index>> {
    ensure_indexes(st);
    let idx = st.index(source).ok_or_else(|| format!("The source of {full_name} is turned off or could not be loaded."))?;
    match idx.get(full_name) {
        Some(_) => Ok(idx),
        None => Err(format!("{full_name} is no longer on {}.", idx.source.name)),
    }
}

/// What a revision's downloads left for [`PackGame::commit`].
pub struct Fetched {
    items: Vec<PlanItem>,
    files: Vec<Res<PathBuf>>,
    /// (key, file) for Nexus mods.
    nexus: Vec<(String, Res<NexusFile>)>,
}

impl PackGame for BepGame {
    type State = BepState;
    type Fetched = Fetched;

    fn state<'a>(&self, app: &'a Core) -> &'a BepState {
        self.st(app)
    }

    fn community(&self) -> &'static str {
        self.def.community()
    }

    fn title(&self) -> &'static str {
        self.def.name()
    }

    fn data_dir<'a>(&self, st: &'a BepState) -> &'a Path {
        &st.data_dir
    }

    fn lock<'a>(&self, st: &'a BepState) -> OpsGuard<'a> {
        st.lock_ops()
    }

    fn kinds(&self) -> &'static [Kind] {
        match self.def.game.nexus() {
            Some(_) => &[Kind::Package, Kind::Nexus],
            None => &[Kind::Package],
        }
    }

    fn config_root(&self) -> &'static str {
        self.def.loader.config_dir
    }

    fn files_dir(&self, cx: &Cx<BepState>, profile: &str) -> Res<PathBuf> {
        profile_dir(cx.st, profile)
    }

    fn config_rule(&self, path: &str) -> bool {
        crate::common::config::is_config(Path::new(path))
    }

    fn local_mods(&self, cx: &Cx<BepState>, profile: &str, _members: &HashSet<String>) -> Res<Vec<LocalMod>> {
        Ok(local_mods(&profile::load(&cx.st.data_dir, profile)?.mods))
    }

    fn needs(&self, cx: &Cx<BepState>, profile: &str, remote: &Definition) -> HashMap<String, Vec<String>> {
        ensure_indexes(cx.st);
        needs(cx.st, profile, remote)
    }

    fn is_loader(&self, name: &str) -> bool {
        self.def.loader.is_loader(name)
    }

    fn adjust_plan(&self, cx: &Cx<BepState>, plan: &mut Plan) {
        if let Some(newest) = cx.st.indexes().iter().find_map(|i| i.get(self.def.pack)).map(|pkg| pkg.versions[0].number.to_string()) {
            keep_loader_current(self.def.loader, plan, &newest);
        }
    }

    fn leftovers(&self, cx: &Cx<BepState>, profile: &str, files: &[(String, String)]) -> Res<HashSet<String>> {
        Ok(leftovers(self.def.loader, &profile_dir(cx.st, profile)?, files))
    }

    fn snapshot_mods(&self, cx: &Cx<BepState>, profile: &str) -> Res<SnapshotMods> {
        Ok(snapshot_mods(&profile::load(&cx.st.data_dir, profile)?.mods, &self.sources(cx, true)))
    }

    fn share_mods(&self, cx: &Cx<BepState>, profile: &str) -> Res<Vec<ShareMod>> {
        share_mods(cx.st, profile)
    }

    fn fetch(&self, cx: &Cx<BepState>, profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<Fetched> {
        let (st, l) = (cx.st, self.def.loader);
        ensure_indexes(st);
        let p = profile::load(&st.data_dir, profile)?;
        let dir = profile_dir(st, profile)?;
        let (sources, indexes) = (st.sources(), st.indexes());
        let nexus_off = st.settings().disabled_sources.iter().any(|s| s == NEXUS);
        let mut requests: Vec<Request> = Vec::new();
        let mut from_nexus: Vec<&PackMod> = Vec::new();
        for m in &job.installs {
            if m.kind() == Kind::Nexus {
                if nexus_off {
                    out.fail(m.key(), format!("{}: its mod source is turned off", m.label()));
                } else {
                    from_nexus.push(m);
                }
                continue;
            }
            let Some(source) = local_source(job.remote, &m.source, &sources) else {
                let off = local_source(job.remote, &m.source, &self.sources(cx, true)).is_some();
                out.fail(m.key(), format!("{}: its mod source is {}", m.label(), if off { "turned off" } else { "not one of yours" }));
                continue;
            };
            let offered = indexes.iter().find(|i| i.source.id == source).and_then(|i| i.get(&m.id)).map(|pkg| pkg.versions.iter().any(|x| *x.number == m.version));
            let version = if offered == Some(false) {
                out.problems.push(format!("{} {} is no longer offered, so the newest version is installed instead", m.label(), m.version));
                None
            } else {
                Some(m.version.clone())
            };
            requests.push(Request { source, full_name: m.id.clone(), version });
        }

        let mut have = haves(&p);
        for k in &job.removals {
            have.remove(k);
        }
        // A modpack package depends on every mod in it; installed with its dependencies it would
        // bring back the ones the subscriber removed or declined.
        let pack_itself = match job.origin {
            Origin::Package { full_name, .. } => requests.iter().position(|q| q.full_name.eq_ignore_ascii_case(full_name)).map(|i| requests.remove(i)),
            Origin::Modhost(_) | Origin::Code { .. } => None,
        };
        let mut items = resolve::plan(&indexes, &have, l.resolver((l.present)(&dir)), &requests);
        if let Some(q) = pack_itself {
            let one = resolve::plan(&indexes, &have, l.resolver(true), std::slice::from_ref(&q));
            items.items.extend(one.items.into_iter().filter(|i| i.reason == resolve::Reason::Requested));
            let own = |m: &String| m.eq_ignore_ascii_case(&q.full_name) || m.to_lowercase().starts_with(&format!("{}-", q.full_name.to_lowercase()));
            items.missing.extend(one.missing.into_iter().filter(own));
            requests.push(q);
        }
        out.problems.extend(items.missing.iter().map(|m| format!("{m}: not in any source")));
        for req in requests.iter().filter(|q| !items.items.iter().any(|i| i.full_name.eq_ignore_ascii_case(&q.full_name))) {
            out.failed.insert(req.full_name.to_lowercase());
        }
        if !(l.present)(&dir) && !items.items.iter().any(|i| l.is_loader(&i.full_name)) {
            items.items.insert(0, loader_item(st)?);
        }
        let files = fetch_items(st, &items.items, progress)?;
        let mut nexus = Vec::new();
        for m in from_nexus {
            let (Ok(mod_id), Some(Ok(file_id))) = (m.id.parse::<u64>(), m.file.as_deref().map(str::parse::<u64>)) else { continue };
            let file = ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string()));
            let pending = match nexus_source(st)?.acquire(&file) {
                Ok(Acquire::Download { url }) => {
                    nexus.push((m.key(), nexus_fetch(st, mod_id, file_id, &url, progress)));
                    continue;
                }
                Ok(Acquire::Pending(p)) => p,
                _ => Pending { mod_ref: file, name: String::new(), page_url: nexus::manager_download_page(nexus_game(st)?.domain, mod_id, file_id), file_name: None, hash: None },
            };
            out.pending.push(Pending { name: m.label().to_string(), ..pending });
            out.failed.insert(m.key());
        }
        Ok(Fetched { items: items.items, files, nexus })
    }

    fn commit(&self, cx: &Cx<BepState>, profile: &str, work: Commit<Fetched>, out: &mut Outcome, progress: ProgressFn) -> Res<()> {
        let (st, l) = (cx.st, self.def.loader);
        let dir = profile_dir(st, profile)?;
        process::ensure_profile_free(l, &dir)?;
        let mut p = profile::load(&st.data_dir, profile)?;
        for key in work.removals {
            let Some(i) = p.mods.iter().position(|m| m.pack_key() == key) else { continue };
            match install::uninstall(l, &dir, &p.mods[i]) {
                Ok(()) => {
                    p.mods.remove(i);
                }
                Err(e) => out.fail(key, e),
            }
        }
        profile::save(&st.data_dir, &mut p)?;
        let Fetched { items, files, nexus } = work.fetched;
        for (name, e) in install_fetched(st, &dir, &mut p, &items, files, progress)? {
            out.fail(name.to_lowercase(), format!("{name}: {e}"));
        }
        for (key, f) in nexus {
            if let Err(e) = f.and_then(|f| nexus_install_into(st, &dir, &mut p, f)) {
                out.fail(key, e);
            }
        }
        for (key, on) in work.toggles {
            if out.failed.contains(&key) {
                continue;
            }
            let Some(m) = p.mods.iter_mut().find(|m| m.pack_key() == key) else { continue };
            if m.enabled != on {
                match install::set_enabled(l, &dir, m, on) {
                    Ok(()) => m.enabled = on,
                    Err(e) => out.fail(key, e),
                }
            }
        }
        profile::save(&st.data_dir, &mut p)
    }

    fn in_use(&self, cx: &Cx<BepState>, profile: &str) -> Option<String> {
        if !profile_dir(cx.st, profile).is_ok_and(|d| process::profile_in_use(self.def.loader, &d)) {
            return None;
        }
        let game = self.def.name();
        if self.def.server.is_none() {
            return Some(game.into());
        }
        // The open log shows that one of them runs with the profile, not which.
        Some(match (process::game_running(self.def), process::server_running(self.def)) {
            (true, false) => game.into(),
            (false, true) => format!("{game} Dedicated Server"),
            _ => format!("{game} or {game} Dedicated Server"),
        })
    }

    fn create_profile(&self, cx: &Cx<BepState>, name: &str, _env: &BTreeMap<String, String>) -> Res<String> {
        Ok(profile::create(self.def.loader, &cx.st.data_dir, name)?.header.id)
    }

    fn sources(&self, cx: &Cx<BepState>, all: bool) -> Vec<SourceConfig> {
        match all {
            true => cx.st.all_sources().into_iter().map(|(s, _)| s).collect(),
            false => cx.st.sources(),
        }
    }

    fn source_servers(&self, cx: &Cx<BepState>) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (c, on) in cx.st.all_sources() {
            let server = c.api_base.trim_end_matches('/').to_string();
            if on && ![THUNDERSTORE, HEXIUM].contains(&c.id.as_str()) && !out.iter().any(|(s, _)| s.eq_ignore_ascii_case(&server)) {
                out.push((server, c.name));
            }
        }
        out
    }

    fn latest_package(&self, cx: &Cx<BepState>, source: &str, full_name: &str) -> Res<String> {
        let idx = package_index(cx.st, source, full_name)?;
        Ok(idx.get(full_name).map(|pkg| pkg.versions[0].number.to_string()).unwrap_or_default())
    }

    fn package_revision(&self, cx: &Cx<BepState>, source: &str, full_name: &str, version: &str) -> Res<(Definition, Blobs)> {
        let idx = package_index(cx.st, source, full_name)?;
        let pkg = idx.get(full_name).ok_or_else(|| format!("{full_name} is no longer on {}.", idx.source.name))?;
        let v = pkg.versions.iter().find(|v| *v.number == *version).ok_or_else(|| format!("{full_name} {version} is no longer offered."))?;
        let dir = packages::fetch(&cx.st.data_dir, source, full_name, version, &idx.download_url(pkg, v), |_, _| {})?;
        from_package(self, &dir, &idx.source, idx.full_name(pkg), version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::bepinex::loader::BEPINEX;
    use crate::games::valheim::game;
    use crate::formats::ini::Dialect;

    fn plan(base: &Definition, remote: &Definition, local: &[InstalledMod], needs: &HashMap<String, Vec<String>>, texts: &Texts, mirror: bool) -> Plan {
        crate::modpack::plan(base, remote, &local_mods(local), needs, texts, mirror, |n| BEPINEX.is_loader(n))
    }

    fn check(d: &Definition, community: &str) -> Res<()> {
        crate::modpack::check(d, community, |p| engine::is_config_path(&game(), p))
    }

    fn snapshot(dir: &Path, mods: &[InstalledMod], sources: &[SourceConfig], exclude_mods: &[String], exclude_files: &[String], exclude_settings: &[SettingRef]) -> Res<Snapshot> {
        engine::snapshot_of(&game(), dir, snapshot_mods(mods, sources), BTreeMap::new(), exclude_mods, exclude_files, exclude_settings)
    }

    fn r(name: &str, version: &str, enabled: bool) -> PackMod {
        PackMod { source: THUNDERSTORE.into(), id: name.into(), version: version.into(), enabled, ..Default::default() }
    }

    fn def(mods: &[PackMod]) -> Definition {
        Definition { community: "valheim".into(), mods: mods.to_vec(), ..Default::default() }
    }

    fn have(name: &str, version: &str, enabled: bool) -> InstalledMod {
        InstalledMod { full_name: name.into(), version: version.into(), source: THUNDERSTORE.into(), enabled, ..Default::default() }
    }

    /// (key, action, version, enabled, conflict, default_on)
    type Row = (String, ModAction, Option<String>, Option<bool>, bool, bool);

    fn mod_plan(base: &[PackMod], remote: &[PackMod], local: &[InstalledMod], mirror: bool) -> Vec<Row> {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty, dialect: &Dialect::of };
        plan(&def(base), &def(remote), local, &HashMap::new(), &texts, mirror)
            .mods
            .into_iter()
            .map(|c| (c.key, c.action, c.version, c.enabled, c.conflict, c.default_on))
            .collect()
    }

    fn row(key: &str, action: ModAction, version: Option<&str>, enabled: Option<bool>, conflict: bool) -> Row {
        (key.into(), action, version.map(str::to_string), enabled, conflict, action != ModAction::Reinstall)
    }

    #[test]
    fn mod_rules() {
        use ModAction::*;
        let a1 = r("O-A", "1.0.0", true);
        let a2 = r("O-A", "2.0.0", true);
        let a1_off = r("O-A", "1.0.0", false);
        let la = |v: &str, on: bool| have("O-A", v, on);
        type Case = (&'static str, Vec<PackMod>, Vec<PackMod>, Vec<InstalledMod>, Vec<Row>);
        // (name, base, remote, local, changes)
        let cases: Vec<Case> = vec![
            ("subscriber's own mod", vec![], vec![], vec![la("1.0.0", true)], vec![]),
            ("new in the pack", vec![], vec![a1_off.clone()], vec![], vec![row("o-a", Install, Some("1.0.0"), Some(false), false)]),
            ("first contact: the pack wins", vec![], vec![a2.clone()], vec![la("1.0.0", false)], vec![row("o-a", Adopt, Some("2.0.0"), Some(true), false)]),
            ("first contact, already equal", vec![], vec![a1.clone()], vec![la("1.0.0", true)], vec![]),
            ("dropped by the pack", vec![a1.clone()], vec![], vec![la("1.0.0", true)], vec![row("o-a", Remove, None, None, false)]),
            ("dropped, subscriber removed it too", vec![a1.clone()], vec![], vec![], vec![]),
            ("removed by the subscriber, unchanged", vec![a1.clone()], vec![a1.clone()], vec![], vec![]),
            ("removed by the subscriber, updated", vec![a1.clone()], vec![a2.clone()], vec![], vec![row("o-a", Reinstall, Some("2.0.0"), Some(true), false)]),
            ("updated by the pack", vec![a1.clone()], vec![a2.clone()], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, false)]),
            ("subscriber pinned another version", vec![a1.clone()], vec![a1.clone()], vec![la("0.9.0", true)], vec![]),
            ("both moved it to the same version", vec![a1.clone()], vec![a2.clone()], vec![la("2.0.0", true)], vec![]),
            ("both moved it apart", vec![a1.clone()], vec![a2.clone()], vec![la("0.9.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, true)]),
            ("switched off by the pack", vec![a1.clone()], vec![a1_off.clone()], vec![la("1.0.0", true)], vec![row("o-a", Toggle, None, Some(false), false)]),
            ("switched off by the subscriber", vec![a1.clone()], vec![a1.clone()], vec![la("1.0.0", false)], vec![]),
            ("updated and switched off", vec![a1.clone()], vec![r("O-A", "2.0.0", false)], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), Some(false), false)]),
        ];
        for (name, base, remote, local, want) in cases {
            assert_eq!(mod_plan(&base, &remote, &local, false), want, "{name}");
        }
    }

    #[test]
    fn local_linked_loader_and_needed_mods_are_left_alone() {
        let mut local_copy = have("O-A", "0.1.0", true);
        local_copy.source = "local".into();
        let mut linked = have("O-B", "0.1.0", true);
        linked.linked_path = Some("C:/build".into());
        let loader = have("denikson-BepInExPack_Valheim", "5.4.0", true);
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("denikson-BepInExPack_Valheim", "5.4.0", true), r("O-Lib", "1.0.0", true)];
        let remote = [r("O-A", "2.0.0", true), r("O-B", "1.0.0", false), r("denikson-BepInExPack_Valheim", "5.4.1", false)];
        let lib = have("O-Lib", "1.0.0", true);
        let mine = have("Me-Mine", "1.0.0", true);
        let needs = HashMap::from([("me-mine".to_string(), vec!["o-lib".to_string()])]);
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty, dialect: &Dialect::of };
        let p = plan(&def(&base), &def(&remote), &[local_copy, linked, loader, lib, mine], &needs, &texts, false);
        let got: Vec<(&str, ModAction, Option<&str>, Option<bool>)> = p.mods.iter().map(|c| (c.key.as_str(), c.action, c.version.as_deref(), c.enabled)).collect();
        assert_eq!(got, [("denikson-bepinexpack_valheim", ModAction::Update, Some("5.4.1"), None)], "the loader is updated but never switched off; O-Lib is still needed");
    }

    #[test]
    fn an_old_pinned_loader_is_not_put_in_place() {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty, dialect: &Dialect::of };
        let remote = def(&[r("denikson-BepInExPack_Valheim", "5.4.2202", true), r("O-A", "1.0.0", true)]);
        let versions = |local: &[InstalledMod]| {
            let mut p = plan(&def(&[]), &remote, local, &HashMap::new(), &texts, false);
            keep_loader_current(&BEPINEX, &mut p, "5.4.2360");
            p.mods.iter().map(|c| (c.key.clone(), c.version.clone())).collect::<Vec<_>>()
        };
        let a = ("o-a".to_string(), Some("1.0.0".to_string()));
        let loader = |v: &str| ("denikson-bepinexpack_valheim".to_string(), Some(v.to_string()));
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2360", true)]), std::slice::from_ref(&a), "the newest stays");
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2100", true)]), [loader("5.4.2360"), a.clone()], "an older one goes to the newest");
        assert_eq!(versions(&[]), [loader("5.4.2360"), a], "a new profile gets the newest");
    }

    #[test]
    fn mirror_matches_the_pack() {
        use ModAction::*;
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)];
        let remote = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)];
        let local = [have("O-A", "0.9.0", false), have("Me-Mine", "1.0.0", true)];
        let got = mod_plan(&base, &remote, &local, true);
        assert_eq!(
            got,
            [row("o-a", Update, Some("1.0.0"), Some(true), false), row("o-b", Install, Some("1.0.0"), Some(true), false), row("o-c", Install, Some("1.0.0"), Some(true), false), row("me-mine", Remove, None, None, false)]
        );
    }

    #[test]
    fn nexus_mods_are_known_by_id() {
        let mut n1 = r("Better UI", "2.0", true);
        n1.source = NEXUS.into();
        n1.folder = Some(std::mem::replace(&mut n1.id, "189".into()));
        n1.file = Some("1".into());
        let mut n2 = n1.clone();
        n2.folder = Some("BetterUI_Renamed".into());
        n2.file = Some("2".into());
        n2.version = "2.1".into();
        let mut l = have("Better UI", "2.0", true);
        l.source = NEXUS.into();
        l.nexus = Some(profile::NexusRef { mod_id: 189, file_id: 1 });
        assert_eq!(mod_plan(&[n1], &[n2], &[l], false), [row("nexus:189", ModAction::Update, Some("2.1"), None, false)]);
    }

    #[test]
    fn a_format_1_base_still_matches_its_revision() {
        let v1 = r#"{"format":1,"community":"valheim","sources":[],"mods":[{"source":"thunderstore","name":"O-A","version":"1.0.0","enabled":true},{"source":"nexus","name":"BetterUI","version":"2.1","enabled":false,"mod_id":189,"file_id":4511}],"config":[]}"#;
        let revision: Definition = serde_json::from_str(v1).unwrap();
        let stored: Definition = serde_json::from_str(&serde_json::to_string(&revision).unwrap()).unwrap();
        let mut nexus = have("BetterUI", "2.1", false);
        nexus.source = NEXUS.into();
        nexus.nexus = Some(profile::NexusRef { mod_id: 189, file_id: 4511 });
        assert_eq!(mod_plan(&stored.mods, &revision.mods, &[have("O-A", "1.0.0", true), nexus], false), []);
    }

    const B: &str = "[General]\r\n# Setting type: Int32\r\n# Default value: 5\r\nA = 1\r\n# Default value: 5\r\nB = 1\r\n# Default value: 5\r\nC = 1\r\n# Default value: 5\r\nD = 1\r\n";

    fn settings(base: Option<&str>, remote: &str, local: &str) -> Vec<(String, Option<String>, String, bool)> {
        merge_settings(Dialect::Cfg, "BepInEx/config/x.cfg", base, remote, local).into_iter().map(|s| (s.key, s.local, s.value, s.conflict)).collect()
    }

    #[test]
    fn cfg_three_way() {
        // A: pack changed, subscriber not -> set. B: subscriber changed, pack not -> keep.
        // C: both changed differently -> conflict. D: both changed alike -> nothing.
        let remote = B.replace("A = 1", "A = 2").replace("C = 1", "C = 2").replace("D = 1", "D = 3.0") + "# Default value: 5\r\nE = 7\r\n";
        let local = B.replace("B = 1", "B = 9").replace("C = 1", "C = 9").replace("D = 1", "D = 3");
        let s = |k: &str, l: Option<&str>, v: &str, c: bool| (k.to_string(), l.map(str::to_string), v.to_string(), c);
        assert_eq!(settings(Some(B), &remote, &local), [s("A", Some("1"), "2", false), s("C", Some("9"), "2", true), s("E", None, "7", false)]);
        // A key new in the pack that the profile still has at its default is the pack's.
        let base_without_e = B;
        let local_e_default = format!("{B}# Default value: 5\r\nE = 5\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_default), [s("E", Some("5"), "7", false)]);
        let local_e_mine = format!("{B}# Default value: 5\r\nE = 6\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_mine), [s("E", Some("6"), "7", true)]);
        // First contact: every value the pack sets differently.
        assert_eq!(settings(None, &remote, &local), [s("A", Some("1"), "2", false), s("B", Some("9"), "1", false), s("C", Some("9"), "2", false), s("E", None, "7", false)]);
    }

    #[test]
    fn values_and_files_compare_by_meaning() {
        assert!(same_value("12.50", "12.5"));
        assert!(same_value(" True", "true"));
        assert!(same_value("Fatal,Error", "Fatal, Error"));
        assert!(!same_value("a", "b"));
        let reordered = "## Settings file was created by plugin X v1.2.4\n[B]\nb = 2\n[General]\nD = 1\nC = 1\nB = 1\nA = 1.0\n";
        let original = format!("## Settings file was created by plugin X v1.2.3\r\n{B}[B]\r\nb = 2\r\n");
        assert!(same_file(Dialect::of("BepInEx/config/x.cfg"), "BepInEx/config/x.cfg", &original, reordered));
        assert!(!same_file(Dialect::of("BepInEx/config/x.cfg"), "BepInEx/config/x.cfg", &original, &reordered.replace("b = 2", "b = 3")));
        assert!(same_file(Dialect::of("BepInEx/config/x.json"), "BepInEx/config/x.json", "{\"a\": 1, \"b\": [1,2]}", "\u{feff}{\"b\":[1,2],\"a\":1}"));
        assert!(same_file(Dialect::of("BepInEx/config/x.yml"), "BepInEx/config/x.yml", "a: 1\nb: x\n", "b: x\r\na: 1"));
        assert!(same_file(Dialect::of("BepInEx/config/x.txt"), "BepInEx/config/x.txt", "a\r\nb\r\n", "a\nb"));
        assert!(!same_file(Dialect::of("BepInEx/config/x.txt"), "BepInEx/config/x.txt", "a\nb", "a\nc"));
    }

    #[test]
    fn files_are_created_merged_or_replaced() {
        let sha = |s: &str| sha256_hex(s.as_bytes());
        let cref = |p: &str, t: &str| ConfigRef { path: p.into(), sha256: sha(t), size: t.len() as u64 };
        let (tb, tr) = ("a\n", "b\n");
        let blobs: HashMap<String, String> = [B, &B.replace("A = 1", "A = 2"), tb, tr].iter().map(|t| (sha(t), t.to_string())).collect();
        let base = Definition { config: vec![cref("BepInEx/config/x.cfg", B), cref("BepInEx/config/t.txt", tb), cref("BepInEx/config/u.txt", tb)], ..def(&[]) };
        let remote = Definition {
            config: vec![cref("BepInEx/config/x.cfg", &B.replace("A = 1", "A = 2")), cref("BepInEx/config/t.txt", tr), cref("BepInEx/config/u.txt", tr), cref("BepInEx/config/new.txt", tr)],
            ..def(&[])
        };
        let local: HashMap<String, String> = [("BepInEx/config/x.cfg", B), ("BepInEx/config/t.txt", "a\r\n"), ("BepInEx/config/u.txt", "mine\n")].iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
        let p = plan(&base, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local, dialect: &Dialect::of }, false);
        let got: Vec<(&str, FileAction, bool, usize)> = p.files.iter().map(|f| (f.path.as_str(), f.action, f.conflict, f.settings.len())).collect();
        assert_eq!(
            got,
            [
                ("BepInEx/config/x.cfg", FileAction::Settings, false, 1),
                ("BepInEx/config/t.txt", FileAction::Replace, false, 0),
                ("BepInEx/config/u.txt", FileAction::Replace, true, 0),
                ("BepInEx/config/new.txt", FileAction::Create, false, 0),
            ]
        );
        assert!(p.has_conflicts());
        assert_eq!(p.defaults().len(), 4);
        let unchanged = plan(&remote, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local, dialect: &Dialect::of }, false);
        assert_eq!(unchanged.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/new.txt"], "only the file the profile lacks");
    }

    #[test]
    fn failed_entries_keep_their_old_base() {
        let base = def(&[r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)]);
        let remote = def(&[r("O-A", "2.0.0", true), r("O-C", "1.0.0", true)]);
        let next = next_base(&base, &remote, &HashSet::from(["o-a".to_string(), "o-b".to_string(), "o-c".to_string()]), &HashSet::new(), false);
        let mut got: Vec<(String, String)> = next.mods.iter().map(|m| (m.id.clone(), m.version.clone())).collect();
        got.sort();
        assert_eq!(got, [("O-A".to_string(), "1.0.0".to_string()), ("O-B".to_string(), "1.0.0".to_string())]);
        assert_eq!(next_base(&base, &remote, &HashSet::new(), &HashSet::new(), false), remote);
    }

    #[test]
    fn definitions_are_checked() {
        let mut d = def(&[r("O-A", "1.0.0", true)]);
        assert!(check(&d, "valheim").is_ok());
        assert!(check(&d, "rimworld").is_err());
        d.config.push(ConfigRef { path: "BepInEx/config/../../x.cfg".into(), sha256: "a".repeat(64), size: 1 });
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/plugins/x.dll".into();
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/config/sub/x.cfg".into();
        assert!(check(&d, "valheim").is_ok());
        d.mods[0].source = "elsewhere".into();
        assert!(check(&d, "valheim").is_err());
        d.sources.push(PackSource { id: "elsewhere".into(), name: "E".into(), listing_url: "https://e.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://e.example".into() });
        assert!(check(&d, "valheim").is_ok());
        let mine = SourceConfig { id: "my-e".into(), name: "E".into(), listing_url: "https://E.example/c/valheim/api/v1/package-listing-index".into(), api_base: String::new() };
        assert_eq!(local_source(&d, "elsewhere", &[mine]).as_deref(), Some("my-e"));
        assert_eq!(local_source(&d, "elsewhere", &[]), None);
        assert_eq!(local_source(&d, "thunderstore", &[]).as_deref(), Some("thunderstore"));
    }

    #[test]
    fn a_package_stands_for_its_dependencies_and_config() {
        let dir = std::env::temp_dir().join(format!("strata-pack-pkg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config/sub")).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Pack","version_number":"1.2.0","dependencies":["denikson-BepInExPack_Valheim-5.4.2202","O-A-1.0.0","O-A-1.0.0"]}"#).unwrap();
        fs::write(dir.join("config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("config/sub/b.yml"), "y: 2\n").unwrap();
        fs::write(dir.join("config/skip.dll"), "no").unwrap();
        fs::write(dir.join("icon.png"), "png").unwrap();
        let ts = crate::sources::builtin("valheim").remove(0);
        let (d, blobs) = from_package(&game(), &dir, &ts, "Me-Pack", "1.2.0").unwrap();
        let mods: Vec<(&str, &str)> = d.mods.iter().map(|m| (m.id.as_str(), m.version.as_str())).collect();
        assert_eq!(mods, [("denikson-BepInExPack_Valheim", "5.4.2202"), ("O-A", "1.0.0"), ("Me-Pack", "1.2.0")]);
        assert_eq!(d.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.yml"]);
        assert_eq!(blobs.len(), 2);
        assert!(check(&d, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_games_loader_and_settings_folder_are_its_own() {
        let (v, h) = (crate::games::vrising::game(), crate::games::hades2::game());
        assert!(engine::is_config_path(&v, "BepInEx/config/a.cfg") && engine::is_config_path(&h, "ReturnOfModding/config/a.cfg"));
        assert!(!engine::is_config_path(&v, "ReturnOfModding/config/a.cfg") && !engine::is_config_path(&h, "BepInEx/config/a.cfg"));
        assert!(v.is_loader("BepInEx-BepInExPack_V_Rising") && !v.is_loader("Hell2Modding-Hell2Modding"));
        assert!(h.is_loader("Hell2Modding-Hell2Modding") && !h.is_loader("denikson-BepInExPack_Valheim"));
        assert_eq!((v.kinds(), h.kinds()), (&[Kind::Package, Kind::Nexus][..], &[Kind::Package][..]));

        let dir = std::env::temp_dir().join(format!("strata-pack-hades-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config/Me-Pack")).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Pack","version_number":"1.0.0","dependencies":["Hell2Modding-Hell2Modding-1.0.0"]}"#).unwrap();
        fs::write(dir.join("config/Me-Pack/a.cfg"), "[G]\nx = 1\n").unwrap();
        let ts = crate::sources::builtin(h.community()).remove(0);
        let (d, _) = from_package(&h, &dir, &ts, "Me-Pack", "1.0.0").unwrap();
        assert!(engine::check_for(&h, &d).is_ok());
        assert!(d.config.iter().all(|f| f.path.starts_with("ReturnOfModding/config/")) && d.config.len() == 1, "{:?}", d.config);
        fs::remove_dir_all(&dir).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(BEPINEX.config_dir)).unwrap();
        dir
    }

    #[test]
    fn a_snapshot_leaves_out_what_cannot_or_should_not_travel() {
        let dir = temp("snap");
        fs::create_dir_all(dir.join("BepInEx/config/sub")).unwrap();
        fs::write(dir.join("BepInEx/config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("BepInEx/config/sub/b.json"), "{}").unwrap();
        fs::write(dir.join("BepInEx/config/private.cfg"), "[G]\nwebhook = https://secret\n").unwrap();
        fs::write(dir.join("BepInEx/config/skip.dll"), "no").unwrap();
        let ours = SourceConfig { id: "ours".into(), name: "Ours".into(), listing_url: "https://o.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://o.example".into() };
        let mut nexus = have("BetterUI", "2.1", true);
        nexus.source = NEXUS.into();
        nexus.nexus = Some(profile::NexusRef { mod_id: 189, file_id: 4511 });
        let mut custom = have("Team-Thing", "1.0.0", false);
        custom.source = "ours".into();
        let mut local = have("Me-Build", "0.1.0", true);
        local.source = "local".into();
        let mut linked = have("Me-Linked", "0.1.0", true);
        linked.linked_path = Some("C:/src/Linked".into());
        let mut gone = have("X-Gone", "1.0.0", true);
        gone.source = "removed-source".into();
        let mods = [have("O-A", "1.0.0", true), custom, nexus, local, linked, gone, have("O-Excluded", "1.0.0", true)];
        let s = snapshot(&dir, &mods, &[ours], &["o-excluded".into()], &["BepInEx/config/private.cfg".into()], &[]).unwrap();
        let names: Vec<(&str, &str, bool)> = s.definition.mods.iter().map(|m| (m.source.as_str(), m.label(), m.enabled)).collect();
        assert_eq!(names, [("nexus", "BetterUI", true), ("thunderstore", "O-A", true), ("ours", "Team-Thing", false)]);
        assert_eq!((s.definition.mods[0].id.as_str(), s.definition.mods[0].file.as_deref()), ("189", Some("4511")));
        assert_eq!(s.definition.sources.iter().map(|x| x.listing_url.as_str()).collect::<Vec<_>>(), ["https://o.example/c/valheim/api/v1/package-listing-index/"]);
        assert_eq!(s.definition.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.json"]);
        assert_eq!(s.unshareable, ["Me-Build", "Me-Linked", "X-Gone"]);
        assert!(check(&s.definition, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn publishing_ignores_what_bepinex_rewrites() {
        let dir = temp("publish");
        let cfg_path = "BepInEx/config/x.cfg";
        let published = "## Settings file was created by plugin X v1.0.0\r\n\r\n[A]\r\n\r\n# Setting type: Single\r\n# Default value: 1\r\nRange = 12.50\r\n\r\n[B]\r\n\r\n# Default value: true\r\nOn = true\r\n";
        let rewritten = "## Settings file was created by plugin X v1.2.0\n\n[B]\n\n# Default value: true\nOn = True\n\n[A]\n\n# Default value: 1\nRange = 12.5\n\n# Setting type: Int32\n# Default value: 4\nNew = 4\n";
        let base_blobs: HashMap<String, String> = [(sha256_hex(published.as_bytes()), published.to_string()), (sha256_hex(b"{\"a\": 1}"), "{\"a\": 1}".to_string())].into_iter().collect();
        let base = Definition {
            mods: vec![r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)],
            config: vec![
                ConfigRef { path: cfg_path.into(), sha256: sha256_hex(published.as_bytes()), size: published.len() as u64 },
                ConfigRef { path: "BepInEx/config/gone.json".into(), sha256: sha256_hex(b"{\"a\": 1}"), size: 8 },
            ],
            ..def(&[])
        };
        let read = |sha: &str| base_blobs.get(sha).cloned();
        let mods = [have("O-A", "1.0.0", true), have("O-B", "1.0.0", true), have("O-C", "1.0.0", true)];
        fs::write(dir.join(cfg_path), rewritten).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 5\n").unwrap();
        let snap = snapshot(&dir, &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read, Dialect::of);
        assert_eq!(edits.mods, []);
        assert_eq!(edits.files, [FileEdit { path: "BepInEx/config/gone.json".into(), action: FileEditAction::Remove, settings: vec![] }]);
        assert_eq!(d.config, base.config[..1], "the rewrite keeps the published copy; the all-default file stays out");

        fs::write(dir.join(cfg_path), rewritten.replace("Range = 12.5", "Range = 20")).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 6\n").unwrap();
        let mods = [have("O-A", "1.1.0", true), have("O-B", "1.0.0", false), have("O-New", "2.0.0", true)];
        let snap = snapshot(&dir, &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read, Dialect::of);
        let setting = |s: &str, k: &str, from: Option<&str>, to: &str| SettingEdit { section: s.into(), key: k.into(), from: from.map(str::to_string), to: Some(to.into()) };
        assert_eq!(edits.files.iter().map(|f| (f.path.as_str(), f.action, f.settings.clone())).collect::<Vec<_>>(), [
            ("BepInEx/config/defaults.cfg", FileEditAction::Add, vec![setting("G", "Speed", None, "6")]),
            ("BepInEx/config/gone.json", FileEditAction::Remove, vec![]),
            ("BepInEx/config/x.cfg", FileEditAction::Change, vec![setting("A", "Range", Some("12.50"), "20")]),
        ]);
        assert_eq!(edits.new_files(), ["BepInEx/config/defaults.cfg"]);
        assert_eq!(d.config.len(), 2);
        assert_eq!(
            changelog(&edits, BEPINEX.config_dir, |p| p.ends_with("gone.json").then_some("the old list")),
            "- Updates O-A to 1.1.0\n- Turns O-B off\n- Removes O-C\n- Adds O-New 2.0.0\n- Adds the settings file defaults.cfg\n- Stops sharing the old list\n- Changes settings in x.cfg"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn excluded_settings_stay_private() {
        let dir = temp("settings");
        let path = "BepInEx/config/x.cfg";
        let text = |hook: &str| format!("[A]\n\n# Default value: 1\nRange = 5\n\n## Where to post.\n# Default value: \nWebhook = {hook}\n");
        let hook = [SettingRef { path: path.into(), section: "A".into(), key: "Webhook".into() }];
        let blob_text = |s: &Snapshot, sha: &str| s.blobs.get(sha).map(|b| String::from_utf8_lossy(b).into_owned());
        fs::write(dir.join(path), text("https://secret/1")).unwrap();
        let snap = snapshot(&dir, &[], &[], &[], &[], &hook).unwrap();
        let (base, edits) = to_publish(&def(&[]), &snap, |_| None, Dialect::of);
        let published = blob_text(&snap, &base.config[0].sha256).unwrap();
        assert_eq!(published, "[A]\n\n# Default value: 1\nRange = 5\n\n");
        assert_eq!(edits.files[0].settings.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["Range"]);

        fs::write(dir.join(path), text("https://secret/2")).unwrap();
        let snap = snapshot(&dir, &[], &[], &[], &[], &hook).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()), Dialect::of);
        assert!(edits.is_empty(), "a change to a private setting is not published: {edits:?}");

        let snap = snapshot(&dir, &[], &[], &[], &[], &[]).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()), Dialect::of);
        assert_eq!(edits.files[0].settings, [SettingEdit { section: "A".into(), key: "Webhook".into(), from: None, to: Some("https://secret/2".into()) }]);

        let local = text("https://mine");
        assert!(merge_settings(Dialect::Cfg, path, Some(&published), &published.replace("Range = 5", "Range = 6"), &local).iter().all(|c| c.key != "Webhook"), "a follower keeps their own value");
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod follow_tests {
    use super::*;
    use crate::common::bepinex::loader::BEPINEX;
    use crate::games::valheim::{game, BEP};
    use crate::formats::ini::{self, Dialect};
    use crate::games::{hades2, vrising};
    use crate::modpack::code::Shared;
    use crate::modpack::share;
    use crate::sources::index;
    use std::io::Write;

    pub(super) fn cx(st: &BepState) -> Cx<'_, BepState> {
        Cx { app: None, st }
    }

    pub(super) fn status(st: &BepState, p: &profile::Profile) -> PackStatus {
        engine::status(&game(), &cx(st), &p.header.id, p.header.modpack.as_ref().unwrap())
    }

    pub(super) fn fetch_remote(st: &BepState, origin: &Origin, revision: &str) -> Res<engine::Remote> {
        engine::fetch_remote(&game(), &cx(st), origin, revision)
    }

    pub(super) fn apply(st: &BepState, id: &str, remote: &engine::Remote, choices: Option<&HashMap<String, bool>>, progress: ProgressFn) -> Res<Outcome> {
        engine::apply(&game(), &cx(st), id, remote, choices, progress)
    }

    fn subscribe(st: &BepState, origin: Origin, name: &str, progress: ProgressFn) -> Res<(String, Outcome)> {
        engine::subscribe(&game(), &cx(st), origin, name, progress)
    }

    fn package(st: &BepState, full_name: &str, version: &str, deps: &[&str], files: &[(&str, &str)]) -> String {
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

    fn listing(st: &BepState, pack: &[(&str, Vec<&str>, &str)]) -> index::Index {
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

    fn mods(st: &BepState, id: &str) -> Vec<(String, String, bool)> {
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
        let st = BepState::new(&BEP, &root);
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
        assert!((BEPINEX.present)(&dir));

        // The subscriber turns O-A off, changes B and adds a mod of their own.
        let mut p = profile::load(&st.data_dir, &id).unwrap();
        let a = p.mods.iter_mut().find(|m| m.full_name == "O-A").unwrap();
        install::set_enabled(&BEPINEX, &dir, a, false).unwrap();
        a.enabled = false;
        profile::save(&st.data_dir, &mut p).unwrap();
        fs::write(&cfg_path, ini::set(Dialect::Cfg, r1.2, &[("G".into(), "B".into(), "9".into())])).unwrap();
        let mine = resolve::plan(&st.indexes(), &haves(&p), BEPINEX.resolver(true), &[Request { source: "test".into(), full_name: "Me-Mine".into(), version: None }]);
        assert!(crate::common::bepinex::commands::install_into(&st, &id, &mine.items, &noop).unwrap().is_empty());

        st.set_index(listing(&st, &[r2.clone(), r1.clone()]));
        let p = profile::load(&st.data_dir, &id).unwrap();
        let s = status(&st, &p);
        assert_eq!(s.error, None);
        assert_eq!(s.latest.as_deref(), Some("2.0.0"));
        let changes: Vec<(&str, ModAction)> = s.plan.mods.iter().map(|c| (c.key.as_str(), c.action)).collect();
        assert_eq!(changes, [("o-a", ModAction::Update), ("o-c", ModAction::Install), ("me-pack", ModAction::Update), ("o-b", ModAction::Remove)]);
        assert_eq!(s.plan.files.len(), 1);
        assert!(!s.conflicts);
        let mut choices = s.choices.clone();
        choices.insert("mod:o-c".into(), false);
        let remote = fetch_remote(&st, &p.header.modpack.as_ref().unwrap().origin, "2.0.0").unwrap();
        let report = apply(&st, &id, &remote, Some(&choices), &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(mods(&st, &id), [m("Me-Mine", "1.0.0", true), m("Me-Pack", "2.0.0", true), m("O-A", "2.0.0", false), m("denikson-BepInExPack_Valheim", "5.4.0", true)]);
        assert!(dir.join("BepInEx/plugins/O-A/Mod.dll.old").is_file(), "O-A stays off");
        assert!(!dir.join("BepInEx/plugins/O-B").exists());
        let text = fs::read_to_string(&cfg_path).unwrap();
        assert_eq!((ini::get(Dialect::Cfg, &text, "G", "A").as_deref(), ini::get(Dialect::Cfg, &text, "G", "B").as_deref()), (Some("2"), Some("9")));

        let p = profile::load(&st.data_dir, &id).unwrap();
        assert_eq!(p.header.modpack.as_ref().unwrap().applied, "2.0.0");
        let s = status(&st, &p);
        assert!(s.plan.mods.is_empty() && s.plan.files.is_empty(), "declined and applied changes are not offered again: {:?}", s.plan);

        let mut p = profile::load(&st.data_dir, &id).unwrap();
        p.header.modpack.as_mut().unwrap().mirror = true;
        profile::save(&st.data_dir, &mut p).unwrap();
        let report = apply(&st, &id, &remote, None, &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(mods(&st, &id), [m("Me-Pack", "2.0.0", true), m("O-A", "2.0.0", true), m("O-C", "1.0.0", true), m("denikson-BepInExPack_Valheim", "5.4.0", true)]);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), r2.2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_makeup_tells_dependencies_and_local_mods_apart() {
        let root = std::env::temp_dir().join(format!("strata-pack-makeup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let st = BepState::new(&BEP, &root);
        let mut s = st.settings().clone();
        s.disabled_sources = vec!["thunderstore".into(), "hexium".into()];
        s.sources = vec![source()];
        st.save_settings(s).unwrap();
        let noop = |_: &str, _: &'static str, _: u64, _: Option<u64>| {};
        let loader = package(&st, "denikson-BepInExPack_Valheim", "5.4.0", &[], &[("BepInExPack_Valheim/winhttp.dll", "w"), ("BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll", "p")]);
        let a = package(&st, "O-A", "1.0.0", &["O-B-1.0.0"], &[("plugins/A.dll", "a")]);
        let b = package(&st, "O-B", "1.0.0", &[], &[("plugins/B.dll", "b")]);
        let pack = package(&st, "Me-Pack", "1.0.0", &["denikson-BepInExPack_Valheim-5.4.0", "O-A-1.0.0"], &[]);
        let json = format!(
            r#"[{{"name":"BepInExPack_Valheim","owner":"denikson","versions":[{loader}]}},
               {{"name":"A","owner":"O","versions":[{a}]}},
               {{"name":"B","owner":"O","versions":[{b}]}},
               {{"name":"Pack","owner":"Me","categories":["Modpacks"],"versions":[{pack}]}}]"#
        );
        st.set_index(index::tests::fixture(source(), &json));
        let (id, report) = subscribe(&st, Origin::Package { source: "test".into(), full_name: "Me-Pack".into() }, "Packed", &noop).unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        fs::write(profile_dir(&st, &id).unwrap().join("BepInEx/plugins/Loose.dll"), "l").unwrap();

        let made = engine::makeup(&game(), &cx(&st), &id).unwrap().unwrap();
        let names = |l: &[ShareMod]| l.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(made.shared, 3, "the loader, O-A and the pack itself");
        assert_eq!(names(&made.dependencies), ["B"]);
        assert_eq!(made.dependencies[0].needed_by, ["A"]);
        assert_eq!(names(&made.local), ["Loose"]);
        assert!(made.other.is_empty() && made.absent.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    /// The game's loader and `mods` of the owner O, whose DLLs hold the GUID `com.o.<name>`.
    fn listing_for(st: &BepState, g: &BepGame, mods: &[&str]) -> index::Index {
        let (owner, pack) = g.def.pack.split_once('-').unwrap();
        let files: &[(&str, &str)] = match g.def.loader.mods {
            Mods::Lua => &[("Pack/d3d12.dll", "d")],
            Mods::Dlls => &[("Pack/winhttp.dll", "w"), ("Pack/doorstop_config.ini", "d"), ("Pack/BepInEx/core/BepInEx.Preloader.dll", "p"), ("Pack/BepInEx/core/BepInEx.Unity.IL2CPP.dll", "p")],
        };
        let mut all = vec![format!(r#"{{"name":"{pack}","owner":"{owner}","versions":[{}]}}"#, package(st, g.def.pack, "1.0.0", &[], files))];
        for n in mods {
            let file = if g.def.loader.mods == Mods::Lua { "plugins/main.lua" } else { "plugins/Mod.dll" };
            let versions = ["2.0.0", "1.0.0"].map(|v| package(st, &format!("O-{n}"), v, &[], &[(file, &format!("com.o.{}", n.to_lowercase()))]));
            all.push(format!(r#"{{"name":"{n}","owner":"O","versions":[{}]}}"#, versions.join(",")));
        }
        index::tests::fixture(source(), &format!("[{}]", all.join(",")))
    }

    fn a_code_brings_a_profile_over(g: BepGame) {
        let l = g.def.loader;
        let at = |f: &str| format!("{}{f}", l.config_dir);
        let root = std::env::temp_dir().join(format!("strata-code-{}-{}", g.def.game.id, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let noop = |_: &str, _: &'static str, _: u64, _: Option<u64>| {};
        let computer = |name: &str, sources: Vec<SourceConfig>| {
            let st = BepState::new(g.def, &root.join(name));
            let s = super::super::settings::Settings { disabled_sources: vec!["thunderstore".into(), "hexium".into()], sources, ..st.settings().clone() };
            st.save_settings(s).unwrap();
            st
        };

        let st = computer("author", vec![source()]);
        st.set_index(listing_for(&st, &g, &["A", "B"]));
        let id = profile::create(l, &st.data_dir, "Our server").unwrap().header.id;
        let ask = |n: &str| Request { source: "test".into(), full_name: n.into(), version: Some("1.0.0".into()) };
        let items = resolve::plan(&st.indexes(), &HashMap::new(), l.resolver(true), &[ask(g.def.pack), ask("O-A"), ask("O-B")]).items;
        assert!(crate::common::bepinex::commands::install_into(&st, &id, &items, &noop).unwrap().is_empty());
        let dir = profile_dir(&st, &id).unwrap();
        let mut p = profile::load(&st.data_dir, &id).unwrap();
        let b = p.mods.iter_mut().find(|m| m.full_name == "O-B").unwrap();
        install::set_enabled(l, &dir, b, false).unwrap();
        b.enabled = false;
        profile::save(&st.data_dir, &mut p).unwrap();
        let cfg = |n: &str, speed: u8| {
            let owner = match l.mods {
                Mods::Lua => format!("O-{n}"),
                Mods::Dlls => format!("{n} v1.0.0\n## Plugin GUID: com.o.{}", n.to_lowercase()),
            };
            format!("## Settings file was created by plugin {owner}\n\n[Main]\n\n# Default value: 1\nSpeed = {speed}\n\n# Default value: 4\nSize = 4\n")
        };
        let secret = format!("{}\n# Default value: \nBotToken = x.y\n", cfg("A", 2));
        fs::create_dir_all(dir.join(l.config_dir)).unwrap();
        for (file, text) in [("a.cfg", secret.as_str()), ("b.cfg", &cfg("B", 3)), ("same.cfg", &cfg("A", 1)), ("gone.cfg", &cfg("Gone", 5)), ("whole.json", "{}")] {
            fs::write(dir.join(at(file)), text).unwrap();
        }
        fs::write(dir.join(at("odd.json")), [0xff, 0xfe]).unwrap();

        let options = share::options(&g, &cx(&st), &id).unwrap();
        let files: Vec<_> = options.files.iter().map(|f| (f.path.clone(), f.settings, f.leftover, f.unshareable.is_some(), f.on)).collect();
        // (path, changed settings, of a mod that is gone, cannot be shared, ticked)
        assert_eq!(files, [(at("a.cfg"), Some(2), false, false, true), (at("b.cfg"), Some(1), false, false, true), (at("gone.cfg"), Some(1), true, false, false), (at("odd.json"), None, false, true, false), (at("whole.json"), None, false, false, false)]);
        assert_eq!(options.secrets, [SettingRef { path: at("a.cfg"), section: "Main".into(), key: "BotToken".into() }]);
        let everything = ShareRequest { id: id.clone(), files: files.into_iter().map(|f| f.0).collect(), ..Default::default() };
        assert!(share::share(&g, &cx(&st), &everything).unwrap_err().contains("odd.json"));
        let chosen = share::share(&g, &cx(&st), &ShareRequest { id: id.clone(), exclude_mods: vec!["o-b".into()], files: vec![at("whole.json")], ..Default::default() }).unwrap().definition;
        assert_eq!((chosen.mods.len(), chosen.config.len()), (2, 1));
        let code = share::share(&g, &cx(&st), &options.defaults(&id)).unwrap().to_code().unwrap();
        let theirs = mods(&st, &id);

        // The other computer does not have the mod source, and later that offers only one of the mods.
        let shared = Shared::from_code(&code).unwrap();
        let st = computer("friend", vec![]);
        let seen = share::preview(&g, &cx(&st), &shared).unwrap();
        assert_eq!(seen.missing_sources.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Test"]);
        assert_eq!((seen.name.as_str(), seen.mods.len(), seen.files.len()), ("Our server", 3, 2));
        assert!(seen.mods.iter().any(|m| (m.name.as_str(), m.version.as_str(), m.enabled, m.source.as_str()) == ("O-B", "1.0.0", false, "Test")));
        assert!(profile::list(&st.data_dir).is_empty() && !st.data_dir.join("modpacks").exists(), "a preview writes nothing");
        let st = computer("friend", vec![source()]);
        st.set_index(listing_for(&st, &g, &["A"]));
        assert!(share::preview(&g, &cx(&st), &shared).unwrap().missing_sources.is_empty());

        let (id, out) = share::import(&g, &cx(&st), &shared, &seen.name, &noop).unwrap();
        assert_eq!(out.failed, HashSet::from(["o-b".to_string()]), "{:?}", out.problems);
        assert!(mods(&st, &id).contains(&m("O-A", "1.0.0", true)), "the version of the code, not the newest");
        let dir = profile_dir(&st, &id).unwrap();
        let text = fs::read_to_string(dir.join(at("a.cfg"))).unwrap();
        assert_eq!(ini::entries(Dialect::Cfg, &text).into_iter().map(|((_, k), e)| (k, e.value)).collect::<Vec<_>>(), [("Speed".to_string(), "2".to_string())]);
        assert!(dir.join(at("b.cfg")).is_file());
        assert!(["same.cfg", "gone.cfg", "whole.json"].iter().all(|f| !dir.join(at(f)).exists()));

        // The mod that failed stays on offer until it can be had.
        let link = || profile::load(&st.data_dir, &id).unwrap().header.modpack.unwrap();
        assert!(matches!(&link().origin, Origin::Code { name, .. } if name == "Our server"));
        let s = engine::status(&g, &cx(&st), &id, &link());
        assert_eq!((s.error.as_deref(), s.latest.as_deref(), s.applied.as_str()), (None, Some("1"), "1"));
        assert_eq!(s.plan.mods.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["o-b"]);
        st.set_index(listing_for(&st, &g, &["A", "B"]));
        let remote = engine::fetch_remote(&g, &cx(&st), &link().origin, "1").unwrap();
        let out = engine::apply(&g, &cx(&st), &id, &remote, None, &noop).unwrap();
        assert!(out.problems.is_empty(), "{:?}", out.problems);
        assert_eq!(mods(&st, &id), theirs);
        let s = engine::status(&g, &cx(&st), &id, &link());
        assert!(s.error.is_none() && s.plan.mods.is_empty() && s.plan.files.is_empty(), "{:?}", s.plan);

        let publish = crate::modpack::PublishRequest { id: id.clone(), server: "https://x.test".into(), owner: String::new(), name: String::new(), description: String::new(), readme: None, icon: None, auto: false, exclude_mods: vec![], exclude_files: vec![], overwrite: false };
        let refused = engine::publish(&g, &cx(&st), publish).err().unwrap();
        assert!(!refused.contains("already follows"), "{refused}");

        assert_eq!(share::preview(&g, &cx(&st), &shared).unwrap().name, "Our server 2");
        let mut other = shared;
        other.definition.community = "rimworld".into();
        assert_eq!(share::import(&g, &cx(&st), &other, "X", &noop).err(), Some(format!("This profile code is for RimWorld, not {}.", g.title())));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_code_brings_a_valheim_profile_over() {
        a_code_brings_a_profile_over(game());
    }

    #[test]
    fn a_code_brings_a_v_rising_profile_over() {
        a_code_brings_a_profile_over(vrising::game());
    }

    #[test]
    fn a_code_brings_a_hades_ii_profile_over() {
        a_code_brings_a_profile_over(hades2::game());
    }

    #[test]
    fn a_packs_nexus_mods_wait_while_nexus_is_off() {
        let root = std::env::temp_dir().join(format!("strata-pack-nexus-off-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let st = BepState::new(&BEP, &root);
        let mut s = st.settings().clone();
        s.disabled_sources = vec!["thunderstore".into(), "hexium".into(), NEXUS.into()];
        s.sources = vec![source()];
        st.save_settings(s).unwrap();
        let noop = |_: &str, _: &'static str, _: u64, _: Option<u64>| {};
        let r1 = ("1.0.0", vec!["denikson-BepInExPack_Valheim-5.4.0", "O-A-1.0.0"], "[G]\nA = 1\n");
        st.set_index(listing(&st, std::slice::from_ref(&r1)));
        let (id, _) = subscribe(&st, Origin::Package { source: "test".into(), full_name: "Me-Pack".into() }, "Packed", &noop).unwrap();

        let p = profile::load(&st.data_dir, &id).unwrap();
        let mut remote = fetch_remote(&st, &p.header.modpack.as_ref().unwrap().origin, "1.0.0").unwrap();
        remote.definition.mods.push(PackMod { source: NEXUS.into(), id: "92".into(), version: "3.2.2".into(), enabled: true, file: Some("28732".into()), name: Some("Quick Slots".into()), folder: Some("Quick_Slots".into()), ..Default::default() });
        let report = apply(&st, &id, &remote, None, &noop).unwrap();
        assert_eq!(report.problems, ["Quick Slots: its mod source is turned off"]);
        assert!(report.pending.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }
}

/// Follows a small real Thunderstore modpack: applies an older version, edits one of its
/// settings, then updates to the newest. Writes only into `STRATA_TEST_DIR`.
#[cfg(test)]
mod live {
    use super::follow_tests::{apply, fetch_remote, status};
    use super::*;
    use crate::common::bepinex::loader::BEPINEX;
    use crate::games::valheim::{BEP, COMMUNITY};
    use crate::formats::ini::{self, Dialect};
    use crate::sources::{builtin, index};

    #[test]
    #[ignore]
    fn live_thunderstore_modpack() {
        let root = std::env::var_os("STRATA_TEST_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-valheim-live"));
        let st = BepState::new(&BEP, &root);
        let ts = builtin(COMMUNITY).remove(0);
        let idx = index::load_cached(&st.data_dir, &ts).or_else(|| index::refresh(&st.data_dir, &ts, false).unwrap()).expect("Thunderstore listing");
        let size = |v: &index::Version| -> u64 { v.deps.iter().filter_map(|(id, _)| idx.get(idx.name(*id))).map(|p| p.versions[0].size).sum() };
        let all_there = |v: &index::Version| v.deps.iter().all(|(id, _)| idx.get(idx.name(*id)).is_some());
        let mut candidates: Vec<(u64, String, String, String)> = idx
            .packages
            .iter()
            .filter(|p| idx.category_names(p).iter().any(|c| c == "Modpacks") && !p.deprecated && p.versions.len() >= 2)
            .filter(|p| all_there(&p.versions[0]) && all_there(&p.versions[1]) && p.versions[0].deps.iter().any(|(id, _)| BEPINEX.is_loader(idx.name(*id))))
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
        let mut p = profile::create(&BEPINEX, &st.data_dir, &format!("Pack {}", crate::util::now())).unwrap();
        let base = Definition { community: COMMUNITY.into(), ..Default::default() };
        p.header.modpack = Some(PackLink { origin: origin.clone(), author: false, applied: String::new(), base, auto: true, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] });
        profile::save(&st.data_dir, &mut p).unwrap();
        let r_old = fetch_remote(&st, &origin, &old).unwrap();
        let report = apply(&st, &p.header.id, &r_old, None, &noop).unwrap();
        println!("applied {old}: problems {:?}", report.problems);
        let dir = profile_dir(&st, &p.header.id).unwrap();
        assert!((BEPINEX.present)(&dir));

        let edited = r_old.definition.config.iter().filter(|f| f.path.ends_with(".cfg")).find_map(|f| {
            let path = crate::archive::safe_join(&dir, &f.path)?;
            let text = fs::read_to_string(&path).ok()?;
            let s = ini::parse(Dialect::Cfg, &text).into_iter().find(|s| !s.entries.is_empty())?;
            let e = &s.entries[0];
            let value = if e.value.eq_ignore_ascii_case("true") { "false".to_string() } else if e.value.eq_ignore_ascii_case("false") { "true".to_string() } else { format!("{}1", e.value) };
            fs::write(&path, ini::set(Dialect::Cfg, &text, &[(s.name.clone(), e.key.clone(), value.clone())])).ok()?;
            Some((path, s.name.clone(), e.key.clone(), value))
        });
        println!("edited setting: {edited:?}");

        let p = profile::load(&st.data_dir, &p.header.id).unwrap();
        let s = status(&st, &p);
        assert_eq!(s.error, None);
        for c in &s.plan.mods {
            println!("  {:?} {} {:?} -> {:?} enabled {:?} conflict {}", c.action, c.name, c.local, c.version, c.enabled, c.conflict);
        }
        for f in &s.plan.files {
            println!("  {:?} {} ({} settings, conflict {})", f.action, f.path, f.settings.len(), f.conflict);
        }
        let r_new = fetch_remote(&st, &origin, &new).unwrap();
        let report = apply(&st, &p.header.id, &r_new, Some(&s.choices), &noop).unwrap();
        println!("applied {new}: problems {:?}", report.problems);
        let p = profile::load(&st.data_dir, &p.header.id).unwrap();
        assert_eq!(p.header.modpack.as_ref().unwrap().applied, new);
        let have: HashMap<String, &str> = p.mods.iter().map(|m| (m.full_name.to_lowercase(), m.version.as_str())).collect();
        for m in &r_new.definition.mods {
            let offered = st.index("thunderstore").and_then(|i| i.get(&m.id).map(|pkg| pkg.versions.iter().any(|v| *v.number == m.version))).unwrap_or(false);
            let got = have.get(&m.id.to_lowercase()).copied();
            if offered && BEPINEX.is_loader(&m.id) {
                assert!(got.is_some_and(|v| index::version_key(v) >= index::version_key(&m.version)), "{} at {got:?}, not older than the pinned {}", m.id, m.version);
            } else if offered {
                assert_eq!(got, Some(m.version.as_str()), "{} at the pinned version", m.id);
            }
        }
        if let Some((path, section, key, value)) = edited {
            let changed_by_pack = s.plan.files.iter().flat_map(|f| &f.settings).any(|x| x.section == section && x.key == key);
            let now = ini::get(Dialect::Cfg, &fs::read_to_string(path).unwrap(), &section, &key);
            println!("edited setting after the update: {now:?} (pack changed it too: {changed_by_pack})");
            if !changed_by_pack {
                assert_eq!(now.as_deref(), Some(value.as_str()), "the subscriber's edit is kept");
            }
        }
        let again = status(&st, &p);
        assert!(again.plan.mods.is_empty() && again.plan.files.is_empty(), "nothing left: {:?}", again.plan);
        fs::write(dir.join("valheim-autotest.txt"), "Test profile made by the Strata modpack live test.\n").unwrap();
        println!("profile folder: {}", dir.display());
    }
}
