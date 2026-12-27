//! Modpacks of these games. Their mods are files on Nexus Mods, in priority order. A modpack also
//! carries two files made from the profile: the choices its mods' installers were given, and the
//! list the game keeps beside its mods (Skyrim's plugin load order), if it keeps one.

use super::fomod::{self, Choice, FilesCtx};
use super::install::{nexus_ids, Incoming, Prepared, Staged};
use super::store::{self, Catalog, StoredMod};
use super::{Engine, Env as _, Hooks, Profile};
use crate::common::game::GameDef;
use crate::common::mods::{ModRef, ProgressFn, NEXUS};
use crate::common::ops::OpsGuard;
use crate::common::profiles::{self, NewProfile, ProfileFile};
use crate::context::Core;
use crate::modpack::engine::{applied_definition, Commit, Cx, Job, Outcome, PackGame, SnapshotMods};
use crate::modpack::*;
use crate::sources::nexus::manager_download_page;
use crate::sources::pending::Pending;
use crate::sources::{Acquire, ModSource};
use crate::util::Res;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

const ROOT: &str = "profile/";
/// What each installer was told, by the mod's key.
const INSTALLERS: &str = "profile/installers.json";

type Installers = BTreeMap<String, Vec<Choice>>;

/// A game's modpacks.
pub struct Pack<H: Hooks> {
    pub def: &'static GameDef,
    pub state: fn(&Core) -> &Engine<H>,
    /// The file for the list the profile keeps beside its mods and what that list is, if the game has one.
    pub list: Option<(&'static str, &'static str)>,
}

/// A mod ready for the profile.
pub enum Fetched {
    /// Another profile uses the same file already: the mod's key.
    Installed(String),
    Prepared(Box<Prepared>),
}

/// What the modpack a profile follows says of a mod installed by hand.
pub(super) struct Member {
    key: String,
    enabled: bool,
    /// The modpack's mods in order, by key.
    order: Vec<String>,
}

/// A mod's key in the merge: its modpack key, or one of its own for an archive from disk.
fn merge_key(c: &Catalog, key: &str) -> String {
    c.get(key).and_then(StoredMod::pack_key).unwrap_or_else(|| format!("local:{key}"))
}

fn merge_keys<P: Profile>(c: &Catalog, p: &P) -> Vec<String> {
    p.mods().iter().map(|m| merge_key(c, &m.key)).collect()
}

fn find<P: Profile>(c: &Catalog, p: &P, pack_key: &str) -> Option<String> {
    p.mods().iter().find(|m| merge_key(c, &m.key) == pack_key).map(|m| m.key.clone())
}

fn put_in_order<P: Profile>(c: &Catalog, p: &mut P, order: &[String]) {
    p.mods_mut().sort_by_key(|m| {
        let key = merge_key(c, &m.key);
        order.iter().position(|k| *k == key).unwrap_or(usize::MAX)
    });
}

fn version_of(m: &StoredMod) -> String {
    match m.nexus_ids() {
        Some((_, file)) if m.version.is_empty() => file.to_string(),
        _ => m.version.clone(),
    }
}

fn to_json(i: &Installers) -> String {
    serde_json::to_string_pretty(i).unwrap_or_default()
}

