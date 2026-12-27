//! Skyrim's side of the deploy engine (`common::deploy`): where an archive's files go, the plugin
//! load order each profile keeps, plugins.txt, the script extender and LOOT, and the commands of
//! its Plugins page.

use super::game::{self, Env, Settings};
use super::layout::{self, ROOT};
use super::loadorder::{self, key as plugin_key, Entry, Plugin, Plugins};
use super::{loot, plugin, Edition};
use crate::common::deploy::fomod::FilesCtx;
use crate::common::deploy::{self, store, Engine, ModEntry, Start};
use crate::common::game::GameDef;
use crate::common::mods::{Dependency, InstalledBy, Issue, IssueKind, LoaderInfo, ModRow};
use crate::common::order::SortResult;
use crate::common::profiles::{ProfileFile, ProfileHeader};
use crate::context::Core;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub struct Hooks {
    pub edition: Edition,
    /// %LOCALAPPDATA%; tests give their own so they never write the game's plugins.txt.
    pub local_appdata: Option<PathBuf>,
}

pub type SkyrimState = Engine<Hooks>;

/// Both editions' states, kept as one.
pub struct Editions {
    le: SkyrimState,
    se: SkyrimState,
}

impl Editions {
    pub fn new(root: &Path) -> Self {
        let state = |edition| Engine::new(Hooks { edition, local_appdata: std::env::var_os("LOCALAPPDATA").map(PathBuf::from) }, root);
        Editions { le: state(Edition::Le), se: state(Edition::Se) }
    }
}

pub fn state(app: &Core, e: Edition) -> &SkyrimState {
    let all = app.state::<Editions>();
    match e {
        Edition::Le => &all.le,
        Edition::Se => &all.se,
    }
}

fn st_of<'a>(app: &'a Core, game: &str) -> Res<&'a SkyrimState> {
    Ok(state(app, Edition::of(game)?))
}

/// A profile: the mods it uses and its plugin load order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    /// Lowest priority first: a later mod's files win over an earlier one's.
    pub mods: Vec<ModEntry>,
    /// Plugins in load order. Plugins of mods that are off keep their place.
    pub plugins: Vec<Entry>,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

impl deploy::Profile for Profile {
    fn mods(&self) -> &[ModEntry] {
        &self.mods
    }
    fn mods_mut(&mut self) -> &mut Vec<ModEntry> {
        &mut self.mods
    }
}

/// The plugins the profile can load: the game's own in Data (not those Strata put there) and its
/// enabled mods', a later mod's winning.
fn available(st: &SkyrimState, env: &Env, p: &Profile) -> Plugins {
    let mut out = Plugins::new();
    if let Some(data) = env.data_dir() {
        let placed = st.placed();
        for name in game::plugin_files(&data) {
            if placed.contains_key(&format!("data/{}", name.to_lowercase())) {
                continue;
            }
            let path = data.join(&name);
            out.insert(plugin_key(&name), Plugin { header: plugin::read(&path), name, path, owner: None });
        }
    }
    for (key, dir) in st.enabled_mods(env, p) {
        for name in game::plugin_files(&dir) {
            let path = dir.join(&name);
            out.insert(plugin_key(&name), Plugin { header: plugin::read(&path), name, path, owner: Some(key.clone()) });
        }
    }
    out
}

/// The profile's plugin list tidied against what it can load, with the plugins it loads first.
fn plugin_list(st: &SkyrimState, env: &Env, p: &Profile) -> (Plugins, Vec<String>, Vec<Entry>) {
    let edition = st.game.edition;
    let avail = available(st, env, p);
    let imp = loadorder::implicit(edition, env.game_dir().as_deref(), &avail);
    let list = loadorder::normalize(&p.plugins, &avail, &imp);
    (avail, imp, list)
}

fn write_plugins(st: &SkyrimState, env: &Env, p: &Profile) -> Res<Option<PathBuf>> {
    let Some(local) = env.local_dir() else { return Ok(None) };
    let (avail, imp, list) = plugin_list(st, env, p);
    loadorder::write(st.game.edition, &local, &list, &avail, &imp).map(Some)
}

