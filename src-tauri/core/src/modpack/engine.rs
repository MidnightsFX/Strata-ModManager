//! Following and publishing modpacks for any game: revisions and their settings files, the
//! merge, applying the changes a subscriber takes, and publishing an author's profile. A game
//! supplies its mods and how to download and install them ([`PackGame`]).

use super::code::Shared;
use super::*;
use crate::common::mods::ProgressFn;
use crate::common::profiles::{self, AnyProfile};
use crate::context::Core;
use crate::files::{rel, walk};
use crate::formats::ini::{self, Dialect};
use crate::sources::modhost::{self, Notes, Pushed};
use crate::sources::pending::Pending;
use crate::util::{Ctx, Res};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Each mod's key, with the keys of the mods it needs.
pub type Needs = HashMap<String, Vec<String>>;
use crate::common::ops::OpsGuard;
use std::time::Duration;

/// What a game's modpack hooks work with: its state, and the app when there is one (tests run
/// without).
pub struct Cx<'a, S> {
    pub app: Option<&'a Core>,
    pub st: &'a S,
}

impl<S> Cx<'_, S> {
    pub fn steamcmd(&self) -> Option<PathBuf> {
        self.app.map(|a| a.state::<crate::settings::Shared>().steamcmd_exe())
    }
}

/// A setting that never travels, such as a server password: by file name, section and key.
pub struct Secret {
    pub file: &'static str,
    pub section: &'static str,
    pub key: &'static str,
}

/// The profile's mods as an author would publish them, in load order.
#[derive(Default)]
pub struct SnapshotMods {
    pub mods: Vec<PackMod>,
    /// The custom sources the mods come from.
    pub sources: Vec<PackSource>,
    /// (key, name) of mods a modpack cannot name.
    pub unshareable: Vec<(String, String)>,
}

/// What a subscriber takes from a revision that needs downloads.
pub struct Job<'a> {
    pub origin: &'a Origin,
    pub remote: &'a Definition,
    /// The modpack's entries to install or update, at the versions the plan names.
    pub installs: Vec<PackMod>,
    /// Keys of the mods to uninstall.
    pub removals: Vec<String>,
    /// The settings files taken whole, by path.
    pub files: HashSet<String>,
}

/// What a subscriber takes from a revision, for the game to carry out with the profile locked.
pub struct Commit<F> {
    /// Keys of the mods to uninstall.
    pub removals: Vec<String>,
    /// What [`PackGame::fetch`] downloaded.
    pub fetched: F,
    /// (key, on) for mods to turn on or off, after installing. Skip keys in [`Outcome::failed`].
    pub toggles: Vec<(String, bool)>,
    /// For an ordered modpack: its order, and whether the profile takes it (see [`arrange`]).
    pub order: Option<(Vec<String>, bool)>,
}

/// How applying went: changes that did not work are offered again next time.
#[derive(Default)]
pub struct Outcome {
    pub problems: Vec<String>,
    pub pending: Vec<Pending>,
    /// Keys of the mods whose change failed or waits for a download.
    pub failed: HashSet<String>,
}

impl Outcome {
    pub fn fail(&mut self, key: impl Into<String>, problem: impl Into<String>) {
        self.failed.insert(key.into());
        self.problems.push(problem.into());
    }
}

/// The keys of a mod list after a commit: `local` (the list's keys, in order) less the removals
/// and the mods turned off, with the mods turned on, in the modpack's order or the list's (see
/// [`arrange`], which `lead` is for). `can_add` refuses a mod with why (it fails), or leaves it
/// out quietly with `Ok(false)`.
pub fn list_after<F>(local: &[String], work: &Commit<F>, lead: impl Fn(&str) -> bool, can_add: impl Fn(&str) -> Result<bool, String>, out: &mut Outcome) -> Vec<String> {
    let mut present: HashSet<String> = local.iter().filter(|k| !work.removals.contains(k)).cloned().collect();
    for (key, on) in &work.toggles {
        if out.failed.contains(key) {
            continue;
        }
        if !on {
            present.remove(key);
            continue;
        }
        match can_add(key) {
            Ok(true) => {
                present.insert(key.clone());
            }
            Ok(false) => {}
            Err(why) => out.fail(key.clone(), why),
        }
    }
    match &work.order {
        Some((remote, take)) => arrange(remote, local, *take, &present, lead),
        None => {
            let mut keys: Vec<String> = local.iter().filter(|k| present.contains(*k)).cloned().collect();
            keys.extend(work.toggles.iter().map(|(k, _)| k).filter(|k| present.contains(*k) && !keys.contains(k)).cloned().collect::<Vec<_>>());
            keys
        }
    }
}

/// A revision of a modpack, with its settings files in the blob store.
pub struct Remote {
    pub revision: String,
    pub definition: Definition,
}

/// File types a modpack can carry as settings files.
pub const CONFIG_EXTENSIONS: [&str; 10] = ["cfg", "ini", "json", "json5", "toml", "properties", "yml", "yaml", "txt", "xml"];

