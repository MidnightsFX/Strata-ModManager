//! Games modded with BepInEx, such as Valheim and V Rising, or with a loader that works the same
//! way (Hades II's Hell2Modding). Each profile is a folder with its own copy of the loader; mods
//! come from Thunderstore-style sources, Nexus Mods and local folders. A game is a [`BepGame`]
//! made from its [`Def`], and a loader is a [`ModLoader`].

pub mod commands;
pub mod deploy;
pub mod game;
pub mod import;
pub mod install;
pub mod loader;
pub mod local;
pub mod logs;
mod modpack;
pub mod process;
pub mod profile;
pub mod r2code;
pub mod scan;
pub mod settings;

use crate::common::config::ConfigOps;
use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched};
use crate::common::import::{ImportItem, ImportReport, Importer, OtherProfile};
use crate::common::mods::{InstallResult, ModRef, ModsOps, Scan};
use crate::common::process::LaunchPlan;
use crate::common::profiles::{self, NewProfile};
use crate::common::server::ServerOps;
use crate::common::trouble::LogFile;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::sources::index::Index;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::sources::thunderstore::IndexSource;
use crate::sources::{builtin, ModSource, SourceConfig};
use crate::util::{read_json, write_json, Res};
use loader::ModLoader;
use serde::Serialize;
use serde_json::Value;
use settings::Settings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::common::ops::{Ops, OpsGuard};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

/// What sets a game apart.
pub struct Def {
    pub game: &'static GameDef,
    pub app_id: u32,
    /// Its folder in a Steam library, for when the app manifest names none.
    pub folder: &'static str,
    /// The folder in it that has the exe, if it is not the game's folder itself.
    pub bin: Option<&'static str>,
    pub exe: &'static str,
    pub loader: &'static ModLoader,
    /// The loader's package that new profiles get, by its Thunderstore name.
    pub pack: &'static str,
    /// r2modman's folder for the game (Gale's is the Thunderstore community).
    pub r2modman: &'static str,
    /// The address and password to join the server a profile runs, from its server options.
    pub join: Option<fn(&Value) -> Res<Join>>,
    pub server: Option<ServerDef>,
}

impl Def {
    pub fn name(&self) -> &'static str {
        self.game.name
    }

    pub fn community(&self) -> &'static str {
        self.game.community.unwrap_or(self.game.id)
    }
}

/// A game's dedicated server, started with a profile's mods.
pub struct ServerDef {
    pub app_id: u32,
    pub exe: &'static str,
    /// Its folder in a Steam library, for when the app manifest names none.
    pub folder: &'static str,
    /// A copy of the server inside the game's folder, used when the server is not installed.
    pub bundled: Option<&'static str>,
    /// A profile's options as stored (null until first set) with the defaults filled in, or why
    /// they cannot be read.
    pub options: fn(&Value) -> Res<Value>,
    /// The server's arguments for a profile's options, and the log it writes. `dir` is the
    /// profile's folder.
    pub args: fn(&Value, &Path) -> Res<ServerArgs>,
}

/// A server's arguments, and the log it writes.
pub type ServerArgs = (Vec<String>, PathBuf);

/// A server's address and its password, if it has one.
pub type Join = (String, Option<String>);

/// The state of the game `id`, one of this module's.
pub fn state<'a>(app: &'a Core, id: &str) -> Res<&'a BepState> {
    app.games().get(id)?.bepinex(app).ok_or_else(|| format!("{id} is not modded with BepInEx."))
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub id: String,
    pub name: String,
    pub listing_url: String,
    pub custom: bool,
    pub enabled: bool,
    pub packages: usize,
    pub fetched: i64,
    pub loading: bool,
    pub error: Option<String>,
}

pub struct BepState {
    pub def: &'static Def,
    /// `<app data>/<game id>`.
    pub data_dir: PathBuf,
    /// `<app data>`, which holds the Nexus Mods key and Mod Host sign-ins every game shares.
    pub root_dir: PathBuf,
    settings: Mutex<Settings>,
    /// Loaded indexes of the enabled sources, in priority order.
    indexes: RwLock<Vec<Arc<Index>>>,
    status: Mutex<HashMap<String, SourceStatus>>,
    ops: Ops,
}

