//! Installing mods of a deployed game: planning Nexus Mods files and their updates, downloading
//! them, and unpacking an archive into the mods folder, asking its FOMOD installer's questions
//! first when it has one.

use super::fomod::{self, Choice, FilesCtx, Installer, Selections, View};
use super::store::{self, Catalog, StoredMod};
use super::{guard, Engine, Env as _, Hooks, ModEntry, Profile, Settings as _};
use crate::common::game::NexusGame;
use crate::common::mods::{emitter, InstallResult, ModRef, ProgressFn, NEXUS};
use crate::common::profiles::{self, ProfileFile};
use crate::context::{Core, Event};
use crate::sources::nexus::{self, NexusSource};
use crate::sources::resolve::{Plan, PlanItem, Reason, Request};
use crate::sources::{Acquire, ModSource};
use crate::util::{now, Ctx, Res};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use ts_rs::TS;

/// A FOMOD installer waiting for the user's choices.
pub(super) struct Session {
    name: String,
    installer: Installer,
    ctx: FilesCtx,
    /// The choices made last time, to start from.
    initial: Selections,
    answer: mpsc::Sender<Option<Selections>>,
}

/// A mod about to be installed.
#[derive(Debug, Clone, Default)]
pub(super) struct Incoming {
    pub(super) name: String,
    version: String,
    pub(super) fetch: Option<ModRef>,
    file_name: Option<String>,
    pub(super) category: Option<String>,
    author: Option<String>,
    summary: Option<String>,
    page: Option<String>,
    size: u64,
    /// The archive's name on Nexus Mods, to keep the download under.
    archive_name: Option<String>,
    /// The mod of the profile it replaces.
    pub(super) replaces: Option<String>,
    /// Its installer's choices of last time, offered again.
    initial: Option<Vec<Choice>>,
    /// Its installer's choices in the modpack it comes from, taken without asking.
    pub(super) answers: Option<Vec<Choice>>,
    /// See [`StoredMod::slot`].
    pub(super) slot: Option<String>,
}

pub(super) fn nexus_ids(fetch: &ModRef) -> Res<(u64, u64)> {
    let bad = || format!("Not a Nexus Mods file: {} {}", fetch.id, fetch.version.as_deref().unwrap_or_default());
    if fetch.source != NEXUS {
        return Err(bad());
    }
    Ok((fetch.id.parse().map_err(|_| bad())?, fetch.version.as_deref().ok_or_else(bad)?.parse().map_err(|_| bad())?))
}

fn pending_key(fetch: &ModRef) -> String {
    format!("{}:{}:{}", fetch.source, fetch.id, fetch.version.as_deref().unwrap_or_default())
}

/// The mod of the profile a new file of the same Nexus mod replaces: the same file, or the main
/// file when both are main files.
fn replaced_key(c: &Catalog, mods: &[ModEntry], inc: &Incoming) -> Option<String> {
    if let Some(k) = inc.replaces.as_ref().filter(|k| mods.iter().any(|m| &m.key == *k)) {
        return Some(k.clone());
    }
    let (mod_id, _) = nexus_ids(inc.fetch.as_ref()?).ok()?;
    mods.iter().map(|m| &m.key).find(|k| {
        c.get(*k).is_some_and(|s| {
            s.nexus_ids().map(|x| x.0) == Some(mod_id) && ((s.file_name.is_some() && s.file_name == inc.file_name) || (s.category.as_deref() == Some("MAIN") && inc.category.as_deref() == Some("MAIN")))
        })
    }).cloned()
}

static SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The installer's questions waiting for the user, sent as the `fomod` event.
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
pub(crate) const CANCELLED: &str = "its installer was cancelled";

/// Asks a mod's installer's questions: (mod name, installer, what it asks about, choices to start from).
pub(crate) type Ask<'a> = &'a dyn Fn(&str, Installer, FilesCtx, Selections) -> Res<Selections>;

/// What an nxm:// link points at, to show before installing it.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "NexusLinkInfo")]
pub struct LinkInfo {
    pub mod_id: u64,
    pub file_id: u64,
    pub mod_name: String,
    pub file_name: String,
    pub version: String,
}

