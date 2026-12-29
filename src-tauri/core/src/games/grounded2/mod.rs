//! Grounded 2. Its mods are Unreal Engine .pak files, UE4SS, and UE4SS's script and Blueprint
//! mods, from Nexus Mods or archives on disk. They are kept once each in a mods folder, and the
//! profile in use is put into the game folder (`common::deploy`); `layout` says where each goes.

mod layout;
#[cfg(test)]
mod real_tests;

use crate::common::config::ConfigOps;
use crate::common::deploy::{self, Common, DeployOps, Engine, Location, Pack, Plain, Start};
use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched, NexusGame, SourceDef};
use crate::common::mods::{InstallResult, Issue, IssueKind, LoaderInfo, ModRef, ModRow, ModsOps, Scan, NEXUS};
use crate::common::profiles::NewProfile;
use crate::common::Severity;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::steam::library;
use crate::util::{child_ci, Res};
use layout::{BINARIES, LOGIC_MODS, UE4SS_MODS};
use serde::Serialize;
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;
use ts_rs::TS;

pub static DEF: GameDef = GameDef { id: "grounded2", name: "Grounded 2", community: Some("grounded-2"), packages: false, sources: &[SourceDef::Nexus(NexusGame { domain: "grounded2", id: 7996 })] };

pub static PACKS: Pack<Hooks> = Pack { def: &DEF, state, list: None };

const APP_ID: u32 = 2661300;
const EXE: &str = "Grounded2.exe";
/// The launcher in the game folder and the game it starts.
const PROCESSES: &[&str] = &["Grounded2.exe", "Grounded2Steam-Win64-Shipping.exe"];
const UE4SS_DLL: &str = "Augusta/Binaries/Win64/ue4ss/UE4SS.dll";
/// UE4SS for Grounded 2 on Nexus Mods.
const UE4SS_NEXUS_ID: &str = "52";

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "Grounded2Env")]
pub struct Env {
    #[serde(flatten)]
    pub loc: Location,
    /// The folder of the game's program in Augusta\Binaries: Win64, or WinGRTS in the Xbox app's
    /// copy of the game.
    pub binaries: String,
    /// The game's .ini files, under %LOCALAPPDATA%.
    pub config_dir: Option<String>,
}

impl deploy::Env for Env {
    fn loc(&self) -> &Location {
        &self.loc
    }
}

/// `local_appdata` is %LOCALAPPDATA%, where the game keeps its settings.
fn detect(settings: &Common, data_dir: &Path, local_appdata: Option<&Path>) -> Env {
    let loc = Location::detect(DEF.name, settings, data_dir, || library::find_app(APP_ID, "Grounded2").map(|f| f.install_dir), EXE);
    let bins = loc.game_dir().map(|d| d.join("Augusta").join("Binaries"));
    let binaries = if bins.is_some_and(|b| !b.join("Win64").is_dir() && b.join("WinGRTS").is_dir()) { "WinGRTS" } else { "Win64" };
    let config_dir = local_appdata.map(|l| {
        let base = l.join("Augusta").join("Saved").join("Config");
        ["Windows", "WinGRTS", "WinGDK"].iter().map(|n| base.join(n)).find(|d| d.is_dir()).unwrap_or_else(|| base.join("Windows")).display().to_string()
    });
    Env { loc, binaries: binaries.into(), config_dir }
}

/// `rel` under `dir`, whatever the case of its folders.
fn find_ci(dir: &Path, rel: &str) -> Option<PathBuf> {
    rel.split('/').try_fold(dir.to_path_buf(), |d, part| child_ci(&d, part))
}

pub struct Hooks {
    /// %LOCALAPPDATA%; tests give their own.
    local_appdata: Option<PathBuf>,
}

pub type State = Engine<Hooks>;

fn state(app: &Core) -> &State {
    app.state::<State>()
}

impl deploy::Hooks for Hooks {
    type Settings = Common;
    type Env = Env;
    type Profile = Plain;

    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn env(&self, settings: &Common, data_dir: &Path) -> Env {
        detect(settings, data_dir, self.local_appdata.as_deref())
    }

    fn running(&self) -> Vec<u32> {
        crate::common::process::running(PROCESSES)
    }