impl BepState {
    pub fn new(def: &'static Def, root: &Path) -> Self {
        let data_dir = root.join(def.game.id);
        let settings = read_json(&data_dir.join("settings.json")).unwrap_or_default();
        let ops = Ops::new(&data_dir);
        BepState { def, data_dir, root_dir: root.to_path_buf(), settings: Mutex::new(settings), indexes: RwLock::new(vec![]), status: Mutex::new(HashMap::new()), ops }
    }

    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save_settings(&self, s: Settings) -> Res<()> {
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

    /// Every configured source, built-ins first, with whether it is enabled.
    pub fn all_sources(&self) -> Vec<(SourceConfig, bool)> {
        let s = self.settings();
        builtin(self.def.community())
            .into_iter()
            .map(|c| {
                let on = !s.disabled_sources.contains(&c.id);
                (c, on)
            })
            .chain(s.sources.iter().map(|c| (c.clone(), !s.disabled_sources.contains(&c.id))))
            .collect()
    }

    pub fn sources(&self) -> Vec<SourceConfig> {
        self.all_sources().into_iter().filter(|(_, on)| *on).map(|(c, _)| c).collect()
    }

    pub fn indexes(&self) -> Vec<Arc<Index>> {
        self.indexes.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn index(&self, id: &str) -> Option<Arc<Index>> {
        self.indexes().into_iter().find(|i| i.source.id == id)
    }

    /// Puts a freshly built index in place, keeping the sources' priority order.
    pub fn set_index(&self, index: Index) {
        let order: Vec<String> = self.sources().into_iter().map(|s| s.id).collect();
        let mut all = self.indexes.write().unwrap_or_else(|e| e.into_inner());
        all.retain(|i| i.source.id != index.source.id && order.contains(&i.source.id));
        all.push(Arc::new(index));
        all.sort_by_key(|i| order.iter().position(|o| *o == i.source.id).unwrap_or(usize::MAX));
    }

    /// Drops indexes of sources that are gone, off, or now point elsewhere.
    pub fn prune_indexes(&self) {
        let sources = self.sources();
        self.indexes.write().unwrap_or_else(|e| e.into_inner()).retain(|i| sources.contains(&i.source));
    }

    pub fn status(&self) -> MutexGuard<'_, HashMap<String, SourceStatus>> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn statuses(&self) -> Vec<SourceStatus> {
        let st = self.status();
        let indexes = self.indexes();
        let builtins = builtin(self.def.community());
        self.all_sources()
            .into_iter()
            .map(|(c, enabled)| {
                let mut s = st.get(&c.id).cloned().unwrap_or_default();
                let idx = indexes.iter().find(|i| i.source.id == c.id);
                s.packages = idx.map_or(0, |i| i.packages.len());
                s.fetched = idx.map_or(s.fetched, |i| i.fetched());
                s.custom = !builtins.iter().any(|b| b.id == c.id);
                s.id = c.id;
                s.name = c.name;
                s.listing_url = c.listing_url;
                s.enabled = enabled;
                s
            })
            .collect()
    }
}

/// A game: the shared parts, with what sets it apart.
pub struct BepGame {
    pub def: &'static Def,
    /// Keeps the game's state among the core's, under a type of the game's own.
    pub manage: fn(&mut States, BepState),
    pub state: fn(&Core) -> &BepState,
}

impl BepGame {
    fn st<'a>(&self, app: &'a Core) -> &'a BepState {
        (self.state)(app)
    }
}