/// A staging folder, removed when it is dropped unless its files moved on.
pub(super) struct Staged(pub PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A mod whose files are chosen, ready to go in the mods folder.
pub struct Prepared {
    pub(super) inc: Incoming,
    archive: PathBuf,
    choices: Option<Vec<Choice>>,
    pub(super) out: Staged,
}

impl From<StoredMod> for Incoming {
    fn from(m: StoredMod) -> Self {
        Incoming { name: m.name, version: m.version, fetch: m.fetch, file_name: m.file_name, category: m.category, author: m.author, summary: m.summary, page: m.page, initial: m.fomod, slot: m.slot, ..Default::default() }
    }
}

impl<H: Hooks> Engine<H> {
    pub(super) fn nexus_game(&self) -> Res<NexusGame> {
        self.game.def().nexus().ok_or_else(|| format!("{} has no mods on Nexus Mods.", self.name()))
    }

    pub(super) fn nexus_source(&self) -> Res<NexusSource> {
        self.game.def().source(NEXUS, &self.settings().common().disabled_sources)?;
        let n = self.nexus_game()?;
        Ok(NexusSource::new(n.domain, n.id, nexus::load_key(&self.root_dir)))
    }

    /// What Nexus Mods says about a file. A mod's main file takes the mod's name; another file adds
    /// its own name, so a mod's optional files are mods of their own.
    pub(super) fn nexus_incoming(&self, mod_id: u64, file_id: u64) -> Res<Incoming> {
        let n = self.nexus_game()?;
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

    fn plan_files(&self, id: &str, wants: Vec<(Request, Option<String>)>, reason: Reason) -> Res<Plan> {
        let p = self.load_profile(id)?;
        let c = store::load(&self.data_dir);
        let src = self.nexus_source()?;
        let n = self.nexus_game()?;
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
            if reason == Reason::Requested && p.mods().iter().any(|m| c.get(&m.key).and_then(StoredMod::nexus_ids) == Some((mod_id, file_id))) {
                continue;
            }
            let mut inc = self.nexus_incoming(mod_id, file_id)?;
            inc.replaces = replaces;
            inc.replaces = replaced_key(&c, p.mods(), &inc);
            let old = inc.replaces.as_ref().and_then(|k| c.get(k)).map(|s| s.version.clone());
            let fetch = inc.fetch.clone().unwrap_or_default();
            match src.acquire(&fetch)? {
                Acquire::Download { url } => {
                    plan.items.push(PlanItem { full_name: fetch.id.clone(), name: Some(inc.name.clone()), version: inc.version.clone(), source: NEXUS.into(), url: url.clone(), size: inc.size, reason, replaces: old });
                    guard(&self.planned).insert(url, inc);
                }
                Acquire::Pending(pending) => {
                    guard(&self.planned).insert(pending_key(&fetch), inc);
                    plan.pending.push(pending);
                }
                Acquire::Steam { .. } => return Err(format!("{} mods do not come from the Steam Workshop.", self.name())),
            }
        }
        Ok(plan)
    }

    pub fn plan(&self, id: &str, requests: &[Request]) -> Res<Plan> {
        self.plan_files(id, requests.iter().map(|r| (r.clone(), None)).collect(), Reason::Requested)
    }

    /// The profile's Nexus mods with newer files, as (newer file, its version, mod key).
    pub(super) fn find_updates(&self, id: &str, keys: Option<&[String]>) -> Res<Vec<(ModRef, String, String)>> {
        let p = self.load_profile(id)?;
        let c = store::load(&self.data_dir);
        let mine: Vec<(ModRef, String)> = p.mods().iter().filter(|m| keys.is_none_or(|k| k.contains(&m.key))).filter_map(|m| Some((c.get(&m.key)?.fetch.clone()?, m.key.clone()))).collect();
        let refs: Vec<ModRef> = mine.iter().map(|(r, _)| r.clone()).collect();
        let ups = self.nexus_source()?.updates(&refs)?;
        let mut latest = guard(&self.latest);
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

    pub fn plan_updates(&self, id: &str, keys: Option<&[String]>) -> Res<Plan> {
        let wants = self.find_updates(id, keys)?.into_iter().map(|(r, _, key)| (Request { source: NEXUS.into(), full_name: r.id, version: r.version }, Some(key))).collect();
        self.plan_files(id, wants, Reason::Update)
    }

    /// Asks the user the installer's questions and waits for the answer.
    pub(super) fn ask(&self, app: &Core, name: &str, installer: Installer, ctx: FilesCtx, initial: Selections) -> Res<Selections> {
        let (tx, rx) = mpsc::channel();
        let id = SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let waiting = Waiting { game: self.game.def().id.into(), session: id, name: name.to_string(), selections: initial.clone() };
        guard(&self.sessions).insert(id, Arc::new(Session { name: name.to_string(), installer, ctx, initial, answer: tx }));
        app.emit(Event::Fomod(waiting));
        let answer = rx.recv_timeout(Duration::from_secs(6 * 3600));
        guard(&self.sessions).remove(&id);
        match answer {
            Ok(Some(sel)) => Ok(sel),
            Ok(None) => Err(CANCELLED.into()),
            Err(_) => Err("its installer got no answer in time".into()),
        }
    }

    /// Unpacks an archive into a staging folder. A kept download that does not unpack is removed,
    /// so the next try downloads it again.
    pub(super) fn unpack(&self, archive: &Path) -> Res<Staged> {
        let mods_dir = self.env().loc().mods_dir();
        let staged = Staged(store::staging_dir(&mods_dir, "unpack"));
        if let Err(e) = crate::archive::extract(archive, &staged.0) {
            if archive.starts_with(mods_dir.join(store::DOWNLOADS)) {
                let _ = fs::remove_file(archive);
            }
            return Err(e);
        }
        Ok(staged)
    }

    /// Picks an unpacked archive's files, asking its installer's questions if it has one, `ctx`
    /// being what that asks about.
    pub(super) fn prepare(&self, archive: &Path, staged: Staged, inc: Incoming, ctx: impl FnOnce() -> Res<FilesCtx>, ask: Ask) -> Res<Prepared> {
        let (files, choices) = match fomod::find(&staged.0) {
            Some(cfg) => {
                let installer = fomod::parse(&cfg)?;
                let ctx = ctx()?;
                let answers = inc.answers.as_ref().and_then(|a| Some((installer.selections_of(a)?, a.clone())));
                match answers {
                    // Kept as the modpack has them, so they compare equal at the next update.
                    Some((sel, told)) => (installer.files(&sel, &ctx)?, Some(told)),
                    None => {
                        let initial = inc.initial.as_ref().and_then(|k| installer.selections_of(k)).unwrap_or_default();
                        let sel = ask(&inc.name, installer.clone(), ctx.clone(), initial)?;
                        (installer.files(&sel, &ctx)?, Some(installer.choices(&sel, &ctx)))
                    }
                }
            }
            None => (self.game.layout(&staged.0, &inc.name)?, None),
        };
        if files.is_empty() {
            return Err("nothing in it was chosen to install".into());
        }
        let out = Staged(store::staging_dir(&self.env().loc().mods_dir(), "mod"));
        store::gather(&files, &out.0)?;
        Ok(Prepared { inc, archive: archive.to_path_buf(), choices, out })
    }

    /// Puts a prepared mod in the mods folder and in the profile, in place of the mod it replaces.
    /// The caller holds the profile lock, saves the profile and deploys it. Returns the mod's key.
    pub(super) fn place_mod(&self, p: &mut H::Profile, mod_: Prepared) -> Res<String> {
        let mods_dir = self.env().loc().mods_dir();
        let Prepared { inc, archive, choices, out } = mod_;
        let id = p.header().id.clone();
        let mut c = store::load(&self.data_dir);
        let old = replaced_key(&c, p.mods(), &inc);
        let shared = old.as_ref().is_some_and(|k| profiles::list::<H::Profile>(&self.data_dir).iter().any(|o| o.header().id != id && o.mods().iter().any(|m| &m.key == k)));
        let key = match &old {
            Some(k) if !shared => k.clone(),
            _ => store::new_key(&inc.name, &c, &mods_dir),
        };
        store::commit(&out.0, &mods_dir, &key)?;
        let old_archive = c.get(&key).and_then(|m| m.archive.clone());
        let archive = archive.display().to_string();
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
                archive: Some(archive.clone()),
                fomod: choices,
                installed_at: now(),
                slot: inc.slot,
            },
        );
        store::save(&self.data_dir, &c)?;
        if let Some(a) = old_archive.filter(|a| *a != archive && Path::new(a).starts_with(mods_dir.join(store::DOWNLOADS)) && !c.values().any(|m| m.archive.as_deref() == Some(a.as_str()))) {
            let _ = fs::remove_file(a);
        }
        self.use_mod(p, old.as_deref(), &key);
        Ok(key)
    }

    /// Names an installed mod in the profile, in place of `old`.
    pub(super) fn use_mod(&self, p: &mut H::Profile, old: Option<&str>, key: &str) {
        match old.and_then(|k| p.mods().iter().position(|m| m.key == k)) {
            Some(i) => p.mods_mut()[i].key = key.to_string(),
            None => p.mods_mut().push(ModEntry { key: key.to_string(), enabled: true }),
        }
        self.game.added(p, &self.env().loc().mods_dir().join(key));
        let mut latest = guard(&self.latest);
        latest.remove(key);
        if let Some(o) = old {
            latest.remove(o);
        }
    }

    /// Installs an archive as a mod of the profile, in place of the mod it replaces. Returns the
    /// mod's key.
    fn install_archive(&self, id: &str, archive: &Path, mut inc: Incoming, ask: Ask) -> Res<String> {
        let staged = self.unpack(archive)?;
        let p = self.load_profile(id)?;
        let c = store::load(&self.data_dir);
        inc.replaces = replaced_key(&c, p.mods(), &inc);
        let member = self.pack_member(&p, &c, &mut inc);
        if inc.initial.is_none() {
            inc.initial = inc.replaces.as_ref().and_then(|k| c.get(k)).and_then(|m| m.fomod.clone());
        }
        let prepared = self.prepare(archive, staged, inc, || Ok(self.game.fomod_context(self, &self.env(), &p)), ask)?;

        let _ops = self.lock_ops();
        let mut p = self.load_profile(id)?;
        let key = self.place_mod(&mut p, prepared)?;
        if let Some(m) = member {
            self.settle_member(&mut p, &key, m);
        }
        self.save_profile(&mut p)?;
        self.apply_if_active(&p)?;
        self.collect_unused(&self.env())?;
        Ok(key)
    }

    /// Downloads a Nexus file into the kept downloads, unless it is there already.
    pub(super) fn download(&self, url: &str, inc: &Incoming, label: &str, progress: ProgressFn) -> Res<PathBuf> {
        let (mod_id, file_id) = nexus_ids(inc.fetch.as_ref().ok_or("No Nexus Mods file given")?)?;
        let path = store::download_path(&self.env().loc().mods_dir(), mod_id, file_id, inc.archive_name.as_deref().unwrap_or("download"));
        if !path.is_file() {
            let part = PathBuf::from(format!("{}.part", path.display()));
            crate::net::download(url, &part, |done, total| progress(label, "download", done, total))?;
            fs::rename(&part, &path).ctx(|| format!("Could not keep the download at {}", path.display()))?;
        }
        Ok(path)
    }

    fn fetch_and_install(&self, app: &Core, id: &str, url: &str, inc: Incoming, label: &str, progress: ProgressFn) -> Res<String> {
        let path = self.download(url, &inc, label, progress)?;
        progress(label, "install", 0, None);
        self.install_archive(id, &path, inc, &|name, inst, ctx, init| self.ask(app, name, inst, ctx, init))
    }

    pub fn install(&self, app: &Core, id: &str, items: &[PlanItem]) -> Res<InstallResult> {
        let emit = emitter(app);
        let mut errors = Vec::new();
        for it in items {
            let name = it.name.clone().unwrap_or_else(|| it.full_name.clone());
            let Some(inc) = guard(&self.planned).get(&it.url).cloned() else {
                errors.push(format!("{name}: plan the install again"));
                continue;
            };
            if let Err(e) = self.fetch_and_install(app, id, &it.url, inc, &it.full_name, &emit) {
                errors.push(format!("{name}: {e}"));
            }
            emit(&it.full_name, "done", 0, None);
        }
        emit("", "done", 0, None);
        Ok(InstallResult { scan: self.scan(id)?, errors })
    }

    /// Installs a Nexus file the user downloaded on the site.
    pub fn install_downloaded(&self, app: &Core, id: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        let (mod_id, file_id) = nexus_ids(fetch)?;
        let inc = match guard(&self.planned).get(&pending_key(fetch)).cloned() {
            Some(i) => i,
            None => self.nexus_incoming(mod_id, file_id)?,
        };
        self.install_archive(id, path, inc, &|name, inst, ctx, init| self.ask(app, name, inst, ctx, init))?;
        self.result(id)
    }

    fn result(&self, id: &str) -> Res<InstallResult> {
        Ok(InstallResult { scan: self.scan(id)?, errors: Vec::new() })
    }

    pub(super) fn install_from_disk(&self, app: &Core, id: &str, path: &Path) -> Res<InstallResult> {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Mod".into());
        self.install_archive(id, path, Incoming { name: stem, ..Default::default() }, &|name, inst, ctx, init| self.ask(app, name, inst, ctx, init))?;
        self.result(id)
    }

    pub(super) fn install_again(&self, app: &Core, id: &str, key: &str) -> Res<InstallResult> {
        let m = store::load(&self.data_dir).get(key).cloned().ok_or_else(|| format!("Strata did not install {key}."))?;
        let archive = m.archive.clone().map(PathBuf::from).filter(|a| a.is_file()).ok_or_else(|| format!("The archive {} came from is gone. Install it again from its source.", m.name))?;
        let inc = Incoming { replaces: Some(key.to_string()), ..m.into() };
        self.install_archive(id, &archive, inc, &|name, inst, ctx, init| self.ask(app, name, inst, ctx, init))?;
        self.result(id)
    }

    pub(super) fn waiting(&self) -> Vec<Waiting> {
        guard(&self.sessions).iter().map(|(id, s)| Waiting { game: self.game.def().id.into(), session: *id, name: s.name.clone(), selections: s.initial.clone() }).collect()
    }

    fn session(&self, session: u64) -> Res<Arc<Session>> {
        guard(&self.sessions).get(&session).cloned().ok_or_else(|| "That installer is no longer waiting.".to_string())
    }

    pub(super) fn installer_view(&self, session: u64, selections: &Selections) -> Res<View> {
        let s = self.session(session)?;
        Ok(s.installer.view(selections, &s.ctx))
    }

    pub(super) fn answer(&self, session: u64, selections: Option<Selections>) -> Res<()> {
        self.session(session)?.answer.send(selections).map_err(|_| "That installer is no longer waiting.".to_string())
    }

    pub(super) fn link_info(&self, link: &str) -> Res<LinkInfo> {
        self.nexus_source()?;
        let n = self.nexus_game()?;
        let l = nexus::parse_nxm(link)?;
        if l.game != n.domain {
            return Err(format!("That link is for {}, not {}.", l.game, self.name()));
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
    }

    pub(super) fn install_nexus(&self, app: &Core, id: &str, mod_id: u64, file_id: u64, link: Option<&str>) -> Res<InstallResult> {
        let src = self.nexus_source()?;
        let n = self.nexus_game()?;
        let fetch = ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string()));
        let url = match link.map(nexus::parse_nxm).transpose()? {
            Some(l) => {
                let key = nexus::load_key(&self.root_dir).ok_or("Add your Nexus Mods API key in Settings first: Nexus Mods needs it for every download.")?;
                nexus::download_url(&key, n.domain, mod_id, file_id, Some(&l))?
            }
            None => match src.acquire(&fetch)? {
                Acquire::Download { url } => url,
                _ => return Err("Nexus Mods only lets Premium members download through the app. Use Mod Manager Download on the site.".into()),
            },
        };
        let inc = self.nexus_incoming(mod_id, file_id)?;
        let emit = emitter(app);
        let label = inc.name.clone();
        let r = self.fetch_and_install(app, id, &url, inc, &label, &emit);
        emit("", "done", 0, None);
        r?;
        self.result(id)
    }
}

#[cfg(test)]
impl<H: Hooks> Engine<H> {
    /// Installs `archive` as a mod called `name`, answering its installer with `ask`.
    pub fn install_test(&self, id: &str, archive: &Path, name: &str, ask: Ask) -> Res<String> {
        self.install_archive(id, archive, Incoming { name: name.into(), ..Default::default() }, ask)
    }
    /// Installs `archive` as the file `file` of a Nexus mod, given as (name, category, mod id, file id).
    pub fn install_nexus_test(&self, id: &str, archive: &Path, (name, category, mod_id, file_id): (&str, &str, u64, u64), ask: Ask) -> Res<String> {
        let fetch = Some(ModRef::new(NEXUS, &mod_id.to_string(), Some(file_id.to_string())));
        self.install_archive(id, archive, Incoming { name: name.into(), version: "1.0".into(), fetch, file_name: Some(name.into()), category: Some(category.into()), ..Default::default() }, ask)
    }
}