impl deploy::Hooks for Hooks {
    type Settings = Settings;
    type Env = Env;
    type Profile = Profile;

    fn def(&self) -> &'static GameDef {
        self.edition.def()
    }

    fn env(&self, settings: &Settings, data_dir: &Path) -> Env {
        game::detect(self.edition, settings, data_dir, self.local_appdata.as_deref())
    }

    fn running(&self) -> Vec<u32> {
        game::running(self.edition)
    }

    fn layout(&self, staged: &Path, _name: &str) -> Res<Vec<(PathBuf, String)>> {
        layout::plan(staged)
    }

    /// Files under a mod's `root/` go in the game folder, the rest in Data.
    fn target(&self, _env: &Env, rel: &str) -> String {
        match rel.split_once('/') {
            Some((top, rest)) if top.eq_ignore_ascii_case(ROOT) => rest.to_string(),
            _ => format!("Data/{rel}"),
        }
    }

    fn start(&self, settings: &Settings, env: &Env, vanilla: bool) -> Option<Start> {
        let loader = env.game_dir()?.join(self.edition.script_extender_exe());
        if !vanilla && !settings.skip_script_extender && loader.is_file() {
            Some(Start::Program(loader))
        } else {
            env.loc.exe.as_ref().map(|e| Start::Program(PathBuf::from(e)))
        }
    }

    /// The plugins at the top of a mod folder, where the game finds them.
    fn files(&self, dir: &Path) -> Vec<String> {
        game::plugin_files(dir)
    }

    fn applied(&self, eng: &SkyrimState, env: &Env, p: &Profile) -> Res<Option<PathBuf>> {
        write_plugins(eng, env, p)
    }

    /// The game's own plugins in the order its plugins.txt has them.
    fn fresh(&self, eng: &SkyrimState, env: &Env, p: &mut Profile) {
        let avail = available(eng, env, &Profile::default());
        p.plugins = match env.local_dir().and_then(|l| loadorder::read(self.edition, &l)) {
            Some(list) => list.into_iter().filter(|e| avail.contains_key(&plugin_key(&e.name))).collect(),
            None => loadorder::first_run(self.edition, &avail),
        };
    }

    fn added(&self, p: &mut Profile, dir: &Path) {
        loadorder::add_new(&mut p.plugins, &game::plugin_files(dir));
    }

    /// The plugins of the mods that left go from the load order, unless another mod has them too.
    fn removed(&self, eng: &SkyrimState, env: &Env, p: &mut Profile, keys: &[String]) {
        let gone: Vec<String> = keys.iter().flat_map(|k| game::plugin_files(&env.loc.mods_dir().join(k))).map(|n| plugin_key(&n)).collect();
        let avail = available(eng, env, p);
        p.plugins.retain(|e| !gone.contains(&plugin_key(&e.name)) || avail.contains_key(&plugin_key(&e.name)));
    }

    fn fomod_context(&self, eng: &SkyrimState, env: &Env, p: &Profile) -> FilesCtx {
        let (avail, _, list) = plugin_list(eng, env, p);
        FilesCtx {
            active: loadorder::active(&list, &avail).iter().map(|n| plugin_key(n)).collect(),
            present: avail.keys().cloned().collect(),
            dirs: env.data_dir().into_iter().chain(eng.enabled_mods(env, p).into_iter().map(|(_, d)| d)).collect(),
            is_plugin: plugin::is_plugin,
        }
    }

    fn join_context(&self, ctx: &mut FilesCtx, dir: &Path) {
        let plugins = game::plugin_files(dir).iter().map(|n| plugin_key(n)).collect::<Vec<_>>();
        ctx.active.extend(plugins.iter().cloned());
        ctx.present.extend(plugins);
        ctx.dirs.push(dir.to_path_buf());
    }

    /// The mods' own plugins only: what else is in Data is not the same in every copy of the game.
    fn list_text(&self, eng: &SkyrimState, env: &Env, p: &Profile, mods: &[PathBuf]) -> String {
        let theirs: HashSet<String> = mods.iter().flat_map(|d| game::plugin_files(d)).map(|n| plugin_key(&n)).collect();
        let (_, first, list) = plugin_list(eng, env, p);
        let list: Vec<Entry> = list.into_iter().filter(|e| theirs.contains(&plugin_key(&e.name)) && !first.contains(&e.name)).collect();
        loadorder::to_text(&list)
    }

    fn list_matches(&self, p: &Profile, text: &str, all: bool) -> bool {
        loadorder::holds(&p.plugins, &loadorder::from_text(text), all)
    }

    fn take_list(&self, p: &mut Profile, text: &str) {
        p.plugins = loadorder::take(&p.plugins, &loadorder::from_text(text));
    }

    fn checks(&self, eng: &SkyrimState, env: &Env, p: &Profile, _rows: &[ModRow]) -> (Option<LoaderInfo>, Vec<Issue>) {
        let loader_name = self.edition.script_extender_exe();
        let present = env.game_dir().is_some_and(|d| d.join(loader_name).is_file());
        let managed = eng.enabled_mods(env, p).iter().any(|(_, d)| crate::util::child_ci(d, ROOT).is_some_and(|r| r.join(loader_name).is_file()));
        // Only shown when it is there: the Mods page takes a missing loader to mean no mod loads, but
        // most Skyrim mods load without the script extender.
        let loader = present.then(|| LoaderInfo {
            name: self.edition.script_extender().into(),
            present,
            version: None,
            managed,
            detail: Some(if managed { "from a mod" } else { "in the game folder" }.into()),
        });
        (loader, Vec::new())
    }
}