fn installers_of(data: &Path, d: &Definition) -> Installers {
    let text = d.config.iter().find(|f| f.path == INSTALLERS).and_then(|f| read_blob(data, &f.sha256));
    text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Whether the mods of `packs` that `own` has too were installed with the same choices.
fn same_choices(own: &Installers, packs: &Installers) -> bool {
    own.iter().all(|(k, v)| packs.get(k).is_none_or(|t| t == v))
}

/// The folder of an installed mod that is this file, installed with these choices.
fn same_mod(c: &Catalog, mods_dir: &Path, ids: (u64, u64), choices: Option<&Vec<Choice>>) -> Option<String> {
    c.iter().find(|(k, m)| m.nexus_ids() == Some(ids) && m.fomod.as_ref() == choices && mods_dir.join(k).is_dir()).map(|(k, _)| k.clone())
}

/// Gives a mod the identity `m` has in its modpack.
fn identify(inc: &mut Incoming, m: &PackMod) {
    inc.slot = m.slot.clone();
    if m.slot.is_none() {
        // The page may have replaced its main file since the author installed this one.
        inc.category = Some("MAIN".into());
    }
}

impl<H: Hooks> Engine<H> {
    fn installers<P: Profile>(&self, c: &Catalog, p: &P) -> Installers {
        p.mods().iter().filter_map(|m| c.get(&m.key)).filter_map(|m| Some((m.pack_key()?, m.fomod.clone()?))).collect()
    }

    /// Whether the file is one the profile's modpack still waits for, such as a download only the
    /// user can start. It then goes in as the modpack has it.
    pub(super) fn pack_member(&self, p: &H::Profile, c: &Catalog, inc: &mut Incoming) -> Option<Member> {
        let (mod_id, file_id) = nexus_ids(inc.fetch.as_ref()?).ok()?;
        let d = applied_definition(&self.data_dir, p.header().modpack.as_ref()?)?;
        let (id, file) = (mod_id.to_string(), file_id.to_string());
        let m = d.mods.iter().find(|m| m.source == NEXUS && m.id == id && m.file.as_deref() == Some(file.as_str()))?;
        let key = m.key();
        let old = find(c, p, &key);
        if old.as_ref().and_then(|k| c.get(k)).and_then(StoredMod::nexus_ids) == Some((mod_id, file_id)) {
            return None;
        }
        inc.replaces = old.or(inc.replaces.take());
        inc.answers = installers_of(&self.data_dir, &d).remove(&key);
        identify(inc, m);
        let new = inc.replaces.is_none();
        new.then(|| Member { key, enabled: m.enabled, order: d.mods.iter().map(PackMod::key).collect() })
    }

    /// Puts a mod that just joined the profile where its modpack has it.
    pub(super) fn settle_member(&self, p: &mut H::Profile, key: &str, m: Member) {
        let c = store::load(&self.data_dir);
        let keys = merge_keys(&c, p);
        let before: Vec<String> = keys.iter().filter(|k| **k != m.key).cloned().collect();
        let order = arrange(&m.order, &before, false, &keys.into_iter().collect(), |_| false);
        put_in_order(&c, p, &order);
        if let Some(e) = p.mods_mut().iter_mut().find(|e| e.key == key) {
            e.enabled = m.enabled;
        }
    }

    /// Downloads and unpacks one of the modpack's mods; None when the user has to download it.
    fn get(&self, c: &Catalog, m: &PackMod, out: &mut Outcome, progress: ProgressFn) -> Res<Option<(PathBuf, Staged, Incoming)>> {
        let file = ModRef::new(NEXUS, &m.id, m.file.clone());
        let (mod_id, file_id) = nexus_ids(&file)?;
        let kept = c.values().find(|s| s.nexus_ids() == Some((mod_id, file_id))).and_then(|s| Some((s.clone(), PathBuf::from(s.archive.as_ref()?)))).filter(|(_, a)| a.is_file());
        let (archive, mut inc) = match kept {
            Some((s, archive)) => (archive, Incoming::from(s)),
            None => match self.nexus_source()?.acquire(&file) {
                Ok(Acquire::Download { url }) => {
                    let inc = self.nexus_incoming(mod_id, file_id)?;
                    (self.download(&url, &inc, m.label(), progress)?, inc)
                }
                // Without a key or an answer from the API, the file's page still offers it.
                other => {
                    let pending = match other {
                        Ok(Acquire::Pending(p)) => p,
                        _ => Pending { mod_ref: file, name: String::new(), page_url: manager_download_page(self.nexus_game()?.domain, mod_id, file_id), file_name: None, hash: None },
                    };
                    out.pending.push(Pending { name: m.label().to_string(), ..pending });
                    return Ok(None);
                }
            },
        };
        identify(&mut inc, m);
        progress(m.label(), "install", 0, None);
        Ok(Some((archive.clone(), self.unpack(&archive)?, inc)))
    }
}

impl<H: Hooks> PackGame for Pack<H> {
    type State = Engine<H>;
    type Fetched = Vec<(String, Fetched)>;

    fn state<'a>(&self, app: &'a Core) -> &'a Engine<H> {
        (self.state)(app)
    }

    fn community(&self) -> &'static str {
        self.def.community.unwrap_or(self.def.id)
    }

    fn title(&self) -> &'static str {
        self.def.name
    }

    fn data_dir<'a>(&self, st: &'a Engine<H>) -> &'a Path {
        &st.data_dir
    }

    fn lock<'a>(&self, st: &'a Engine<H>) -> OpsGuard<'a> {
        st.lock_ops()
    }

    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Nexus]
    }

    fn ordered(&self) -> bool {
        true
    }

    fn config_root(&self) -> &'static str {
        ROOT
    }

    fn file_name(&self, path: &str) -> Option<&'static str> {
        if path == INSTALLERS {
            return Some("the choices made in installers");
        }
        self.list.filter(|l| l.0 == path).map(|l| l.1)
    }

    fn files_dir(&self, cx: &Cx<Engine<H>>, profile: &str) -> Res<PathBuf> {
        profiles::path(&cx.st.data_dir, profile)
    }

    fn config_rule(&self, path: &str) -> bool {
        self.file_name(path).is_some()
    }

    fn profile_files(&self, cx: &Cx<Engine<H>>, profile: &str, mods: &[PackMod]) -> Res<Vec<(String, String)>> {
        let st = cx.st;
        let (p, c, env) = (st.load_profile(profile)?, store::load(&st.data_dir), st.env());
        let keys: HashSet<String> = mods.iter().map(PackMod::key).collect();
        let mut out = Vec::new();
        let mut installers = st.installers(&c, &p);
        installers.retain(|k, _| keys.contains(k));
        if !installers.is_empty() {
            out.push((INSTALLERS.to_string(), to_json(&installers)));
        }
        if let Some((path, _)) = self.list {
            let dirs: Vec<PathBuf> = p.mods().iter().filter(|m| keys.contains(&merge_key(&c, &m.key))).map(|m| env.loc().mods_dir().join(&m.key)).collect();
            let text = st.game.list_text(st, &env, &p, &dirs);
            if !text.is_empty() {
                out.push((path.to_string(), text));
            }
        }
        Ok(out)
    }

    /// The modpack's own copy where the profile agrees with it on the mods it has, so the
    /// subscriber's own mods do not count as changes.
    fn local_file(&self, cx: &Cx<Engine<H>>, profile: &str, path: &str, base: Option<&str>, remote: &str) -> Option<String> {
        let base = base?;
        let st = cx.st;
        let p = st.load_profile(profile).ok()?;
        if path == INSTALLERS {
            let own = st.installers(&store::load(&st.data_dir), &p);
            let agrees = |text: &str| serde_json::from_str(text).is_ok_and(|t| same_choices(&own, &t));
            return Some(if agrees(remote) { remote.into() } else if agrees(base) { base.into() } else { to_json(&own) });
        }
        if st.game.list_matches(&p, remote, true) {
            return Some(remote.into());
        }
        if st.game.list_matches(&p, base, false) {
            return Some(base.into());
        }
        let env = st.env();
        let dirs: Vec<PathBuf> = p.mods().iter().map(|m| env.loc().mods_dir().join(&m.key)).collect();
        Some(st.game.list_text(st, &env, &p, &dirs))
    }

    /// `fetch` installed the mods with the modpack's choices already.
    fn write_file(&self, cx: &Cx<Engine<H>>, profile: &str, path: &str, bytes: &[u8]) -> Res<()> {
        if path == INSTALLERS {
            return Ok(());
        }
        let st = cx.st;
        let mut p = st.load_profile(profile)?;
        st.game.take_list(&mut p, &String::from_utf8_lossy(bytes));
        st.save_profile(&mut p)?;
        if st.active().as_deref() == Some(profile) {
            st.game.applied(st, &st.env(), &p)?;
        }
        Ok(())
    }

    fn local_mods(&self, cx: &Cx<Engine<H>>, profile: &str, _members: &HashSet<String>) -> Res<Vec<LocalMod>> {
        let (p, c) = (cx.st.load_profile(profile)?, store::load(&cx.st.data_dir));
        Ok(p.mods()
            .iter()
            .map(|e| {
                let m = c.get(&e.key).cloned().unwrap_or_default();
                let name = if m.name.is_empty() { e.key.clone() } else { m.name.clone() };
                LocalMod {
                    key: merge_key(&c, &e.key),
                    name: name.clone(),
                    label: name,
                    version: version_of(&m),
                    file: m.nexus_ids().map(|(_, f)| f.to_string()),
                    enabled: e.enabled,
                    from_source: m.pack_key().is_some(),
                }
            })
            .collect())
    }

    fn snapshot_mods(&self, cx: &Cx<Engine<H>>, profile: &str) -> Res<SnapshotMods> {
        let (p, c) = (cx.st.load_profile(profile)?, store::load(&cx.st.data_dir));
        let mut out = SnapshotMods::default();
        for e in p.mods() {
            match c.get(&e.key).and_then(|m| Some((m, m.nexus_ids()?))) {
                Some((m, (id, file))) => out.mods.push(PackMod {
                    source: NEXUS.into(),
                    id: id.to_string(),
                    version: version_of(m),
                    enabled: e.enabled,
                    file: Some(file.to_string()),
                    name: Some(m.name.clone()),
                    slot: m.pack_slot(),
                    ..Default::default()
                }),
                None => out.unshareable.push((merge_key(&c, &e.key), c.get(&e.key).map_or(e.key.clone(), |m| m.name.clone()))),
            }
        }
        Ok(out)
    }

    fn share_mods(&self, cx: &Cx<Engine<H>>, profile: &str) -> Res<Vec<ShareMod>> {
        let local = self.local_mods(cx, profile, &HashSet::new())?;
        Ok(local
            .into_iter()
            .map(|m| ShareMod { key: m.key, name: m.label, version: m.version, unshareable: (!m.from_source).then_some("It was installed from an archive on disk, so others could not download it."), needed_by: vec![] })
            .collect())
    }

    /// Installers ask about the other mods, so the mods that have none are prepared first.
    fn fetch(&self, cx: &Cx<Engine<H>>, profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<Self::Fetched> {
        let st = cx.st;
        let (p, c, env) = (st.load_profile(profile)?, store::load(&st.data_dir), st.env());
        let mods_dir = env.loc().mods_dir();
        let mut packs = installers_of(&st.data_dir, job.remote);
        let own = st.installers(&c, &p);
        let take_choices = job.files.contains(INSTALLERS);

        let mut wanted = job.installs.clone();
        // The mods that stay, with other choices.
        let again: Vec<PackMod> = job
            .remote
            .mods
            .iter()
            .filter(|m| {
                let key = m.key();
                let same_file = || find(&c, &p, &key).and_then(|k| c.get(&k)?.nexus_ids()).is_some_and(|(_, f)| m.file.as_deref() == Some(f.to_string().as_str()));
                let differ = own.get(&key).is_some_and(|o| packs.get(&key).is_some_and(|t| t != o));
                take_choices && differ && !wanted.iter().any(|w| w.key() == key) && same_file()
            })
            .cloned()
            .collect();
        let updates: HashSet<String> = wanted.iter().map(PackMod::key).collect();
        wanted.extend(again);

        let fail = |out: &mut Outcome, m: &PackMod, why: String| {
            let problem = format!("{}: {why}", m.label());
            // A mod that could not be installed again is still there as it was.
            if updates.contains(&m.key()) {
                out.fail(m.key(), problem);
            } else {
                out.problems.push(problem);
            }
        };
        let mut got = Vec::new();
        let mut asking = Vec::new();
        let mut ctx = st.game.fomod_context(st, &env, &p);
        let join = |ctx: &mut FilesCtx, m: &PackMod, dir: &Path| {
            if m.enabled {
                st.game.join_context(ctx, dir);
            }
        };
        let ask = |name: &str, inst: fomod::Installer, ctx: FilesCtx, init: fomod::Selections| match cx.app {
            Some(app) => st.ask(app, name, inst, ctx, init),
            None => Err("its installer has questions".into()),
        };
        for m in &wanted {
            let key = m.key();
            let old = find(&c, &p, &key);
            let theirs = packs.remove(&key);
            let answers = match own.get(&key) {
                Some(o) if !take_choices => Some(o.clone()),
                _ => theirs,
            };
            let ids = ModRef::new(NEXUS, &m.id, m.file.clone());
            if let Some(k) = nexus_ids(&ids).ok().and_then(|ids| same_mod(&c, &mods_dir, ids, answers.as_ref())) {
                join(&mut ctx, m, &mods_dir.join(&k));
                got.push((key, Fetched::Installed(k)));
                continue;
            }
            match st.get(&c, m, out, progress) {
                Ok(Some((archive, staged, mut inc))) => {
                    inc.replaces = old;
                    inc.answers = answers;
                    if fomod::find(&staged.0).is_some() {
                        asking.push((m, archive, staged, inc));
                        continue;
                    }
                    match st.prepare(&archive, staged, inc, || Ok(FilesCtx::default()), &ask) {
                        Ok(done) => {
                            join(&mut ctx, m, &done.out.0);
                            got.push((key, Fetched::Prepared(Box::new(done))));
                        }
                        Err(e) => fail(out, m, e),
                    }
                }
                Ok(None) => drop(out.failed.insert(key)),
                Err(e) => fail(out, m, e),
            }
        }
        for (m, archive, staged, inc) in asking {
            match st.prepare(&archive, staged, inc, || Ok(ctx.clone()), &ask) {
                Ok(done) => {
                    join(&mut ctx, m, &done.out.0);
                    got.push((m.key(), Fetched::Prepared(Box::new(done))));
                }
                Err(e) => fail(out, m, e),
            }
        }
        Ok(got)
    }

    fn commit(&self, cx: &Cx<Engine<H>>, profile: &str, work: Commit<Self::Fetched>, out: &mut Outcome, _progress: ProgressFn) -> Res<()> {
        let st = cx.st;
        let env = st.env();
        let mods_dir = env.loc().mods_dir();
        let mut p = st.load_profile(profile)?;
        let c = store::load(&st.data_dir);
        let gone: Vec<String> = work.removals.iter().filter_map(|k| find(&c, &p, k)).collect();
        p.mods_mut().retain(|m| !gone.contains(&m.key));
        st.game.removed(st, &env, &mut p, &gone);
        let before = merge_keys(&c, &p);

        for (key, item) in work.fetched {
            let done = match item {
                Fetched::Installed(k) if mods_dir.join(&k).is_dir() => {
                    let old = find(&c, &p, &key);
                    st.use_mod(&mut p, old.as_deref(), &k);
                    Ok(k)
                }
                Fetched::Installed(k) => Err(format!("{k}: its files are gone from the mods folder")),
                Fetched::Prepared(m) => {
                    let name = m.inc.name.clone();
                    st.place_mod(&mut p, *m).map_err(|e| format!("{name}: {e}"))
                }
            };
            if let Err(e) = done {
                out.fail(key, e);
            }
        }

        let c = store::load(&st.data_dir);
        let on: HashMap<&String, bool> = work.toggles.iter().filter(|(k, _)| !out.failed.contains(k)).map(|(k, on)| (k, *on)).collect();
        for m in p.mods_mut() {
            if let Some(on) = on.get(&merge_key(&c, &m.key)) {
                m.enabled = *on;
            }
        }
        if let Some((remote, take)) = &work.order {
            let present: HashSet<String> = merge_keys(&c, &p).into_iter().collect();
            put_in_order(&c, &mut p, &arrange(remote, &before, *take, &present, |_| false));
        }
        st.save_profile(&mut p)?;
        st.apply_if_active(&p)?;
        st.collect_unused(&env)
    }

    fn in_use(&self, cx: &Cx<Engine<H>>, profile: &str) -> Option<String> {
        (cx.st.active().as_deref() == Some(profile) && cx.st.is_running()).then(|| self.def.name.to_string())
    }

    fn create_profile(&self, cx: &Cx<Engine<H>>, name: &str, _env: &BTreeMap<String, String>) -> Res<String> {
        cx.st.create_profile(&NewProfile { name: name.into(), copy_of: None, options: serde_json::Value::Null })
    }
}