impl Game for BepGame {
    fn def(&self) -> &'static GameDef {
        self.def.game
    }

    fn manage(&self, states: &mut States, root: &Path) {
        (self.manage)(states, BepState::new(self.def, root));
    }

    fn detect(&self, app: &Core) -> Detected {
        let env = game::detect(self.def, &self.st(app).settings());
        Detected { installed: env.exe.is_some(), dir: env.game_dir }
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        self.st(app).data_dir.clone()
    }

    fn bepinex<'a>(&self, app: &'a Core) -> Option<&'a BepState> {
        Some(self.st(app))
    }

    fn reread(&self, app: &Core) {
        self.st(app).reread();
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        commands::switch_profile(self.st(app), id)?;
        Ok(None)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        commands::create_profile(app, self.st(app), req)
    }

    fn launch(&self, app: &Core, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        commands::launch(app, self.st(app), profile, req)
    }

    fn logs(&self, app: &Core, profile: &str) -> Vec<LogFile> {
        let st = self.st(app);
        profile::load(&st.data_dir, profile).and_then(|p| commands::log_files(st, &p)).unwrap_or_default()
    }

    fn delete_profile(&self, app: &Core, id: &str) -> Res<()> {
        let data = self.data_dir(app);
        process::ensure_profile_free(self.def.loader, &profiles::path(&data, id)?)?;
        profiles::delete(&data, id)
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<OpsGuard<'a>> {
        Some(self.st(app).lock_ops())
    }

    fn importer(&self) -> Option<&dyn Importer> {
        Some(self)
    }

    fn mods(&self) -> Option<&dyn ModsOps> {
        Some(self)
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(self)
    }

    fn config(&self) -> Option<&dyn ConfigOps> {
        Some(self)
    }

    fn server(&self) -> Option<&dyn ServerOps> {
        self.def.server.as_ref().map(|_| self as &dyn ServerOps)
    }

    fn sources(&self, app: &Core) -> Vec<Arc<dyn ModSource>> {
        let st = self.st(app);
        let all = st.indexes();
        let mut out: Vec<Arc<dyn ModSource>> = all.iter().map(|i| Arc::new(IndexSource::new(i.clone(), all.clone(), st.data_dir.clone(), st.root_dir.clone())) as Arc<dyn ModSource>).collect();
        out.extend(crate::sources::shared(self.def.game, app, &self.sources_off(app)));
        out
    }

    fn sources_off(&self, app: &Core) -> Vec<String> {
        self.st(app).settings().disabled_sources.clone()
    }

    fn prepare(&self, app: &Core) -> Vec<String> {
        let st = self.st(app);
        commands::load_indexes_now(app, st, false);
        st.statuses().into_iter().filter_map(|s| Some(format!("{}: {}", s.name, s.error?))).collect()
    }
}

impl ModsOps for BepGame {
    fn scan(&self, app: &Core, profile: &str) -> Res<Scan> {
        commands::mods_scan(self.st(app), profile)
    }

    fn set_enabled(&self, app: &Core, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        commands::mods_set_enabled(self.st(app), profile, keys, enabled)
    }

    fn remove(&self, app: &Core, profile: &str, keys: &[String]) -> Res<Scan> {
        commands::mods_remove(self.st(app), profile, keys)
    }

    fn plan(&self, app: &Core, profile: &str, requests: &[Request]) -> Res<Plan> {
        commands::mods_plan(self.st(app), profile, requests)
    }

    fn plan_updates(&self, app: &Core, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        commands::mods_plan_updates(self.st(app), profile, keys)
    }

    fn install(&self, app: &Core, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        commands::mods_install(app, self.st(app), profile, items)
    }

    fn install_file(&self, app: &Core, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        commands::install_downloaded(self.st(app), profile, fetch, path)
    }
}

impl ConfigOps for BepGame {
    fn dir(&self, app: &Core, profile: &str) -> Res<PathBuf> {
        Ok(commands::profile_dir(self.st(app), profile)?.join(self.def.loader.config_dir))
    }

    fn owners(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        let st = self.st(app);
        let p = profile::load(&st.data_dir, profile)?;
        let mut names: Vec<String> = scan::scan(self.def.loader, &commands::profile_dir(st, profile)?, &p).mods.into_iter().map(|m| m.name).collect();
        names.push(self.def.loader.name.into());
        Ok(names)
    }
}

impl Importer for BepGame {
    fn candidates(&self, app: &Core) -> Vec<OtherProfile> {
        commands::import_candidates(self.st(app))
    }

    fn import(&self, app: &Core, items: &[ImportItem], progress: &dyn Fn(usize, &str)) -> ImportReport {
        commands::import_many(self.st(app), items, progress)
    }
}

impl ServerOps for BepGame {
    fn exe(&self) -> &'static str {
        self.def.server.as_ref().map_or("", |s| s.exe)
    }

    fn steam_app(&self) -> Option<u32> {
        self.def.server.as_ref().map(|s| s.app_id)
    }

    fn installed_dir(&self, app: &Core) -> Option<PathBuf> {
        game::detect(self.def, &self.st(app).settings()).server_dir.map(PathBuf::from)
    }

    fn plan(&self, app: &Core, profile: &str, server_dir: &Path) -> Res<(LaunchPlan, PathBuf)> {
        commands::server_plan(self.st(app), profile, server_dir)
    }

    fn prepare(&self, app: &Core, profile: &str, server_dir: &Path, replace_foreign: bool) -> Res<()> {
        commands::server_prepare(self.st(app), profile, server_dir, replace_foreign)
    }

    fn options(&self, app: &Core, profile: &str) -> Res<Value> {
        commands::server_options(self.st(app), profile)
    }

    fn set_options(&self, app: &Core, profile: &str, options: Value) -> Res<()> {
        commands::set_server_options(self.st(app), profile, options)
    }
}