// ----- Plugins -----

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimPlugin")]
pub struct PluginInfo {
    pub name: String,
    /// The game loads it with the masters, before every other plugin.
    pub master: bool,
    /// It takes no full load order slot (Special Edition).
    pub light: bool,
    pub form_version: u16,
    pub masters: Vec<String>,
    /// The mod it comes from; none for the game's own Data folder.
    pub owner: Option<String>,
    pub owner_name: Option<String>,
    /// The game always loads it, first.
    pub implicit: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimPlugins")]
pub struct PluginsView {
    /// Every plugin the profile can load, as the ordered list shows them.
    pub rows: Vec<ModRow>,
    pub info: Vec<PluginInfo>,
    /// The active plugins in load order.
    pub active: Vec<String>,
    /// The game's plugins.txt, when it has a different order than the profile: another tool or the
    /// game changed it.
    pub game_active: Option<Vec<String>>,
    /// The profile's, to send back with a save.
    #[ts(type = "number")]
    pub revision: u64,
}

fn plugins_view(st: &SkyrimState, id: &str) -> Res<PluginsView> {
    let edition = st.game.edition;
    let p = st.load_profile(id)?;
    let env = st.env();
    let c = store::load(&st.data_dir);
    let (avail, imp, list) = plugin_list(st, &env, &p);
    let active = loadorder::active(&list, &avail);
    let mut rows = Vec::new();
    let mut info = Vec::new();
    for e in list.iter().filter(|e| avail.contains_key(&plugin_key(&e.name))) {
        let pl = &avail[&plugin_key(&e.name)];
        let h = pl.header.as_ref().ok();
        let implicit = imp.iter().any(|n| plugin_key(n) == plugin_key(&pl.name));
        rows.push(ModRow {
            key: pl.name.clone(),
            package: pl.name.clone(),
            name: pl.name.clone(),
            authors: h.map(|h| h.author.clone()).filter(|a| !a.is_empty()).into_iter().collect(),
            description: h.map(|h| h.description.clone()).unwrap_or_default(),
            website: None,
            version: None,
            latest: None,
            fetch: None,
            pack_key: None,
            installed_by: match (&pl.owner, implicit) {
                (Some(_), _) => InstalledBy::Strata,
                (None, true) => InstalledBy::Game,
                (None, false) => InstalledBy::User,
            },
            enabled: true,
            deprecated: false,
            icon: None,
            preview: None,
            folders: pl.path.parent().map(|d| d.display().to_string()).into_iter().collect(),
            files: Vec::new(),
            dependencies: h.map(|h| h.masters.iter().map(|m| Dependency { key: m.clone(), name: Some(m.clone()), ..Default::default() }).collect()).unwrap_or_default(),
            load_after: Vec::new(),
            load_before: Vec::new(),
            incompatible_with: Vec::new(),
            supported_versions: Vec::new(),
            supports_current: true,
            installed_at: None,
            updated: None,
            size: fs::metadata(&pl.path).ok().map(|m| m.len()),
            linked_path: None,
            problem: pl.header.as_ref().err().map(|e| format!("It could not be read: {e}.")),
        });
        info.push(PluginInfo {
            name: pl.name.clone(),
            master: h.is_some_and(|h| h.is_master(&pl.name, edition)),
            light: h.is_some_and(|h| h.is_light(&pl.name, edition)),
            form_version: h.map_or(0, |h| h.form_version),
            masters: h.map(|h| h.masters.clone()).unwrap_or_default(),
            owner_name: pl.owner.as_ref().map(|k| c.get(k).map_or(k.clone(), |m| m.name.clone())),
            owner: pl.owner.clone(),
            implicit,
        });
    }
    let game_active = (st.active().as_deref() == Some(id))
        .then(|| env.local_dir().and_then(|l| loadorder::read(edition, &l)))
        .flatten()
        .map(|g| {
            let mut order: Vec<String> = imp.clone();
            order.extend(loadorder::active(&g, &avail).into_iter().filter(|n| !imp.iter().any(|i| plugin_key(i) == plugin_key(n))));
            order
        })
        .filter(|g| g.iter().map(|n| plugin_key(n)).ne(active.iter().map(|n| plugin_key(n))));
    Ok(PluginsView { rows, info, active, game_active, revision: p.header.revision })
}

fn store_plugins(st: &SkyrimState, id: &str, active: &[String], revision: Option<u64>) -> Res<PluginsView> {
    {
        let _ops = st.lock_ops();
        let env = st.env();
        let mut p = st.load_profile(id)?;
        crate::common::profiles::check_revision(&p.header, revision)?;
        let (avail, imp, _) = plugin_list(st, &env, &p);
        p.plugins = loadorder::normalize(&loadorder::merge(&p.plugins, active, &avail), &avail, &imp);
        st.save_profile(&mut p)?;
        if st.active().as_deref() == Some(id) && !st.is_running() {
            write_plugins(st, &env, &p)?;
        }
    }
    plugins_view(st, id)
}

/// Only the profile in use: checking and sorting look at the plugins of the profile in use.
pub(super) fn order(st: &SkyrimState, id: &str) -> Res<Vec<String>> {
    if st.active().as_deref() != Some(id) {
        return Err(format!("{} sorts only the profile in use. Switch to it first.", st.name()));
    }
    Ok(plugins_view(st, id)?.active)
}

pub(super) fn save_order(st: &SkyrimState, id: &str, keys: &[String]) -> Res<()> {
    store_plugins(st, id, keys, None).map(|_| ())
}

pub fn check_plugins(st: &SkyrimState, keys: &[String]) -> Res<Vec<Issue>> {
    let p = st.active_profile()?;
    let (avail, imp, _) = plugin_list(st, &st.env(), &p);
    Ok(loadorder::check(st.game.edition, &avail, &imp, keys))
}

pub fn sort_plugins(st: &SkyrimState, keys: &[String], method: Option<&str>) -> Res<SortResult> {
    let have_loot = loot::exe(&st.root_dir).is_some_and(|e| e.is_file());
    match method.unwrap_or(if have_loot { "loot" } else { "masters" }) {
        "masters" => {
            let p = st.active_profile()?;
            let (avail, imp, _) = plugin_list(st, &st.env(), &p);
            Ok(loadorder::sort_masters(st.game.edition, &avail, &imp, keys))
        }
        "loot" => sort_with_loot(st, keys),
        other => Err(format!("Strata cannot sort plugins by {other}.")),
    }
}

/// Lets LOOT sort the order being edited: the profile's mods go in the game folder with that
/// order in plugins.txt, LOOT sorts it, and plugins.txt gets the saved order back until the user
/// saves LOOT's.
fn sort_with_loot(st: &SkyrimState, keys: &[String]) -> Res<SortResult> {
    let edition = st.game.edition;
    let exe = loot::exe(&st.root_dir).ok_or("LOOT is not set up. Set it up under Settings → LOOT, or sort by masters only.")?;
    let _ops = st.lock_ops();
    let p = st.active_profile()?;
    let env = st.env();
    let (Some(game_dir), Some(local)) = (env.game_dir(), env.local_dir()) else { return Err(format!("{} was not found. Set its folder in Settings.", st.name())) };
    if st.is_running() {
        return Err(format!("Close {} before sorting with LOOT.", st.name()));
    }
    let (avail, imp, _) = plugin_list(st, &env, &p);
    // LOOT will not sort while a master is missing or off, and says so only in its own window.
    let blocked = loadorder::check(edition, &avail, &imp, keys).into_iter().find(|i| matches!(i.kind, IssueKind::MissingDependency | IssueKind::DependencyDisabled));
    if let Some(i) = blocked {
        let state = if i.kind == IssueKind::MissingDependency { "not installed" } else { "not active" };
        return Err(format!("LOOT will not sort while {} needs {}, which is {state}.", i.key.unwrap_or_default(), i.other.unwrap_or_default()));
    }
    st.apply(&p)?;
    let trial = loadorder::normalize(&loadorder::merge(&p.plugins, keys, &avail), &avail, &imp);
    loadorder::write(edition, &local, &trial, &avail, &imp)?;
    let ran = loot::sort(&st.root_dir, &exe, edition, &game_dir, &local);
    let sorted = loadorder::read(edition, &local);
    write_plugins(st, &env, &p)?;
    ran?;
    let sorted = sorted.ok_or("LOOT left no plugins.txt to read.")?;
    let mut order: Vec<String> = imp.iter().filter(|n| keys.iter().any(|k| plugin_key(k) == plugin_key(n))).cloned().collect();
    for n in loadorder::active(&sorted, &avail) {
        if !order.iter().any(|o| plugin_key(o) == plugin_key(&n)) && keys.iter().any(|k| plugin_key(k) == plugin_key(&n)) {
            order.push(n);
        }
    }
    let rest: Vec<String> = keys.iter().filter(|k| !order.iter().any(|o| plugin_key(o) == plugin_key(k))).cloned().collect();
    order.extend(rest);
    let moved = order.iter().zip(keys).filter(|(a, b)| plugin_key(a) != plugin_key(b)).count();
    Ok(SortResult { order, moved, ignored: Vec::new() })
}

// ----- Commands -----

pub fn plugins(app: &Core, game: String, profile: String) -> Res<PluginsView> {
    plugins_view(st_of(app, &game)?, &profile)
}

/// `revision` is the one the plugins were shown with.
pub fn save_plugins(app: &Core, game: String, profile: String, active: Vec<String>, revision: Option<u64>) -> Res<PluginsView> {
    store_plugins(st_of(app, &game)?, &profile, &active, revision)
}

pub fn loot_info(app: &Core) -> Res<loot::Info> {
    Ok(loot::info(&state(app, Edition::Se).root_dir))
}

/// Downloads LOOT's newest release for Strata's own use.
pub fn loot_setup(app: &Core) -> Res<loot::Info> {
    loot::setup(&state(app, Edition::Se).root_dir, |_, _| {})
}

pub fn loot_set_path(app: &Core, path: Option<String>) -> Res<loot::Info> {
    loot::set_path(&state(app, Edition::Se).root_dir, path)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::common::deploy::fomod::{Installer, Selections};
    use crate::common::deploy::{Common, DeployOps, CANCELLED};
    use crate::common::profiles::NewProfile;
    use crate::common::Severity;
    use crate::games::skyrim::plugin::tests::make;

    pub fn write(p: &Path, bytes: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    /// A scratch game folder, mods folder and data folder, with Skyrim SE's own masters.
    pub fn setup(name: &str) -> (PathBuf, SkyrimState) {
        let root = std::env::temp_dir().join(format!("strata-skyrim-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("game");
        write(&game.join("SkyrimSE.exe"), b"exe");
        for m in ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm"] {
            write(&game.join("Data").join(m), &make(1, 44, &[], "Bethesda"));
        }
        let st = Engine::new(Hooks { edition: Edition::Se, local_appdata: Some(root.join("local")) }, &root.join("app"));
        st.store_settings(Settings { common: Common { game_dir: game.display().to_string(), ..Default::default() }, ..Default::default() }).unwrap();
        (root, st)
    }

    fn add_mod(st: &SkyrimState, key: &str, files: &[(&str, Vec<u8>)]) {
        let dir = st.env().loc.mods_dir().join(key);
        for (f, body) in files {
            write(&dir.join(f), body);
        }
        let mut c = store::load(&st.data_dir);
        c.insert(key.into(), store::StoredMod { name: key.into(), version: "1.0".into(), ..Default::default() });
        store::save(&st.data_dir, &c).unwrap();
    }

    pub fn new_profile(st: &SkyrimState) -> String {
        st.create_profile(&NewProfile { name: "Main".into(), copy_of: None, options: serde_json::Value::Null }).unwrap()
    }

    #[test]
    fn profiles_deploy_their_mods_and_plugins() {
        let (root, st) = setup("profiles");
        let id = new_profile(&st);
        add_mod(&st, "Lib", &[("Lib.esm", make(1, 44, &["Skyrim.esm"], "a")), ("textures/a.dds", b"lib".to_vec())]);
        add_mod(&st, "Patch", &[("Patch.esp", make(0, 44, &["Lib.esm"], "b")), ("textures/a.dds", b"patch".to_vec())]);
        let mut p = st.load_profile(&id).unwrap();
        p.mods = vec![ModEntry { key: "Patch".into(), enabled: true }, ModEntry { key: "Lib".into(), enabled: true }];
        p.plugins = vec![Entry::new("Patch.esp", true), Entry::new("Lib.esm", true)];
        st.save_profile(&mut p).unwrap();
        st.switch_profile(&id).unwrap();

        let game = PathBuf::from(&st.settings().common.game_dir);
        assert_eq!(fs::read(game.join("Data/textures/a.dds")).unwrap(), b"lib", "Lib is lower, so it wins");
        let s = st.scan(&id).unwrap();
        assert!(s.issues.iter().any(|i| i.kind == IssueKind::DuplicateFiles && i.key.as_deref() == Some("Lib") && i.other.as_deref() == Some("Patch")));

        let view = plugins_view(&st, &id).unwrap();
        assert_eq!(view.active[..5], ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm"]);
        assert!(view.info.iter().any(|i| i.name == "Lib.esm" && i.master && i.owner.as_deref() == Some("Lib")));
        assert!(!view.rows.iter().any(|r| r.key.eq_ignore_ascii_case("lib.esm") && r.installed_by == InstalledBy::User), "a deployed plugin is the mod's, not the game's");
        let issues = check_plugins(&st, &view.active).unwrap();
        assert!(issues.iter().all(|i| i.severity == Severity::Info), "the game loads Lib.esm first as a master: {issues:?}");

        let order = st.order_mods(&id, &["Lib".into(), "Patch".into()]).unwrap();
        assert_eq!(order.mods.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["Lib", "Patch"]);
        assert_eq!(fs::read(game.join("Data/textures/a.dds")).unwrap(), b"patch");

        st.set_enabled(&id, &["Lib".into()], false).unwrap();
        assert!(!game.join("Data/Lib.esm").exists());
        let issues = check_plugins(&st, &plugins_view(&st, &id).unwrap().active).unwrap();
        assert!(issues.iter().any(|i| i.kind == IssueKind::MissingDependency && i.key.as_deref() == Some("Patch.esp")));

        let saved = store_plugins(&st, &id, &plugins_view(&st, &id).unwrap().active, None).unwrap();
        assert!(st.load_profile(&id).unwrap().plugins.iter().any(|e| e.name == "Lib.esm" && e.active), "the plugin of a mod that is off keeps its place");
        assert!(saved.game_active.is_none());

        let mut fewer = saved.active.clone();
        fewer.retain(|n| n != "Patch.esp");
        let changed = store_plugins(&st, &id, &fewer, Some(saved.revision)).unwrap();
        assert!(changed.revision > saved.revision);
        let stale = store_plugins(&st, &id, &saved.active, Some(saved.revision));
        assert!(stale.is_err_and(|e| e == crate::common::profiles::STALE), "the order shown before that save");

        st.remove(&id, &["Lib".into(), "Patch".into()]).unwrap();
        assert!(!st.env().loc.mods_dir().join("Lib").exists(), "no profile uses it now");
        assert!(!game.join("Data/textures").exists());
        assert!(game.join("Data/Skyrim.esm").is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    pub fn zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (n, body) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    fn never(_: &str, _: Installer, _: FilesCtx, _: Selections) -> Res<Selections> {
        panic!("a plain archive has no installer to ask")
    }

    #[test]
    fn archives_install_as_mods_of_the_profile() {
        let (root, st) = setup("archive");
        let id = new_profile(&st);
        let esp = make(0, 44, &["Skyrim.esm"], "me");
        let archive = root.join("Cool Mod-123-1-0.zip");
        zip(&archive, &[("Cool Mod/Cool.esp", &esp), ("Cool Mod/meshes/cool.nif", b"nif")]);
        let key = st.install_test(&id, &archive, "Cool Mod", &never).unwrap();
        let dir = st.env().loc.mods_dir().join(&key);
        assert!(dir.join("Cool.esp").is_file() && dir.join("meshes/cool.nif").is_file());
        let p = st.load_profile(&id).unwrap();
        assert_eq!(p.mods, [ModEntry { key: key.clone(), enabled: true }]);
        assert!(p.plugins.iter().any(|e| e.name == "Cool.esp" && e.active));
        let staging = st.env().loc.mods_dir().join(store::STAGING);
        assert!(!staging.read_dir().map(|mut r| r.next().is_some()).unwrap_or(false), "nothing is left in staging");

        // An installer's choices pick the files, and are kept for next time.
        let cfg = r#"<config><moduleName>Choice</moduleName><installSteps order="Explicit"><installStep name="Pick"><optionalFileGroups order="Explicit"><group name="Which" type="SelectExactlyOne"><plugins order="Explicit">
            <plugin name="Red"><description/><files><file source="red\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
            <plugin name="Blue"><description/><files><file source="blue\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
            </plugins></group></optionalFileGroups></installStep></installSteps></config>"#;
        let with_fomod = root.join("choice.zip");
        zip(&with_fomod, &[("fomod/ModuleConfig.xml", cfg.as_bytes()), ("red/Choice.esp", b"red"), ("blue/Choice.esp", b"blue")]);
        let blue = |_: &str, _: Installer, _: FilesCtx, initial: Selections| -> Res<Selections> {
            assert!(initial.is_empty());
            Ok(Selections::from([("0.0".to_string(), vec![1])]))
        };
        let key = st.install_test(&id, &with_fomod, "Choice", &blue).unwrap();
        assert_eq!(fs::read(st.env().loc.mods_dir().join(&key).join("Choice.esp")).unwrap(), b"blue");
        let kept = store::load(&st.data_dir)[&key].fomod.clone().unwrap();
        assert_eq!(kept[0].options, ["Blue"]);
        let cancel = |_: &str, _: Installer, _: FilesCtx, _: Selections| -> Res<Selections> { Err(CANCELLED.into()) };
        assert!(st.install_test(&id, &with_fomod, "Choice", &cancel).is_err());
        assert_eq!(st.load_profile(&id).unwrap().mods.len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