    fn layout(&self, staged: &Path, name: &str) -> Res<Vec<(PathBuf, String)>> {
        layout::plan(staged, name)
    }

    /// Steam starts its own copy: started directly, the game cannot reach Steam, and stops with a
    /// message that it was started as administrator.
    fn start(&self, _settings: &Common, env: &Env, _vanilla: bool) -> Option<Start> {
        let exe = PathBuf::from(env.loc.exe.as_ref()?);
        let steams = library::find_app(APP_ID, "Grounded2").is_some_and(|f| env.loc.game_dir().is_some_and(|g| library::same_path(&g, &f.install_dir)));
        Some(if steams { Start::Steam(APP_ID) } else { Start::Program(exe) })
    }

    /// A mod keeps the program's folder as Win64; this copy of the game may name it otherwise.
    fn target(&self, env: &Env, rel: &str) -> String {
        match rel.get(..BINARIES.len()) {
            Some(head) if env.binaries != "Win64" && head.eq_ignore_ascii_case(BINARIES) && rel[BINARIES.len()..].starts_with('/') => {
                format!("Augusta/Binaries/{}{}", env.binaries, &rel[BINARIES.len()..])
            }
            _ => rel.to_string(),
        }
    }

    /// UE4SS, when it is there, and the mods that need it when it is not.
    fn checks(&self, eng: &State, env: &Env, p: &Plain, rows: &[ModRow]) -> (Option<LoaderInfo>, Vec<Issue>) {
        let mods = eng.enabled_mods(env, p);
        let managed = mods.iter().any(|(_, d)| find_ci(d, UE4SS_DLL).is_some());
        let in_game = env.loc.game_dir().is_some_and(|g| {
            let rel = self.target(env, UE4SS_DLL);
            find_ci(&g, &rel).is_some() && !eng.placed().contains_key(&rel.to_lowercase())
        });
        let present = managed || in_game;
        let loader = present.then(|| LoaderInfo { name: "UE4SS".into(), present, version: None, managed, detail: Some(if managed { "from a mod" } else { "in the game folder" }.into()) });
        let mut issues = Vec::new();
        if !present {
            for (key, dir) in &mods {
                if find_ci(dir, UE4SS_MODS).is_some() || find_ci(dir, LOGIC_MODS).is_some() {
                    let name = rows.iter().find(|r| &r.key == key).map_or(key.as_str(), |r| r.name.as_str());
                    let issue = Issue::new(Severity::Error, IssueKind::MissingDependency, Some(key), format!("{name} needs UE4SS, which is not installed.")).other("UE4SS");
                    issues.push(Issue { fetch: Some(ModRef::new(NEXUS, UE4SS_NEXUS_ID, None)), ..issue });
                }
            }
        }
        (loader, issues)
    }
}

pub struct Grounded2;

impl Game for Grounded2 {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, states: &mut States, root: &Path) {
        states.manage(State::new(Hooks { local_appdata: std::env::var_os("LOCALAPPDATA").map(PathBuf::from) }, root));
    }

    fn detect(&self, app: &Core) -> Detected {
        let env = state(app).env();
        Detected { installed: env.loc.exe.is_some(), dir: env.loc.game_dir }
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        state(app).data_dir.clone()
    }

    fn reread(&self, app: &Core) {
        state(app).reread();
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        state(app).switch_profile(id)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        state(app).create_profile(req)
    }

    fn launch(&self, app: &Core, profile: &str, req: &LaunchRequest) -> Res<Launched> {
        state(app).launch(profile, req)
    }

    fn delete_profile(&self, app: &Core, id: &str) -> Res<()> {
        state(app).delete_profile(id)
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<OpsGuard<'a>> {
        Some(state(app).lock_ops())
    }

    fn mods(&self) -> Option<&dyn ModsOps> {
        Some(self)
    }

    fn config(&self) -> Option<&dyn ConfigOps> {
        Some(self)
    }

    fn deploy<'a>(&self, app: &'a Core) -> Option<&'a dyn DeployOps> {
        Some(state(app))
    }

    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        Some(&PACKS)
    }

    fn sources_off(&self, app: &Core) -> Vec<String> {
        state(app).settings().disabled_sources.clone()
    }
}