pub trait PackGame: Send + Sync + 'static {
    type State: Send + Sync + 'static;
    /// What [`PackGame::fetch`] hands to [`PackGame::commit`].
    type Fetched;

    fn state<'a>(&self, app: &'a Core) -> &'a Self::State;
    fn community(&self) -> &'static str;
    /// Its name, for messages.
    fn title(&self) -> &'static str;
    /// `<app data>/<game>`, which holds its profiles and the modpacks' revisions and settings files.
    fn data_dir<'a>(&self, st: &'a Self::State) -> &'a Path;
    /// Held while a profile's files change.
    fn lock<'a>(&self, st: &'a Self::State) -> OpsGuard<'a>;
    /// The kinds of mod its modpacks may name.
    fn kinds(&self) -> &'static [Kind];
    /// The mod list's order is the load order.
    fn ordered(&self) -> bool {
        false
    }
    /// Where settings files sit in a definition, ending in `/`.
    fn config_root(&self) -> &'static str;
    /// What a file that is no settings file of the game holds, for the revision's notes.
    fn file_name(&self, _path: &str) -> Option<&'static str> {
        None
    }
    /// The folder a definition's settings paths are relative to.
    fn files_dir(&self, cx: &Cx<Self::State>, profile: &str) -> Res<PathBuf>;
    /// The game's own rule for which settings files travel, on top of `config_root`.
    fn config_rule(&self, _path: &str) -> bool {
        true
    }
    /// What the game keeps in its profile instead of in files, as settings files a modpack can
    /// carry: (path, text). `mods` are the ones the modpack names.
    fn profile_files(&self, _cx: &Cx<Self::State>, _profile: &str, _mods: &[PackMod]) -> Res<Vec<(String, String)>> {
        Ok(Vec::new())
    }
    /// The profile's copy of the settings file at `path`, which the merge compares with the
    /// modpack's; none when the profile has no such file.
    fn local_file(&self, cx: &Cx<Self::State>, profile: &str, path: &str, _base: Option<&str>, _remote: &str) -> Option<String> {
        let bytes = fs::read(crate::archive::safe_join(&self.files_dir(cx, profile).ok()?, path)?).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
    /// Puts the modpack's copy of a settings file in the profile, whose lock is held.
    fn write_file(&self, cx: &Cx<Self::State>, profile: &str, path: &str, bytes: &[u8]) -> Res<()> {
        let to = crate::archive::safe_join(&self.files_dir(cx, profile)?, path).ok_or_else(|| format!("{path} is not a safe path."))?;
        crate::util::write_atomic(&to, bytes)
    }
    /// Which settings files merge setting by setting.
    fn dialect(&self, path: &str) -> Option<Dialect> {
        Dialect::of(path)
    }
    fn secrets(&self) -> &'static [Secret] {
        &[]
    }
    /// What the game must be for the profile's mods to fit, such as Minecraft's version.
    fn environment(&self, _cx: &Cx<Self::State>, _profile: &str) -> Res<BTreeMap<String, String>> {
        Ok(BTreeMap::new())
    }
    fn describe_environment(&self, env: &BTreeMap<String, String>) -> String {
        env.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
    }
    /// A profile can take a modpack's environment; otherwise a different one is only a warning.
    fn adopts_environment(&self) -> bool {
        false
    }
    fn adopt_environment(&self, _cx: &Cx<Self::State>, _profile: &str, _env: &BTreeMap<String, String>) -> Res<()> {
        Ok(())
    }
    /// The profile's mods in load order, as the merge sees them. `members` are the keys the
    /// modpack names.
    fn local_mods(&self, cx: &Cx<Self::State>, profile: &str, members: &HashSet<String>) -> Res<Vec<LocalMod>>;
    /// Each mod's direct dependencies (keys): the remote's mods' and the installed ones'.
    fn needs(&self, _cx: &Cx<Self::State>, _profile: &str, _remote: &Definition) -> Needs {
        HashMap::new()
    }
    /// The mod loader, which a modpack never removes or turns off. Gets a mod's id or name.
    fn is_loader(&self, _name: &str) -> bool {
        false
    }
    /// Keys that stay ahead of the subscriber's own mods in the load order.
    fn leads(&self, _key: &str) -> bool {
        false
    }
    fn adjust_plan(&self, _cx: &Cx<Self::State>, _plan: &mut Plan) {}
    /// Which of the settings files, given as (path, text), are of mods the profile does not
    /// have, as far as the files say whose they are.
    fn leftovers(&self, _cx: &Cx<Self::State>, _profile: &str, _files: &[(String, String)]) -> Res<HashSet<String>> {
        Ok(HashSet::new())
    }
    fn snapshot_mods(&self, cx: &Cx<Self::State>, profile: &str) -> Res<SnapshotMods>;
    fn share_mods(&self, cx: &Cx<Self::State>, profile: &str) -> Res<Vec<ShareMod>>;
    /// Downloads what the job's installs need, without the profile lock. A mod that cannot be
    /// had goes into `out`.
    fn fetch(&self, cx: &Cx<Self::State>, profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<Self::Fetched>;
    /// Carries out the changes with the profile lock held, and writes the game's own mod list
    /// when the profile is the one in use.
    fn commit(&self, cx: &Cx<Self::State>, profile: &str, work: Commit<Self::Fetched>, out: &mut Outcome, progress: ProgressFn) -> Res<()>;
    /// What runs with the profile, by name, when something does: the game or its server.
    fn in_use(&self, cx: &Cx<Self::State>, profile: &str) -> Option<String>;
    fn create_profile(&self, cx: &Cx<Self::State>, name: &str, env: &BTreeMap<String, String>) -> Res<String>;
    /// Custom Thunderstore-style sources: the turned-on ones, or all.
    fn sources(&self, _cx: &Cx<Self::State>, _all: bool) -> Vec<SourceConfig> {
        Vec::new()
    }
    /// Servers among the game's mod sources that may hold modpacks: (address, name).
    fn source_servers(&self, _cx: &Cx<Self::State>) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The newest version of a Thunderstore-style modpack package.
    fn latest_package(&self, _cx: &Cx<Self::State>, _source: &str, full_name: &str) -> Res<String> {
        Err(format!("Strata cannot follow {full_name}: {} has no modpack packages.", self.title()))
    }
    /// A modpack package's version, as a definition and its settings files.
    fn package_revision(&self, _cx: &Cx<Self::State>, _source: &str, full_name: &str, _version: &str) -> Res<(Definition, Blobs)> {
        Err(format!("Strata cannot follow {full_name}: {} has no modpack packages.", self.title()))
    }
}

pub fn is_config_path<G: PackGame>(g: &G, path: &str) -> bool {
    let Some(rest) = path.strip_prefix(g.config_root()) else { return false };
    let ext_ok = Path::new(rest).extension().is_some_and(|e| CONFIG_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)));
    ext_ok && !rest.contains('\\') && rest.split('/').all(|p| !p.is_empty() && p != "." && p != "..") && g.config_rule(path)
}

