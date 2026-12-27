//! Games whose mods are archives Strata keeps once each in a mods folder (`store`), where a profile
//! is the mods it uses in priority order, and that load mods only from their own folder, so the
//! profile in use is put there (`place`). Mods come from Nexus Mods or archives on disk, and an
//! archive may carry a FOMOD installer (`fomod`). Each such game says what is its own through
//! `Hooks`: where it is, how an archive's files lay out, where each goes in the game folder, and
//! what else it writes for a profile.

pub mod fomod;
mod install;
mod modpack;
pub mod place;
pub mod store;

pub use install::{LinkInfo, Waiting};
pub use modpack::Pack;
#[cfg(test)]
pub(crate) use install::CANCELLED;

use crate::common::game::{GameDef, LaunchRequest, Launched};
use crate::common::mods::{InstallResult, InstalledBy, Issue, IssueKind, LoaderInfo, ModRow, Scan};
use crate::common::profiles::{self, NewProfile, ProfileFile, ProfileHeader, ProfileSummary};
use crate::common::Severity;
use crate::context::Core;
use crate::util::{now, read_json, write_json, Ctx, Res};
use fomod::{FilesCtx, Selections, View};
use install::{Incoming, Session};
use place::Report;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use crate::common::ops::{Ops, OpsGuard};
use std::sync::{Arc, Mutex, MutexGuard};
use ts_rs::TS;

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The settings every such game has. A game with more flattens these into its own.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "DeploySettings")]
pub struct Common {
    /// Overrides the detected game folder. Empty means "detect".
    pub game_dir: String,
    /// Where installed mods are kept. Empty means Strata's own folder for the game. On the game's
    /// drive, putting mods in the game folder takes no time or space.
    pub mods_dir: String,
    #[ts(optional)]
    pub active_profile: Option<String>,
    /// Mod sources the user turned off, by id.
    pub disabled_sources: Vec<String>,
}

pub trait Settings: Clone + Default + Serialize + DeserializeOwned + Send + Sync + 'static {
    fn common(&self) -> &Common;
    fn common_mut(&mut self) -> &mut Common;
}

impl Settings for Common {
    fn common(&self) -> &Common {
        self
    }
    fn common_mut(&mut self) -> &mut Common {
        self
    }
}

/// Where the game and its mods are. A game that knows more flattens this into its own.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "DeployLocation")]
pub struct Location {
    pub game_dir: Option<String>,
    pub exe: Option<String>,
    pub mods_dir: String,
    /// The mods folder is on the game's drive, so mods go into the game folder as hard links.
    pub links: bool,
    /// Things the user should fix in Settings.
    pub problems: Vec<String>,
}

impl Location {
    /// The game folder `common` names or else `find` finds, with its program at `exe` (relative to
    /// it), and the mods folder: the one `common` names, or `mods` in the game's data folder.
    pub fn detect(name: &str, common: &Common, data_dir: &Path, find: impl FnOnce() -> Option<PathBuf>, exe: &str) -> Location {
        let chosen = Some(common.game_dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from);
        let game_dir = chosen.or_else(find);
        let mods_dir = Some(common.mods_dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| data_dir.join("mods"));
        let mut loc = Location { mods_dir: mods_dir.display().to_string(), ..Default::default() };
        let Some(dir) = game_dir else {
            loc.problems.push(format!("{name} was not found. Set its folder in Settings."));
            return loc;
        };
        let program = dir.join(exe);
        if program.is_file() {
            loc.exe = Some(program.display().to_string());
        } else {
            loc.problems.push(format!("{} has no {exe}. Check the game folder in Settings.", dir.display()));
        }
        loc.links = crate::files::same_volume(&dir, &mods_dir);
        loc.game_dir = Some(dir.display().to_string());
        loc
    }

    pub fn game_dir(&self) -> Option<PathBuf> {
        self.game_dir.as_ref().map(PathBuf::from)
    }

    pub fn mods_dir(&self) -> PathBuf {
        PathBuf::from(&self.mods_dir)
    }
}

pub trait Env: Clone + Serialize + Send + 'static {
    fn loc(&self) -> &Location;
}