impl ModsOps for Grounded2 {
    fn scan(&self, app: &Core, profile: &str) -> Res<Scan> {
        state(app).scan(profile)
    }

    fn set_enabled(&self, app: &Core, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        state(app).set_enabled(profile, keys, enabled)
    }

    fn remove(&self, app: &Core, profile: &str, keys: &[String]) -> Res<Scan> {
        state(app).remove(profile, keys)
    }

    fn plan(&self, app: &Core, profile: &str, requests: &[Request]) -> Res<Plan> {
        state(app).plan(profile, requests)
    }

    fn plan_updates(&self, app: &Core, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        state(app).plan_updates(profile, keys)
    }

    fn install(&self, app: &Core, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        state(app).install(app, profile, items)
    }

    fn install_file(&self, app: &Core, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        state(app).install_downloaded(app, profile, fetch, path)
    }
}

/// The game's .ini files under %LOCALAPPDATA%, which every profile shares.
impl ConfigOps for Grounded2 {
    fn dir(&self, app: &Core, _profile: &str) -> Res<PathBuf> {
        state(app).env().config_dir.map(PathBuf::from).ok_or_else(|| "Strata cannot tell where Grounded 2 keeps its settings.".into())
    }

    fn owners(&self, app: &Core, _profile: &str) -> Res<Vec<String>> {
        let mut names = state(app).mod_names();
        names.push("Grounded 2".into());
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::deploy::fomod::{FilesCtx, Installer, Selections};
    use crate::common::deploy::ModEntry;
    use std::fs;

    fn write(p: &Path, bytes: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    fn zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (n, body) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    fn never(_: &str, _: Installer, _: FilesCtx, _: Selections) -> Res<Selections> {
        panic!("these archives have no installer to ask")
    }

    /// A scratch game folder with `binaries` as its program's folder, and Strata's data folder.
    fn setup(name: &str, binaries: &str) -> (PathBuf, State) {
        let root = std::env::temp_dir().join(format!("strata-grounded2-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("game");
        write(&game.join(EXE), b"exe");
        write(&game.join("Augusta/Binaries").join(binaries).join("Grounded2-Shipping.exe"), b"exe");
        write(&game.join("Augusta/Content/Paks/Augusta-Windows_0_P.pak"), b"game");
        let st = State::new(Hooks { local_appdata: Some(root.join("local")) }, &root.join("app"));
        st.store_settings(Common { game_dir: game.display().to_string(), ..Default::default() }).unwrap();
        (root, st)
    }

    #[test]
    fn profiles_put_paks_and_ue4ss_mods_into_the_game() {
        let (root, st) = setup("deploy", "Win64");
        let id = st.create_profile(&NewProfile { name: "Main".into(), copy_of: None, options: serde_json::Value::Null }).unwrap();
        st.switch_profile(&id).unwrap();
        let game = root.join("game");
        let bins = game.join("Augusta/Binaries/Win64");

        let pak = root.join("Bigger Backpack-10-1-0.zip");
        zip(&pak, &[("Bigger Backpack/BiggerBackpack_P.pak", b"pak"), ("Bigger Backpack/BiggerBackpack_P.utoc", b"utoc"), ("Bigger Backpack/BiggerBackpack_P.ucas", b"ucas")]);
        st.install_test(&id, &pak, "Bigger Backpack", &never).unwrap();
        assert_eq!(fs::read(game.join("Augusta/Content/Paks/~mods/BiggerBackpack_P.pak")).unwrap(), b"pak");
        let s = st.scan(&id).unwrap();
        assert!(s.loader.is_none() && s.issues.is_empty(), "a pak mod needs nothing else: {:?}", s.issues);

        let lua = root.join("Fly-20-1-0.zip");
        zip(&lua, &[("Fly/Scripts/main.lua", b"print('fly')")]);
        let fly = st.install_test(&id, &lua, "Fly", &never).unwrap();
        assert!(bins.join("ue4ss/Mods/Fly/enabled.txt").is_file());
        let s = st.scan(&id).unwrap();
        let missing = s.issues.iter().find(|i| i.kind == IssueKind::MissingDependency).expect("Fly needs UE4SS");
        assert_eq!((missing.key.as_deref(), missing.fetch.as_ref().map(|f| f.id.as_str())), (Some(fly.as_str()), Some(UE4SS_NEXUS_ID)));

        let ue4ss = root.join("UE4SS-52-3-0.zip");
        zip(&ue4ss, &[("dwmapi.dll", b"proxy"), ("ue4ss/UE4SS.dll", b"ue4ss"), ("ue4ss/Mods/mods.txt", b"BPModLoaderMod : 1"), ("ue4ss/Mods/BPModLoaderMod/Scripts/main.lua", b"")]);
        let loader = st.install_test(&id, &ue4ss, "UE4SS", &never).unwrap();
        assert!(bins.join("dwmapi.dll").is_file() && bins.join("ue4ss/UE4SS.dll").is_file());
        assert!(!bins.join("ue4ss/Mods/BPModLoaderMod/enabled.txt").exists(), "UE4SS's own mods stay as its mods.txt has them");
        let s = st.scan(&id).unwrap();
        assert!(s.loader.as_ref().is_some_and(|l| l.present && l.managed), "{:?}", s.loader);
        assert!(!s.issues.iter().any(|i| i.kind == IssueKind::MissingDependency));

        st.set_enabled(&id, std::slice::from_ref(&loader), false).unwrap();
        assert!(!bins.join("dwmapi.dll").exists());
        let s = st.scan(&id).unwrap();
        assert!(s.loader.is_none() && s.issues.iter().any(|i| i.kind == IssueKind::MissingDependency));

        st.purge().unwrap();
        assert!(!game.join("Augusta/Content/Paks/~mods").exists() && !bins.join("ue4ss").exists());
        assert!(game.join("Augusta/Content/Paks/Augusta-Windows_0_P.pak").is_file());
        assert_eq!(st.load_profile(&id).unwrap().mods.iter().filter(|m: &&ModEntry| m.enabled).count(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_code_carries_the_mods_and_their_order() {
        use crate::modpack::code::Shared;
        use crate::modpack::engine::Cx;
        use crate::modpack::share;
        let (root, st) = setup("code", "Win64");
        let new = NewProfile { name: "Main".into(), copy_of: None, options: serde_json::Value::Null };
        let id = st.create_profile(&new).unwrap();
        for (name, n) in [("One", 1), ("Two", 2), ("Three", 3)] {
            let path = root.join(format!("{name}.zip"));
            zip(&path, &[(format!("{name}_P.pak").as_str(), b"pak".as_slice())]);
            st.install_nexus_test(&id, &path, (name, "MAIN", n, n * 100), &never).unwrap();
        }
        let mut p = st.load_profile(&id).unwrap();
        p.mods.swap(0, 2);
        p.mods[1].enabled = false;
        st.save_profile(&mut p).unwrap();

        let cx = Cx { app: None, st: &st };
        let options = share::options(&PACKS, &cx, &id).unwrap();
        let code = share::share(&PACKS, &cx, &options.defaults(&id)).unwrap().to_code().unwrap();
        let shared = Shared::from_code(&code).unwrap();
        let (copy, out) = share::import(&PACKS, &cx, &shared, "Copy", &|_, _, _, _| {}).unwrap();
        assert!(out.problems.is_empty() && out.pending.is_empty(), "{:?}", out.problems);
        let list = |id: &str| st.load_profile(id).unwrap().mods.iter().map(|m| (m.key.clone(), m.enabled)).collect::<Vec<_>>();
        assert_eq!((list(&copy).len(), list(&copy)), (3, list(&id)));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_xbox_apps_copy_keeps_its_program_in_wingrts() {
        let (root, st) = setup("xbox", "WinGRTS");
        let env = st.env();
        assert_eq!(env.binaries, "WinGRTS");
        use deploy::Hooks as _;
        assert_eq!(st.game.target(&env, "Augusta/Binaries/Win64/dwmapi.dll"), "Augusta/Binaries/WinGRTS/dwmapi.dll");
        assert_eq!(st.game.target(&env, "Augusta/Content/Paks/~mods/a.pak"), "Augusta/Content/Paks/~mods/a.pak");
        assert_eq!(env.config_dir.as_deref().map(Path::new), Some(root.join("local/Augusta/Saved/Config/Windows").as_path()));
        fs::remove_dir_all(&root).unwrap();
    }
}