/// Refuses a definition the game cannot apply.
pub fn check_for<G: PackGame>(g: &G, d: &Definition) -> Res<()> {
    check(d, g.community(), |p| is_config_path(g, p))?;
    if let Some(m) = d.mods.iter().find(|m| !g.kinds().contains(&m.kind())) {
        return Err(format!("The modpack names {}, which Strata cannot install for {}.", m.label(), g.title()));
    }
    Ok(())
}

/// The settings of a file that never travel, as `texts` (copies of the file) spell them: games
/// such as Unreal ones read section and key names without regard to case.
fn secret_keys<G: PackGame>(g: &G, path: &str, texts: &[&str]) -> Vec<(String, String)> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let wanted: Vec<&Secret> = g.secrets().iter().filter(|s| s.file.eq_ignore_ascii_case(name)).collect();
    let mut out: Vec<(String, String)> = wanted.iter().map(|s| (s.section.to_string(), s.key.to_string())).collect();
    let dialect = g.dialect(path).unwrap_or(Dialect::Ini);
    for (section, key) in texts.iter().flat_map(|t| ini::entries(dialect, t).into_keys()) {
        if wanted.iter().any(|s| s.section.eq_ignore_ascii_case(&section) && s.key.eq_ignore_ascii_case(&key)) && !out.contains(&(section.clone(), key.clone())) {
            out.push((section, key));
        }
    }
    out
}

pub(super) fn link_of<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<Option<PackLink>> {
    Ok(profiles::load::<AnyProfile>(g.data_dir(cx.st), profile)?.header.modpack)
}

fn store_link<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, link: PackLink) -> Res<()> {
    let data = g.data_dir(cx.st);
    let mut p: AnyProfile = profiles::load(data, profile)?;
    p.header.modpack = Some(link);
    profiles::save(data, &mut p)
}

/// The newest revision's number (or package version).
pub fn latest<G: PackGame>(g: &G, cx: &Cx<G::State>, origin: &Origin) -> Res<String> {
    match origin {
        Origin::Package { source, full_name } => g.latest_package(cx, source, full_name),
        Origin::Modhost(r) => match modhost::summary(r)?.latest_revision {
            0 => Err(format!("{} has nothing published yet.", r.name)),
            n => Ok(n.to_string()),
        },
        Origin::Code { .. } => Ok(share::REVISION.into()),
    }
}

/// Where a Mod Host revision's definition is kept.
pub(crate) fn revision_path(data: &Path, r: &PackRef, revision: &str) -> PathBuf {
    let id = sha256_hex(format!("{}|{}|{}|{}", r.server.to_lowercase(), r.community, r.owner.to_lowercase(), r.name.to_lowercase()).as_bytes());
    data.join("modpacks").join("revisions").join(format!("{}-{revision}.json", &id[..16]))
}

/// The revision a profile follows, as last applied: unlike the link's base, it also names the
/// mods that still wait for a download.
pub fn applied_definition(data: &Path, link: &PackLink) -> Option<Definition> {
    match &link.origin {
        Origin::Modhost(r) if !link.author => crate::util::read_json(&revision_path(data, r, &link.applied)).ok(),
        Origin::Code { id, .. } => crate::util::read_json(&share::code_path(data, id)).ok(),
        _ => None,
    }
}

/// A Mod Host revision's definition, from the server once and from disk after that (revisions
/// never change), with its settings files in the blob store.
fn modhost_revision<G: PackGame>(g: &G, cx: &Cx<G::State>, r: &PackRef, revision: &str) -> Res<Definition> {
    let data = g.data_dir(cx.st);
    let n: i64 = revision.parse().map_err(|_| format!("{revision} is not a revision number."))?;
    let cached = revision_path(data, r, &n.to_string());
    let definition = match crate::util::read_json::<Definition>(&cached) {
        Ok(d) => d,
        Err(_) => {
            let d = modhost::revision(r, n)?.definition;
            crate::util::write_json(&cached, &d)?;
            d
        }
    };
    for f in &definition.config {
        if !blob_path(data, &f.sha256).is_file() {
            store_blob(data, &f.sha256, &modhost::blob(&r.server, &f.sha256)?)?;
        }
    }
    Ok(definition)
}

pub fn fetch_remote<G: PackGame>(g: &G, cx: &Cx<G::State>, origin: &Origin, revision: &str) -> Res<Remote> {
    let definition = match origin {
        Origin::Package { source, full_name } => {
            let (d, blobs) = g.package_revision(cx, source, full_name, revision)?;
            for (sha, bytes) in blobs {
                store_blob(g.data_dir(cx.st), &sha, &bytes)?;
            }
            d
        }
        Origin::Modhost(r) => modhost_revision(g, cx, r, revision)?,
        Origin::Code { id, name } => crate::util::read_json(&share::code_path(g.data_dir(cx.st), id)).map_err(|e| format!("Strata's copy of the profile code for {name} could not be read: {e}"))?,
    };
    check_for(g, &definition)?;
    Ok(Remote { revision: revision.to_string(), definition })
}

/// What bringing the profile to `remote` would change, every change taken.
pub fn plan_for<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, link: &PackLink, remote: &Definition) -> Res<Plan> {
    let data = g.data_dir(cx.st);
    let blobs: HashMap<String, String> = link.base.config.iter().chain(&remote.config).filter_map(|f| Some((f.sha256.clone(), read_blob(data, &f.sha256)?))).collect();
    let local: HashMap<String, String> = remote
        .config
        .iter()
        .filter_map(|f| {
            let base = link.base.config.iter().find(|b| b.path == f.path).and_then(|b| blobs.get(&b.sha256));
            let text = g.local_file(cx, profile, &f.path, base.map(String::as_str), blobs.get(&f.sha256)?)?;
            Some((f.path.clone(), text))
        })
        .collect();
    let members: HashSet<String> = link.base.mods.iter().chain(&remote.mods).map(PackMod::key).collect();
    let mods = g.local_mods(cx, profile, &members)?;
    let needs = g.needs(cx, profile, remote);
    let dialect = |p: &str| g.dialect(p);
    let mut plan = super::plan(&link.base, remote, &mods, &needs, &Texts { blobs: &blobs, local: &local, dialect: &dialect }, link.mirror, |n| g.is_loader(n));
    let env = g.environment(cx, profile)?;
    if !remote.environment.is_empty() && env != remote.environment {
        plan.environment = Some(EnvironmentChange { from: g.describe_environment(&env), to: g.describe_environment(&remote.environment), choice: g.adopts_environment() });
    }
    if g.ordered() {
        plan.order = plan_order(&link.base, remote, &mods, &plan.mods, link.mirror, |k| g.leads(k));
    }
    g.adjust_plan(cx, &mut plan);
    Ok(plan)
}