impl Env for Location {
    fn loc(&self) -> &Location {
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub key: String,
    pub enabled: bool,
}

/// A profile: the mods it uses, lowest priority first, so a later mod's files win.
pub trait Profile: ProfileFile + Clone + Send {
    fn mods(&self) -> &[ModEntry];
    fn mods_mut(&mut self) -> &mut Vec<ModEntry>;
}

/// The profile of a game that keeps nothing beside its mods.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plain {
    #[serde(flatten)]
    pub header: ProfileHeader,
    pub mods: Vec<ModEntry>,
}

impl ProfileFile for Plain {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

impl Profile for Plain {
    fn mods(&self) -> &[ModEntry] {
        &self.mods
    }
    fn mods_mut(&mut self) -> &mut Vec<ModEntry> {
        &mut self.mods
    }
}

/// How a launch starts the game.
pub enum Start {
    Program(PathBuf),
    /// Steam starts the game with this app id.
    Steam(u32),
}

/// What a game has of its own.
pub trait Hooks: Send + Sync + Sized + 'static {
    type Settings: Settings;
    type Env: Env;
    type Profile: Profile;

    fn def(&self) -> &'static GameDef;
    /// Finds the game with these settings. `data_dir` is the game's data folder.
    fn env(&self, settings: &Self::Settings, data_dir: &Path) -> Self::Env;
    /// The game's processes, while it runs.
    fn running(&self) -> Vec<u32>;
    /// The files of an unpacked archive without an installer, each with its place in the mod's
    /// folder. A file the game needs beside them can be written into `staged` and listed too.
    /// `name` is the mod's.
    fn layout(&self, staged: &Path, name: &str) -> Res<Vec<(PathBuf, String)>>;
    /// Where a file of a mod's folder goes, relative to the game folder.
    fn target(&self, env: &Self::Env, rel: &str) -> String;
    /// How a launch starts the game.
    fn start(&self, settings: &Self::Settings, env: &Self::Env, vanilla: bool) -> Option<Start> {
        let _ = (settings, vanilla);
        env.loc().exe.as_ref().map(|e| Start::Program(PathBuf::from(e)))
    }
    /// The files a mod's row names, such as Skyrim's plugins.
    fn files(&self, _dir: &Path) -> Vec<String> {
        Vec::new()
    }
    /// Writes what the game reads beside its folder, once the profile's mods are in it. Returns
    /// where the profile's list was written for the game, if it was.
    fn applied(&self, _eng: &Engine<Self>, _env: &Self::Env, _p: &Self::Profile) -> Res<Option<PathBuf>> {
        Ok(None)
    }
    /// Fills in a profile that starts with no mods.
    fn fresh(&self, _eng: &Engine<Self>, _env: &Self::Env, _p: &mut Self::Profile) {}
    /// A mod went into the profile; `dir` is its folder.
    fn added(&self, _p: &mut Self::Profile, _dir: &Path) {}
    /// The mods `keys` left the profile; their folders are still there.
    fn removed(&self, _eng: &Engine<Self>, _env: &Self::Env, _p: &mut Self::Profile, _keys: &[String]) {}
    /// What installers ask about the profile.
    fn fomod_context(&self, eng: &Engine<Self>, env: &Self::Env, p: &Self::Profile) -> FilesCtx {
        FilesCtx { dirs: eng.enabled_mods(env, p).into_iter().map(|(_, d)| d).collect(), ..Default::default() }
    }
    /// Adds a mod's folder, before the profile has the mod, to what installers ask about.
    fn join_context(&self, ctx: &mut FilesCtx, dir: &Path) {
        ctx.dirs.push(dir.to_path_buf());
    }
    /// The list the profile keeps beside its mods, such as Skyrim's plugin load order, as its
    /// modpacks carry it (see [`Pack`]): what the mods in the folders `mods` bring to it.
    fn list_text(&self, _eng: &Engine<Self>, _env: &Self::Env, _p: &Self::Profile, _mods: &[PathBuf]) -> String {
        String::new()
    }
    /// Whether the profile has a list's entries as `text` has them; with `all`, every one of them.
    fn list_matches(&self, _p: &Self::Profile, _text: &str, _all: bool) -> bool {
        true
    }
    /// Takes a list's entries as `text` has them; the profile's others keep their place.
    fn take_list(&self, _p: &mut Self::Profile, _text: &str) {}
    /// The game's loader, as the Mods page shows it, and problems of the game's own.
    fn checks(&self, _eng: &Engine<Self>, _env: &Self::Env, _p: &Self::Profile, _rows: &[ModRow]) -> (Option<LoaderInfo>, Vec<Issue>) {
        (None, Vec::new())
    }
}