/// Applies a revision: the changes `choices` takes (by id; None takes the defaults), after
/// downloading everything they need. A change that fails, or a download still to come, is
/// offered again next time; one the subscriber declined is not.
pub fn apply<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, remote: &Remote, choices: Option<&HashMap<String, bool>>, progress: ProgressFn) -> Res<Outcome> {
    let link = link_of(g, cx, profile)?.ok_or("This profile does not follow a modpack.")?;
    let plan = plan_for(g, cx, profile, &link, &remote.definition)?;
    let defaults = plan.defaults();
    let choices = match choices {
        Some(c) if defaults.keys().any(|k| !c.contains_key(k)) => return Err("The profile or the modpack changed since you looked. Review the update again.".into()),
        Some(c) => c.clone(),
        None => defaults,
    };
    let take = |id: &str| choices.get(id).copied().unwrap_or(false);
    let mut out = Outcome::default();
    // Declining the modpack's game version holds what it installs and updates, as they are made for it.
    let held = plan.environment.as_ref().is_some_and(|e| e.choice) && !take(ENVIRONMENT);
    if plan.environment.as_ref().is_some_and(|e| e.choice) && !held {
        g.adopt_environment(cx, profile, &remote.definition.environment)?;
    }
    let r: HashMap<String, &PackMod> = remote.definition.mods.iter().map(|m| (m.key(), m)).collect();
    let (mut installs, mut removals, mut toggles) = (Vec::new(), Vec::new(), Vec::new());
    for c in plan.mods.iter().filter(|c| take(&c.id)) {
        if c.action == ModAction::Remove {
            removals.push(c.key.clone());
            continue;
        }
        if let Some(v) = &c.version {
            if held {
                out.failed.insert(c.key.clone());
                continue;
            }
            installs.extend(r.get(&c.key).map(|m| PackMod { version: v.clone(), ..(*m).clone() }));
        }
        if let Some(on) = c.enabled {
            toggles.push((c.key.clone(), on));
        }
    }
    let files = plan.files.iter().filter(|f| f.action != FileAction::Settings && take(&f.id)).map(|f| f.path.clone()).collect();
    let job = Job { origin: &link.origin, remote: &remote.definition, installs, removals, files };
    let fetched = g.fetch(cx, profile, &job, &mut out, progress)?;

    let _lock = g.lock(cx.st);
    if let Some(what) = g.in_use(cx, profile) {
        return Err(format!("{what} is running with this profile. Close it first."));
    }
    let order = (g.ordered() && remote.definition.ordered).then(|| (remote.definition.mods.iter().map(PackMod::key).collect(), link.mirror || (plan.order.is_some() && take(ORDER))));
    let committed = g.commit(cx, profile, Commit { removals: job.removals, fetched, toggles, order }, &mut out, progress);
    progress("", "done", 0, None);
    committed?;
    let failed_files = write_files(g, cx, profile, &plan, &remote.definition, &take, &mut out.problems)?;
    let mut link = link_of(g, cx, profile)?.unwrap_or(link);
    link.base = next_base(&link.base, &remote.definition, &out.failed, &failed_files, held);
    link.applied = remote.revision.clone();
    store_link(g, cx, profile, link)?;
    drop(_lock);
    remove_unused_blobs(g, cx, &remote.definition);
    Ok(out)
}

/// Writes the settings files and settings taken. Settings that never travel keep the
/// profile's own values. Returns the files that could not be written.
fn write_files<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, plan: &Plan, remote: &Definition, take: &dyn Fn(&str) -> bool, problems: &mut Vec<String>) -> Res<HashSet<String>> {
    let dir = g.files_dir(cx, profile)?;
    let mut failed = HashSet::new();
    for f in &plan.files {
        let Some(path) = crate::archive::safe_join(&dir, &f.path) else { continue };
        let dialect = g.dialect(&f.path).unwrap_or(Dialect::Ini);
        let own = fs::read_to_string(&path).unwrap_or_default();
        let written = match f.action {
            FileAction::Settings => {
                let secrets = secret_keys(g, &f.path, &[&own]);
                let secret = |s: &str, k: &str| secrets.iter().any(|(a, b)| a.eq_ignore_ascii_case(s) && b.eq_ignore_ascii_case(k));
                let changes: Vec<(String, String, String)> = f.settings.iter().filter(|s| take(&s.id) && !secret(&s.section, &s.key)).map(|s| (s.section.clone(), s.key.clone(), s.value.clone())).collect();
                if changes.is_empty() {
                    continue;
                }
                crate::util::write_atomic(&path, ini::upsert(dialect, &own, &changes).as_bytes())
            }
            _ if !take(&f.id) => continue,
            _ => {
                let sha = remote.config.iter().find(|c| c.path == f.path).map(|c| c.sha256.as_str()).unwrap_or_default();
                fs::read(blob_path(g.data_dir(cx.st), sha)).ctx(|| format!("The modpack's copy of {} is missing", f.path)).and_then(|bytes| {
                    let text = String::from_utf8_lossy(&bytes);
                    let secrets = secret_keys(g, &f.path, &[&own, &text]);
                    if secrets.is_empty() {
                        return g.write_file(cx, profile, &f.path, &bytes);
                    }
                    let keep: Vec<(String, String, String)> = secrets.iter().filter_map(|(s, k)| Some((s.clone(), k.clone(), ini::get(dialect, &own, s, k)?))).collect();
                    crate::util::write_atomic(&path, ini::upsert(dialect, &ini::remove(dialect, &text, &secrets), &keep).as_bytes())
                })
            }
        };
        if let Err(e) = written {
            problems.push(e);
            failed.insert(f.path.clone());
        }
    }
    Ok(failed)
}

/// Removes stored settings files no profile's modpack refers to any more (after a day, so a
/// revision being reviewed keeps its files).
fn remove_unused_blobs<G: PackGame>(g: &G, cx: &Cx<G::State>, current: &Definition) {
    let data = g.data_dir(cx.st);
    let mut used: HashSet<String> = current.config.iter().map(|f| f.sha256.clone()).collect();
    for link in profiles::list::<AnyProfile>(data).into_iter().filter_map(|p| p.header.modpack) {
        // A file that could not be written is not in the base, and a code has no server to get it from again.
        let applied = applied_definition(data, &link).map(|d| d.config).unwrap_or_default();
        used.extend(link.base.config.into_iter().chain(applied).map(|f| f.sha256));
    }
    let Ok(files) = fs::read_dir(blob_path(data, "")) else { return };
    for f in files.flatten() {
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(86400));
        if old && !used.contains(f.file_name().to_string_lossy().as_ref()) {
            let _ = fs::remove_file(f.path());
        }
    }
}

/// The custom sources a definition's mods come from that are not among the game's sources.
pub(super) fn missing_sources<G: PackGame>(g: &G, cx: &Cx<G::State>, d: &Definition) -> Vec<PackSource> {
    let mine = g.sources(cx, true);
    d.sources.iter().filter(|s| d.mods.iter().any(|m| m.source == s.id) && local_source(d, &s.id, &mine).is_none()).cloned().collect()
}