/// What the shared commands ask of such a game (`commands/deploy.rs`).
pub trait DeployOps: Send + Sync {
    fn init(&self, app: &Core) -> Res<Init>;
    /// Saves the game's settings, given as its own settings type, and returns its `Env`.
    fn save_settings(&self, app: &Core, settings: serde_json::Value) -> Res<serde_json::Value>;
    /// Puts the profile's mods in the order of `keys`; mods it leaves out keep their place at the end.
    fn order_mods(&self, profile: &str, keys: &[String]) -> Res<Scan>;
    /// Asks Nexus Mods for newer files of the profile's mods; the scan shows them.
    fn check_updates(&self, profile: &str) -> Res<Scan>;
    /// Installs an archive from disk, from no source.
    fn install_file(&self, app: &Core, profile: &str, path: &Path) -> Res<InstallResult>;
    /// Installs a mod again from the archive it came from, asking its installer's questions again.
    fn reinstall(&self, app: &Core, profile: &str, key: &str) -> Res<InstallResult>;
    /// Puts the profile in use in the game folder again.
    fn deploy(&self) -> Res<Report>;
    /// Takes every mod out of the game folder, putting back what they replaced.
    fn purge(&self) -> Res<Report>;
    fn fomod_waiting(&self) -> Vec<Waiting>;
    fn fomod_view(&self, session: u64, selections: &Selections) -> Res<View>;
    /// Answers an installer: the choices to install, or None to cancel.
    fn fomod_answer(&self, session: u64, selections: Option<Selections>) -> Res<()>;
    fn nexus_link_info(&self, link: &str) -> Res<LinkInfo>;
    /// Installs a Nexus file: through the API for Premium members, else with the key of the
    /// nxm:// link the site's Mod Manager Download button sent.
    fn nexus_install(&self, app: &Core, profile: &str, mod_id: u64, file_id: u64, link: Option<&str>) -> Res<InstallResult>;
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "DeployInit")]
pub struct Init {
    /// The game's own settings type.
    #[ts(type = "unknown")]
    pub settings: serde_json::Value,
    /// The game's own `Env` type.
    #[ts(type = "unknown")]
    pub env: serde_json::Value,
    pub profiles: Vec<ProfileSummary>,
    pub active: String,
}

/// One such game's state, which its `Game` keeps among the core's.
pub struct Engine<H: Hooks> {
    pub game: H,
    /// `<app data>/<game id>`.
    pub data_dir: PathBuf,
    /// `<app data>`, which holds the Nexus Mods key.
    pub root_dir: PathBuf,
    settings: Mutex<H::Settings>,
    /// Held while profile files, the mods folder or the game folder change.
    ops: Ops,
    /// What the last plans would install, by download address or `install::pending_key`.
    planned: Mutex<HashMap<String, Incoming>>,
    /// Newer versions the last update check found, by mod key.
    latest: Mutex<HashMap<String, String>>,
    sessions: Mutex<HashMap<u64, Arc<Session>>>,
    /// What the last deployment of the profile in use left undone.
    note: Mutex<Option<String>>,
}