pub fn status<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, link: &PackLink) -> PackStatus {
    let mut s = PackStatus {
        origin: link.origin.clone(),
        author: link.author,
        applied: link.applied.clone(),
        auto: link.auto,
        mirror: link.mirror,
        members: link.base.mods.iter().map(PackMod::key).collect(),
        latest: None,
        plan: Plan::default(),
        choices: HashMap::new(),
        conflicts: false,
        error: None,
        in_use: g.in_use(cx, profile),
        missing_sources: vec![],
    };
    let checked = latest(g, cx, &link.origin).and_then(|rev| {
        s.latest = Some(rev.clone());
        let remote = fetch_remote(g, cx, &link.origin, &rev)?;
        s.missing_sources = missing_sources(g, cx, &remote.definition);
        plan_for(g, cx, profile, link, &remote.definition)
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

/// A new profile following a modpack, with its newest revision applied.
pub fn subscribe<G: PackGame>(g: &G, cx: &Cx<G::State>, origin: Origin, name: &str, progress: ProgressFn) -> Res<(String, Outcome)> {
    if let Origin::Modhost(r) = &origin {
        modhost::check(r)?;
        modhost::remember_server(&root_dir(g, cx), &r.server)?;
    }
    let revision = latest(g, cx, &origin)?;
    let remote = fetch_remote(g, cx, &origin, &revision)?;
    follow(g, cx, origin, true, &remote, name, progress)
}

/// A new profile tied to `origin`, with `remote` applied.
pub(super) fn follow<G: PackGame>(g: &G, cx: &Cx<G::State>, origin: Origin, auto: bool, remote: &Remote, name: &str, progress: ProgressFn) -> Res<(String, Outcome)> {
    let id = g.create_profile(cx, name, &remote.definition.environment)?;
    let base = Definition { community: g.community().into(), ..Default::default() };
    store_link(g, cx, &id, PackLink { origin, author: false, applied: String::new(), base, auto, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] })?;
    let out = apply(g, cx, &id, remote, None, progress)?;
    Ok((id, out))
}

pub fn link_info<G: PackGame>(g: &G, cx: &Cx<G::State>, link: &str) -> Res<PackLinkInfo> {
    let r = modhost::parse_pack_link(link)?;
    if r.community != g.community() {
        return Err(format!("That modpack is for {}, not {}.", r.community, g.title()));
    }
    let summary = modhost::summary(&r)?;
    let origin = Origin::Modhost(r.clone());
    let missing = match summary.latest_revision {
        0 => vec![],
        n => missing_sources(g, cx, &modhost_revision(g, cx, &r, &n.to_string())?),
    };
    let following = profiles::list::<AnyProfile>(g.data_dir(cx.st)).into_iter().filter(|p| p.header.modpack.as_ref().is_some_and(|l| l.origin == origin)).map(|p| p.header.name).collect();
    Ok(PackLinkInfo { origin, summary, missing_sources: missing, following })
}

/// The Mod Host servers to look for the game's modpacks on: the ones in Settings or signed in
/// to, the ones the game's profiles follow or publish to, and the game's own sources. Each says
/// how many modpacks it has for the game.
pub fn servers<G: PackGame>(g: &G, cx: &Cx<G::State>) -> Vec<PackServer> {
    let community = g.community();
    let mut list = g.source_servers(cx);
    let linked = profiles::list::<AnyProfile>(g.data_dir(cx.st)).into_iter().filter_map(|p| match p.header.modpack?.origin {
        Origin::Modhost(r) => Some(r.server),
        Origin::Package { .. } | Origin::Code { .. } => None,
    });
    let same = |a: &str, b: &str| a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'));
    for server in modhost::server_entries(&root_dir(g, cx)).into_iter().map(|e| e.server).chain(linked) {
        if !list.iter().any(|(s, _)| same(s, &server)) {
            let name = url::Url::parse(&server).ok().and_then(|u| Some(format!("{}{}", u.host_str()?, u.port().map(|p| format!(":{p}")).unwrap_or_default()))).unwrap_or_else(|| server.clone());
            list.push((server.trim_end_matches('/').to_string(), name));
        }
    }
    std::thread::scope(|s| {
        let jobs: Vec<_> = list.into_iter().map(|(server, name)| s.spawn(move || PackServer { total: modhost::list(&server, community, "", 1).ok().map(|l| l.total), server, name })).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    })
}

/// The settings files a profile could share, by path in the modpack.
pub(super) fn config_files<G: PackGame>(g: &G, dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = walk(&dir.join(g.config_root())).into_iter().map(|f| (rel(dir, &f), f)).filter(|(p, _)| is_config_path(g, p)).collect();
    out.sort();
    out
}

/// The profile's mods, each with the ones that need it, and each mod's direct dependencies.
fn profile_mods<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<(Vec<ShareMod>, Needs)> {
    let mut mods = g.share_mods(cx, profile)?;
    let needs = g.needs(cx, profile, &Definition::default());
    let names: Vec<(String, String)> = mods.iter().map(|m| (m.key.clone(), m.name.clone())).collect();
    for m in &mut mods {
        m.needed_by = names.iter().filter(|(k, _)| *k != m.key && needs.get(k).is_some_and(|d| d.contains(&m.key))).map(|(_, n)| n.clone()).collect();
    }
    mods.sort_by_key(|m| m.name.to_lowercase());
    Ok((mods, needs))
}

pub fn makeup<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<Option<PackMakeup>> {
    let Some(link) = link_of(g, cx, profile)? else { return Ok(None) };
    let (mods, needs) = profile_mods(g, cx, profile)?;
    let named: HashSet<String> = link.base.mods.iter().map(PackMod::key).collect();
    let needed = super::merge::closure(mods.iter().filter(|m| named.contains(&m.key)).map(|m| m.key.clone()), &needs);
    let mut out = PackMakeup {
        absent: link.base.mods.iter().filter(|p| !mods.iter().any(|m| m.key == p.key())).map(|p| p.label().to_string()).collect(),
        ..Default::default()
    };
    for m in mods {
        if named.contains(&m.key) {
            out.shared += 1;
        } else if m.unshareable.is_some() {
            out.local.push(m);
        } else if needed.contains(&m.key) {
            out.dependencies.push(m);
        } else {
            out.other.push(m);
        }
    }
    Ok(Some(out))
}

pub fn contents<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<PackContents> {
    let (mods, _) = profile_mods(g, cx, profile)?;
    let dir = g.files_dir(cx, profile)?;
    let mut files: Vec<ShareFile> = config_files(g, &dir).into_iter().map(|(path, f)| ShareFile { size: fs::metadata(&f).map_or(0, |m| m.len()), path }).collect();
    files.extend(g.profile_files(cx, profile, &g.snapshot_mods(cx, profile)?.mods)?.into_iter().map(|(path, text)| ShareFile { size: text.len() as u64, path }));
    Ok(PackContents { mods, files })
}

pub fn snapshot<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, exclude_mods: &[String], exclude_files: &[String], exclude_settings: &[SettingRef]) -> Res<Snapshot> {
    let mut snap = snapshot_of(g, &g.files_dir(cx, profile)?, g.snapshot_mods(cx, profile)?, g.environment(cx, profile)?, exclude_mods, exclude_files, exclude_settings)?;
    for (path, text) in g.profile_files(cx, profile, &snap.definition.mods)? {
        if exclude_files.contains(&path) {
            continue;
        }
        let sha256 = sha256_hex(text.as_bytes());
        snap.definition.config.push(ConfigRef { path, sha256: sha256.clone(), size: text.len() as u64 });
        snap.blobs.insert(sha256, text.into_bytes());
    }
    Ok(snap)
}

/// The mods and the settings files in `dir`, less the mods, files and settings the author left
/// out and settings that never travel.
pub fn snapshot_of<G: PackGame>(g: &G, dir: &Path, mods: SnapshotMods, environment: BTreeMap<String, String>, exclude_mods: &[String], exclude_files: &[String], exclude_settings: &[SettingRef]) -> Res<Snapshot> {
    let SnapshotMods { mods, sources, unshareable } = mods;
    let mut d = Definition { community: g.community().to_string(), ordered: g.ordered(), environment, ..Default::default() };
    d.mods = mods.into_iter().filter(|m| !exclude_mods.contains(&m.key())).collect();
    if !d.ordered {
        d.mods.sort_by_key(PackMod::key);
    }
    d.sources = sources.into_iter().filter(|s| d.mods.iter().any(|m| m.source == s.id)).collect();
    d.sources.sort_by(|a, b| a.id.cmp(&b.id));
    let unshareable = unshareable.into_iter().filter(|(k, _)| !exclude_mods.contains(k)).map(|(_, name)| name).collect();
    let (mut blobs, mut too_big) = (HashMap::new(), Vec::new());
    for (path, f) in config_files(g, dir) {
        if exclude_files.contains(&path) {
            continue;
        }
        if fs::metadata(&f).map_or(0, |m| m.len()) > MAX_FILE {
            too_big.push(path);
            continue;
        }
        let mut bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let mut keep_out: Vec<(String, String)> = exclude_settings.iter().filter(|s| s.path == path).map(|s| (s.section.clone(), s.key.clone())).collect();
        keep_out.extend(secret_keys(g, &path, &[&String::from_utf8_lossy(&bytes)]));
        if let (false, Some(d)) = (keep_out.is_empty(), g.dialect(&path)) {
            bytes = ini::remove(d, &String::from_utf8_lossy(&bytes), &keep_out).into_bytes();
        }
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.insert(sha, bytes);
    }
    too_big.sort();
    Ok(Snapshot { definition: d, blobs, unshareable, too_big })
}

fn author_link(link: Option<&PackLink>) -> Res<(&PackLink, &PackRef)> {
    match link {
        Some(l @ PackLink { author: true, origin: Origin::Modhost(r), .. }) => Ok((l, r)),
        _ => Err("This profile does not publish a modpack.".into()),
    }
}

/// The profile as it would be published now, and how that differs from the last revision.
fn author_plan<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, link: &PackLink) -> Res<(Snapshot, Definition, Edits)> {
    let snap = snapshot(g, cx, profile, &link.exclude_mods, &link.exclude_files, &link.exclude_settings)?;
    let data = g.data_dir(cx.st);
    let (d, mut edits) = to_publish(&link.base, &snap, |sha| read_blob(data, sha), |p| g.dialect(p));
    if d.environment != link.base.environment && !link.base.mods.is_empty() {
        edits.environment = Some(EnvironmentEdit { from: g.describe_environment(&link.base.environment), to: g.describe_environment(&d.environment) });
    }
    Ok((snap, d, edits))
}

fn root_dir<G: PackGame>(g: &G, cx: &Cx<G::State>) -> PathBuf {
    let data = g.data_dir(cx.st);
    data.parent().unwrap_or(data).to_path_buf()
}

pub fn author_status<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<Option<AuthorStatus>> {
    let link = link_of(g, cx, profile)?;
    let Ok((link, r)) = author_link(link.as_ref()) else { return Ok(None) };
    let (snap, _, edits) = author_plan(g, cx, profile, link)?;
    Ok(Some(AuthorStatus {
        origin: link.origin.clone(),
        applied: link.applied.clone(),
        auto: link.auto,
        exclude_mods: link.exclude_mods.clone(),
        exclude_files: link.exclude_files.clone(),
        exclude_settings: link.exclude_settings.clone(),
        new_files: edits.new_files(),
        changelog: changelog(&edits, g.config_root(), |p| g.file_name(p)),
        edits,
        in_use: g.in_use(cx, profile),
        signed_in: modhost::token(&root_dir(g, cx), &r.server).is_some(),
        unshareable: snap.unshareable,
        too_big: snap.too_big,
    }))
}

/// The format to send `d` in: the oldest that holds it, which the server must store.
fn wire_format(r: &PackRef, d: &Definition) -> Res<u32> {
    match d.lowest_format() {
        1 => Ok(1),
        n if modhost::rules(&r.server, &r.community)?.formats.contains(&n) => Ok(n),
        _ => Err(format!("{} cannot store this modpack: it needs a newer Strata Mod Host.", r.server)),
    }
}

/// The markdown file an author chose as the modpack's README, if the server takes one that long.
fn read_readme(r: &PackRef, path: &Path) -> Res<String> {
    let bytes = fs::read(path).ctx(|| format!("Could not read {}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text.", path.display()))?;
    let text = text.trim_start_matches('\u{feff}').trim().to_string();
    let max = modhost::rules(&r.server, &r.community)?.max_readme.ok_or_else(|| format!("{} cannot store a README: it needs a newer Strata Mod Host.", r.server))?;
    let n = text.chars().count();
    if n > max {
        return Err(format!("The README is {n} characters long; {} takes at most {max}.", r.server));
    }
    Ok(text)
}

/// The image an author chose as the modpack's icon, if the server takes one that large.
fn read_icon(r: &PackRef, path: &Path) -> Res<Vec<u8>> {
    modhost::read_icon(path, &r.server, modhost::rules(&r.server, &r.community)?.max_icon)
}

/// Pushes `d`; with `overwrite`, a newer revision on the server is replaced.
fn push_revision<G: PackGame>(g: &G, cx: &Cx<G::State>, r: &PackRef, base: Option<i64>, (d, snap): (&Definition, &Snapshot), notes: Notes, overwrite: bool) -> Res<Pushed> {
    let token = modhost::token(&root_dir(g, cx), &r.server).ok_or_else(|| format!("Sign in to {} first.", r.server))?;
    let format = wire_format(r, d)?;
    let data = g.data_dir(cx.st);
    let blob = |sha: &str| snap.blobs.get(sha).cloned().or_else(|| fs::read(blob_path(data, sha)).ok());
    match modhost::push(r, &token, base, (d, format), notes, blob)? {
        Pushed::Taken { latest } if overwrite => modhost::push(r, &token, Some(latest), (d, format), notes, blob),
        pushed => Ok(pushed),
    }
}

/// Records a stored revision as the profile's new base.
fn published<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, (d, snap): (Definition, &Snapshot), (revision, page_url): (i64, String), link: impl FnOnce(Definition) -> PackLink) -> Res<PushOutcome> {
    let data = g.data_dir(cx.st);
    for c in &d.config {
        if let Some(bytes) = snap.blobs.get(&c.sha256) {
            store_blob(data, &c.sha256, bytes)?;
        }
    }
    let _lock = g.lock(cx.st);
    store_link(g, cx, profile, link(d))?;
    Ok(PushOutcome::Published { revision, page_url })
}

pub fn publish<G: PackGame>(g: &G, cx: &Cx<G::State>, q: PublishRequest) -> Res<PushOutcome> {
    if link_of(g, cx, &q.id)?.is_some_and(|l| !matches!(l.origin, Origin::Code { .. })) {
        return Err("This profile already follows or publishes a modpack.".into());
    }
    let r = PackRef { server: q.server.trim().trim_end_matches('/').to_string(), community: g.community().into(), owner: q.owner.trim().to_string(), name: q.name.trim().to_string() };
    modhost::check(&r)?;
    let readme = q.readme.as_deref().map(|p| read_readme(&r, Path::new(p))).transpose()?;
    let icon = q.icon.as_deref().map(|p| read_icon(&r, Path::new(p))).transpose()?;
    let empty = Definition { community: g.community().into(), ..Default::default() };
    let mut snap = snapshot(g, cx, &q.id, &q.exclude_mods, &q.exclude_files, &[])?;
    let (d, _) = to_publish(&empty, &snap, |_| None, |p| g.dialect(p));
    let icon = icon.map(|bytes| {
        let sha = sha256_hex(&bytes);
        snap.blobs.insert(sha.clone(), bytes);
        sha
    });
    let notes = Notes { description: Some(q.description.trim()), readme: readme.as_deref(), icon: icon.as_deref(), ..Default::default() };
    match push_revision(g, cx, &r, None, (&d, &snap), notes, q.overwrite)? {
        Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
        Pushed::Stored { revision, page_url } => published(g, cx, &q.id, (d, &snap), (revision, page_url), |base| PackLink {
            origin: Origin::Modhost(r),
            author: true,
            applied: revision.to_string(),
            base,
            auto: q.auto,
            mirror: false,
            exclude_mods: q.exclude_mods,
            exclude_files: q.exclude_files,
            exclude_settings: vec![],
        }),
    }
}