fn sample(list: &[String]) -> String {
    let mut s = list.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 3 {
        s.push_str(&format!(" and {} more", list.len() - 3));
    }
    s
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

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

impl<H: Hooks> Engine<H> {
    pub fn new(game: H, root: &Path) -> Self {
        let data_dir = root.join(game.def().id);
        let settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let ops = Ops::new(&data_dir);
        Engine {
            game,
            data_dir,
            root_dir: root.to_path_buf(),
            settings: Mutex::new(settings),
            ops,
            planned: Mutex::default(),
            latest: Mutex::default(),
            sessions: Mutex::default(),
            note: Mutex::default(),
        }
    }

    pub fn settings(&self) -> MutexGuard<'_, H::Settings> {
        guard(&self.settings)
    }

    /// Writes the settings as they are, without moving anything.
    pub fn store_settings(&self, s: H::Settings) -> Res<()> {
        write_json(&self.data_dir.join("settings.json"), &s)?;
        *self.settings() = s;
        Ok(())
    }

    pub fn reread(&self) {
        if let Ok(s) = read_json(&self.data_dir.join("settings.json")) {
            *self.settings() = s;
        }
    }

    pub fn lock_ops(&self) -> OpsGuard<'_> {
        self.ops.lock()
    }

    pub fn env(&self) -> H::Env {
        let s = self.settings().clone();
        self.game.env(&s, &self.data_dir)
    }

    pub fn active(&self) -> Option<String> {
        self.settings().common().active_profile.clone()
    }

    pub fn name(&self) -> &'static str {
        self.game.def().name
    }

    pub fn load_profile(&self, id: &str) -> Res<H::Profile> {
        profiles::load(&self.data_dir, id)
    }

    pub fn save_profile(&self, p: &mut H::Profile) -> Res<()> {
        profiles::save(&self.data_dir, p)
    }

    pub fn active_profile(&self) -> Res<H::Profile> {
        self.load_profile(&self.active().ok_or("No profile is in use.")?)
    }

    /// The profile's enabled mods whose folders are there, lowest priority first.
    pub fn enabled_mods(&self, env: &H::Env, p: &H::Profile) -> Vec<(String, PathBuf)> {
        let dir = env.loc().mods_dir();
        p.mods().iter().filter(|m| m.enabled).map(|m| (m.key.clone(), dir.join(&m.key))).filter(|(_, d)| d.is_dir()).collect()
    }

    /// The files Strata put in the game folder, by lowercase path, with the mod each came from.
    pub fn placed(&self) -> BTreeMap<String, String> {
        place::placed(&place::record_path(&self.data_dir))
    }

    /// The names of the installed mods, which settings files usually carry.
    pub fn mod_names(&self) -> Vec<String> {
        store::load(&self.data_dir).into_values().map(|m| m.name).collect()
    }

    pub fn is_running(&self) -> bool {
        !self.game.running().is_empty()
    }

    /// Makes the game folder hold `mods` and nothing else Strata put there.
    fn place(&self, env: &H::Env, game_dir: &Path, mods: &[(String, PathBuf)]) -> Res<Report> {
        let target = |rel: &str| self.game.target(env, rel);
        place::deploy(&place::record_path(&self.data_dir), game_dir, mods, &target, env.loc().links)
    }

    fn set_note(&self, note: Option<String>) {
        *guard(&self.note) = note;
    }

    /// Puts the profile in the game folder, and whatever the game reads beside it. While the game
    /// runs, or before it is found, nothing is touched and the Mods page says so.
    pub fn apply(&self, p: &H::Profile) -> Res<(Report, Option<PathBuf>)> {
        let env = self.env();
        let Some(game_dir) = env.loc().game_dir() else {
            self.set_note(Some(format!("Strata cannot find {}, so the mods are not in the game. Set its folder in Settings.", self.name())));
            return Ok((Report::default(), None));
        };
        if self.is_running() {
            self.set_note(Some(format!("{} was running, so the game folder does not have the latest changes yet. They go in when the game is closed and the mods change again, or at the next launch.", self.name())));
            return Ok((Report::default(), None));
        }
        let report = self.place(&env, &game_dir, &self.enabled_mods(&env, p))?;
        let written = self.game.applied(self, &env, p)?;
        let mut notes = Vec::new();
        if !report.blocked.is_empty() {
            let n = report.blocked.len();
            notes.push(format!("{n} mod file{} could not go into the game folder because something else is in the way: {}.", plural(n), sample(&report.blocked)));
        }
        if !report.left.is_empty() {
            let n = report.left.len();
            notes.push(format!("{n} file{} Strata put in the game folder changed since, so Strata left {}: {}.", plural(n), if n == 1 { "it" } else { "them" }, sample(&report.left)));
        }
        self.set_note((!notes.is_empty()).then(|| notes.join(" ")));
        Ok((report, written))
    }

    pub fn apply_if_active(&self, p: &H::Profile) -> Res<()> {
        if self.active().as_deref() == Some(p.header().id.as_str()) {
            self.apply(p)?;
        }
        Ok(())
    }

    fn used_keys(&self) -> HashSet<String> {
        profiles::list::<H::Profile>(&self.data_dir).into_iter().flat_map(|p| p.mods().iter().map(|m| m.key.clone()).collect::<Vec<_>>()).collect()
    }

    /// Removes the mods no profile uses any more.
    fn collect_unused(&self, env: &H::Env) -> Res<()> {
        store::collect(&self.data_dir, &env.loc().mods_dir(), &self.used_keys()).map(|_| ())
    }

    pub fn create_profile(&self, req: &NewProfile) -> Res<String> {
        let copy = req.copy_of.as_deref().map(|id| self.load_profile(id)).transpose()?;
        let env = self.env();
        let p: H::Profile = profiles::create(&self.data_dir, &req.name, |p: &mut H::Profile, _| {
            match copy {
                Some(src) => {
                    let header = p.header().clone();
                    *p = src;
                    *p.header_mut() = header;
                }
                None => self.game.fresh(self, &env, p),
            }
            Ok(())
        })?;
        Ok(p.header().id.clone())
    }

    pub fn switch_profile(&self, id: &str) -> Res<Option<String>> {
        let _ops = self.lock_ops();
        let p = self.load_profile(id)?;
        let mut s = self.settings().clone();
        s.common_mut().active_profile = Some(id.to_string());
        self.store_settings(s)?;
        let (_, written) = self.apply(&p)?;
        Ok(written.map(|w| w.display().to_string()))
    }

    /// Called with the profile lock held.
    pub fn delete_profile(&self, id: &str) -> Res<()> {
        profiles::delete(&self.data_dir, id)?;
        self.collect_unused(&self.env())
    }

    pub fn launch(&self, id: &str, req: &LaunchRequest) -> Res<Launched> {
        let _ops = self.lock_ops();
        let env = self.env();
        let settings = self.settings().clone();
        let (Some(game_dir), Some(start)) = (env.loc().game_dir(), self.game.start(&settings, &env, req.vanilla)) else {
            return Err(env.loc().problems.first().cloned().unwrap_or_else(|| format!("{} was not found. Set its folder in Settings.", self.name())));
        };
        if self.is_running() {
            return Err(format!("{} is already running.", self.name()));
        }
        let mut p = self.load_profile(id)?;
        let mut warnings = Vec::new();
        if req.vanilla {
            self.place(&env, &game_dir, &[])?;
            self.set_note(Some("The mods were taken out of the game folder for a launch without them. Any change to the mods, or the next launch, puts them back.".into()));
        } else {
            let (r, _) = self.apply(&p)?;
            if !r.blocked.is_empty() {
                let n = r.blocked.len();
                warnings.push(format!("{n} mod file{} could not go into the game folder: {}.", plural(n), sample(&r.blocked)));
            }
        }
        match start {
            Start::Program(program) => {
                let dir = program.parent().map(Path::to_path_buf).unwrap_or(game_dir);
                std::process::Command::new(&program).current_dir(&dir).spawn().map_err(|e| format!("{} could not be started: {e}", program.display()))?;
            }
            Start::Steam(app_id) => crate::util::open_url(&format!("steam://rungameid/{app_id}")).map_err(|e| format!("Steam could not be asked to start {}: {e}", self.name()))?,
        }
        p.header_mut().last_launched = Some(now());
        self.save_profile(&mut p)?;
        Ok(Launched { warnings })
    }

    fn mod_row(&self, key: &str, entry: &ModEntry, stored: Option<&store::StoredMod>, dir: &Path, latest: Option<String>) -> ModRow {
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
            pack_key: stored.and_then(store::StoredMod::pack_key),
            installed_by: if stored.is_some() { InstalledBy::Strata } else { InstalledBy::User },
            enabled: entry.enabled,
            deprecated: false,
            icon: None,
            preview: None,
            folders: vec![dir.display().to_string()],
            files: self.game.files(dir),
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

    pub fn scan(&self, id: &str) -> Res<Scan> {
        let p = self.load_profile(id)?;
        let env = self.env();
        let c = store::load(&self.data_dir);
        let latest = guard(&self.latest).clone();
        let mods_dir = env.loc().mods_dir();
        let name = |k: &str| c.get(k).map_or(k.to_string(), |m| m.name.clone());
        let target = |rel: &str| self.game.target(&env, rel);
        let wins = place::conflicts(&self.enabled_mods(&env, &p), &target);
        let mut issues = Vec::new();
        let mut rows = Vec::new();
        for m in p.mods() {
            let row = self.mod_row(&m.key, m, c.get(&m.key), &mods_dir.join(&m.key), latest.get(&m.key).cloned());
            if row.problem.is_some() {
                issues.push(Issue::new(Severity::Error, IssueKind::NotInstalled, Some(&m.key), format!("{}'s files are gone from the mods folder. Install it again or remove it.", row.name)));
            }
            if let Some(v) = &row.latest {
                let mut i = Issue::new(Severity::Info, IssueKind::UpdateAvailable, Some(&m.key), format!("{} {v} is out.", row.name));
                i.version = Some(v.clone());
                issues.push(i);
            }
            for (other, n) in wins.get(&m.key).into_iter().flatten() {
                issues.push(Issue::new(Severity::Info, IssueKind::DuplicateFiles, Some(&m.key), format!("{} wins over {} for {n} file{}, being lower in the list.", row.name, name(other), plural(*n))).other(other));
            }
            rows.push(row);
        }
        if self.active().as_deref() == Some(id) {
            if let Some(note) = guard(&self.note).clone() {
                issues.push(Issue::new(Severity::Warning, IssueKind::Unusable, None, note));
            }
        }
        let (loader, own) = self.game.checks(self, &env, &p, &rows);
        issues.extend(own);
        Ok(Scan { mods: rows, loader, issues, hidden: Vec::new() })
    }

    pub fn set_enabled(&self, id: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        {
            let _ops = self.lock_ops();
            let mut p = self.load_profile(id)?;
            for m in p.mods_mut().iter_mut().filter(|m| keys.contains(&m.key)) {
                m.enabled = enabled;
            }
            self.save_profile(&mut p)?;
            self.apply_if_active(&p)?;
        }
        self.scan(id)
    }

    pub fn remove(&self, id: &str, keys: &[String]) -> Res<Scan> {
        {
            let _ops = self.lock_ops();
            let env = self.env();
            let mut p = self.load_profile(id)?;
            p.mods_mut().retain(|m| !keys.contains(&m.key));
            self.game.removed(self, &env, &mut p, keys);
            self.save_profile(&mut p)?;
            self.apply_if_active(&p)?;
            self.collect_unused(&env)?;
        }
        self.scan(id)
    }

    fn order(&self, id: &str, keys: &[String]) -> Res<Scan> {
        {
            let _ops = self.lock_ops();
            let mut p = self.load_profile(id)?;
            let mut next: Vec<ModEntry> = keys.iter().filter_map(|k| p.mods().iter().find(|m| &m.key == k).cloned()).collect();
            next.extend(p.mods().iter().filter(|m| !keys.contains(&m.key)).cloned());
            next.dedup_by(|a, b| a.key == b.key);
            *p.mods_mut() = next;
            self.save_profile(&mut p)?;
            self.apply_if_active(&p)?;
        }
        self.scan(id)
    }

    fn save_settings_moving(&self, mut s: H::Settings) -> Res<H::Env> {
        let _ops = self.lock_ops();
        let old = self.env();
        s.common_mut().active_profile = self.active();
        let new = self.game.env(&s, &self.data_dir);
        let (from, to) = (old.loc().mods_dir(), new.loc().mods_dir());
        let mut c = store::load(&self.data_dir);
        if from != to && !c.is_empty() {
            if to.starts_with(&from) || from.starts_with(&to) {
                return Err("The new mods folder cannot be inside the old one, or the other way round.".into());
            }
            // Mods leave the game folder before their folders move, and come back after.
            if let Some(game_dir) = old.loc().game_dir() {
                self.place(&old, &game_dir, &[])?;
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
            store::save(&self.data_dir, &c)?;
        }
        self.store_settings(s)?;
        if let Ok(p) = self.active_profile() {
            self.apply(&p)?;
        }
        Ok(self.env())
    }

    /// Lets the webview show installer images from the staging folder.
    fn allow_assets(&self, app: &Core) {
        app.allow_files(&self.env().loc().mods_dir().join(store::STAGING), true);
    }

    fn take_out(&self) -> Res<Report> {
        let _ops = self.lock_ops();
        let env = self.env();
        let game_dir = env.loc().game_dir().ok_or_else(|| format!("{} was not found.", self.name()))?;
        if self.is_running() {
            return Err(format!("Close {} first.", self.name()));
        }
        let r = self.place(&env, &game_dir, &[])?;
        self.set_note(Some("The mods are out of the game folder. Any change to the mods, or the next launch, puts them back.".into()));
        Ok(r)
    }
}

fn to_json<T: Serialize>(v: &T) -> Res<serde_json::Value> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

impl<H: Hooks> DeployOps for Engine<H> {
    fn init(&self, app: &Core) -> Res<Init> {
        {
            let _ops = self.lock_ops();
            if profiles::list::<H::Profile>(&self.data_dir).is_empty() {
                let id = self.create_profile(&NewProfile { name: "Default".into(), copy_of: None, options: serde_json::Value::Null })?;
                let mut s = self.settings().clone();
                s.common_mut().active_profile = Some(id);
                self.store_settings(s)?;
            }
            let list = profiles::list::<H::Profile>(&self.data_dir);
            if !list.iter().any(|p| Some(&p.header().id) == self.active().as_ref()) {
                let mut s = self.settings().clone();
                s.common_mut().active_profile = list.first().map(|p| p.header().id.clone());
                self.store_settings(s)?;
            }
        }
        self.allow_assets(app);
        // Bound first: a guard taken inside the struct below would live until its end, and `env`
        // takes the same lock.
        let settings = to_json(&*self.settings())?;
        Ok(Init { settings, env: to_json(&self.env())?, profiles: profiles::summaries(&self.data_dir, &[]), active: self.active().unwrap_or_default() })
    }

    fn save_settings(&self, app: &Core, settings: serde_json::Value) -> Res<serde_json::Value> {
        let s: H::Settings = serde_json::from_value(settings).map_err(|e| format!("Those settings are not valid: {e}"))?;
        let env = self.save_settings_moving(s)?;
        self.allow_assets(app);
        to_json(&env)
    }

    fn order_mods(&self, profile: &str, keys: &[String]) -> Res<Scan> {
        self.order(profile, keys)
    }

    fn check_updates(&self, profile: &str) -> Res<Scan> {
        guard(&self.latest).clear();
        self.find_updates(profile, None)?;
        self.scan(profile)
    }

    fn install_file(&self, app: &Core, profile: &str, path: &Path) -> Res<InstallResult> {
        self.install_from_disk(app, profile, path)
    }

    fn reinstall(&self, app: &Core, profile: &str, key: &str) -> Res<InstallResult> {
        self.install_again(app, profile, key)
    }

    fn deploy(&self) -> Res<Report> {
        let _ops = self.lock_ops();
        self.apply(&self.active_profile()?).map(|(r, _)| r)
    }

    fn purge(&self) -> Res<Report> {
        self.take_out()
    }

    fn fomod_waiting(&self) -> Vec<Waiting> {
        self.waiting()
    }

    fn fomod_view(&self, session: u64, selections: &Selections) -> Res<View> {
        self.installer_view(session, selections)
    }

    fn fomod_answer(&self, session: u64, selections: Option<Selections>) -> Res<()> {
        self.answer(session, selections)
    }

    fn nexus_link_info(&self, link: &str) -> Res<LinkInfo> {
        self.link_info(link)
    }

    fn nexus_install(&self, app: &Core, profile: &str, mod_id: u64, file_id: u64, link: Option<&str>) -> Res<InstallResult> {
        self.install_nexus(app, profile, mod_id, file_id, link)
    }
}