pub fn push<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome> {
    let link = link_of(g, cx, profile)?;
    let (link, r) = author_link(link.as_ref())?;
    let (snap, d, edits) = author_plan(g, cx, profile, link)?;
    if edits.is_empty() {
        return Ok(PushOutcome::Unchanged);
    }
    match push_revision(g, cx, r, link.applied.parse::<i64>().ok(), (&d, &snap), Notes { changelog: changelog.trim(), ..Default::default() }, overwrite)? {
        Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
        Pushed::Stored { revision, page_url } => {
            let link = link.clone();
            published(g, cx, profile, (d, &snap), (revision, page_url), |base| PackLink { applied: revision.to_string(), base, ..link })
        }
    }
}

pub fn set_readme<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, path: &str) -> Res<()> {
    let link = link_of(g, cx, profile)?;
    let (_, r) = author_link(link.as_ref())?;
    let readme = read_readme(r, Path::new(path))?;
    let token = modhost::token(&root_dir(g, cx), &r.server).ok_or_else(|| format!("Sign in to {} first.", r.server))?;
    modhost::set_readme(r, &token, &readme)
}

pub fn set_icon<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str, path: &str) -> Res<()> {
    let link = link_of(g, cx, profile)?;
    let (_, r) = author_link(link.as_ref())?;
    let icon = read_icon(r, Path::new(path))?;
    let token = modhost::token(&root_dir(g, cx), &r.server).ok_or_else(|| format!("Sign in to {} first.", r.server))?;
    modhost::set_icon(r, &token, &icon)
}

fn applied(profile: &str, out: Outcome) -> PackApplied {
    PackApplied { profile: profile.to_string(), problems: out.problems, pending: out.pending }
}

impl<G: PackGame> ModpackOps for G {
    fn check(&self, app: &Core, profile: &str) -> Res<Option<PackStatus>> {
        let cx = Cx { app: Some(app), st: self.state(app) };
        Ok(link_of(self, &cx, profile)?.filter(|l| !l.author).map(|l| status(self, &cx, profile, &l)))
    }

    fn apply(&self, app: &Core, profile: &str, revision: &str, choices: &HashMap<String, bool>) -> Res<PackApplied> {
        let cx = Cx { app: Some(app), st: self.state(app) };
        let origin = link_of(self, &cx, profile)?.ok_or("This profile does not follow a modpack.")?.origin;
        let remote = fetch_remote(self, &cx, &origin, revision)?;
        let out = apply(self, &cx, profile, &remote, Some(choices), &crate::common::mods::emitter(app))?;
        Ok(applied(profile, out))
    }

    fn subscribe(&self, app: &Core, origin: Origin, name: &str) -> Res<PackApplied> {
        let cx = Cx { app: Some(app), st: self.state(app) };
        let (id, out) = subscribe(self, &cx, origin, name, &crate::common::mods::emitter(app))?;
        Ok(applied(&id, out))
    }

    fn share_options(&self, app: &Core, profile: &str) -> Res<ShareOptions> {
        share::options(self, &Cx { app: Some(app), st: self.state(app) }, profile)
    }

    fn share(&self, app: &Core, req: &ShareRequest) -> Res<Shared> {
        share::share(self, &Cx { app: Some(app), st: self.state(app) }, req)
    }

    fn read_code(&self, app: &Core, code: &Shared) -> Res<CodePreview> {
        share::preview(self, &Cx { app: Some(app), st: self.state(app) }, code)
    }

    fn import_code(&self, app: &Core, code: &Shared, name: &str) -> Res<PackApplied> {
        let cx = Cx { app: Some(app), st: self.state(app) };
        let (id, out) = share::import(self, &cx, code, name, &crate::common::mods::emitter(app))?;
        Ok(applied(&id, out))
    }

    fn link_info(&self, app: &Core, link: &str) -> Res<PackLinkInfo> {
        link_info(self, &Cx { app: Some(app), st: self.state(app) }, link)
    }

    fn servers(&self, app: &Core) -> Res<Vec<PackServer>> {
        Ok(servers(self, &Cx { app: Some(app), st: self.state(app) }))
    }

    fn contents(&self, app: &Core, profile: &str) -> Res<PackContents> {
        contents(self, &Cx { app: Some(app), st: self.state(app) }, profile)
    }

    fn makeup(&self, app: &Core, profile: &str) -> Res<Option<PackMakeup>> {
        makeup(self, &Cx { app: Some(app), st: self.state(app) }, profile)
    }

    fn author_status(&self, app: &Core, profile: &str) -> Res<Option<AuthorStatus>> {
        author_status(self, &Cx { app: Some(app), st: self.state(app) }, profile)
    }

    fn publish(&self, app: &Core, req: PublishRequest) -> Res<PushOutcome> {
        publish(self, &Cx { app: Some(app), st: self.state(app) }, req)
    }

    fn push(&self, app: &Core, profile: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome> {
        push(self, &Cx { app: Some(app), st: self.state(app) }, profile, changelog, overwrite)
    }

    fn set_readme(&self, app: &Core, profile: &str, path: &str) -> Res<()> {
        set_readme(self, &Cx { app: Some(app), st: self.state(app) }, profile, path)
    }

    fn set_icon(&self, app: &Core, profile: &str, path: &str) -> Res<()> {
        set_icon(self, &Cx { app: Some(app), st: self.state(app) }, profile, path)
    }
}
