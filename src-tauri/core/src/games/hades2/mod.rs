//! Hades II. Its mods are Lua scripts that Hell2Modding loads, a build of ReturnOfModding, which
//! takes a profile's folder on the command line the way BepInEx's Doorstop does.

pub mod logs;
#[cfg(test)]
mod real_tests;

use crate::common::bepinex::loader::{ModLoader, Mods};
use crate::common::bepinex::{BepGame, BepState, Def};
use crate::common::game::GameDef;
use crate::context::{Core, States};
use std::path::Path;

/// Not on Nexus Mods: the mods there replace the game's own files or need Mod Importer.
pub static DEF: GameDef = GameDef { id: "hades2", name: "Hades II", community: Some("hades-ii"), packages: true, sources: &[] };

pub static HELL2MODDING: ModLoader = ModLoader {
    name: "Hell2Modding",
    packages: &["Hell2Modding-Hell2Modding"],
    marker: "d3d12.dll",
    root: "ReturnOfModding",
    routes: &["plugins", "plugins_data"],
    mod_routes: &["plugins"],
    own_mods: &["Hell2Modding-GLOBAL"],
    keep: Some(("plugins_data", "cache")),
    config_dir: "ReturnOfModding/config/",
    mods: Mods::Lua,
    leftovers: &["backup/", "logoutput", "lovely.log", "lovely_dump/"],
    console: ("Hell2Modding-Hell2Modding-General.cfg", "Logging", "Console Enabled"),
    log_label: "Hell2Modding log",
    second_log: "LogOutput.log",
    parse: logs::parse,
    present: |dir| dir.join("d3d12.dll").is_file(),
    detail: |_| None,
    args,
    own: "ReturnOfModding/plugins",
};

fn args(profile: &Path, load: bool) -> Vec<String> {
    if load {
        vec!["--rom_modding_root_folder".into(), profile.display().to_string()]
    } else {
        vec!["--rom_enabled".into(), "false".into()]
    }
}

pub static BEP: Def = Def {
    game: &DEF,
    app_id: 1145350,
    folder: "Hades II",
    bin: Some("Ship"),
    exe: "Hades2.exe",
    loader: &HELL2MODDING,
    pack: "Hell2Modding-Hell2Modding",
    r2modman: "HadesII",
    join: None,
    server: None,
};

struct State(BepState);

fn manage(states: &mut States, st: BepState) {
    states.manage(State(st));
}

fn state(app: &Core) -> &BepState {
    &app.state::<State>().0
}

pub fn game() -> BepGame {
    BepGame { def: &BEP, manage, state }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::bepinex::install::{self, loader_files, Dest};
    use crate::common::bepinex::profile::{self, InstalledMod, Profile};
    use crate::common::bepinex::scan::{scan, IssueKind};
    use crate::common::bepinex::settings::Settings;
    use crate::common::bepinex::{game, import, local};
    use crate::common::mods::InstalledBy;
    use crate::sources::index::tests::fixture;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

    const L: &ModLoader = &HELL2MODDING;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("strata-hades2-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn mk(dir: &Path, files: &[(&str, &str)]) {
        for (f, body) in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
        }
    }

    fn from_thunderstore(full_name: &str) -> InstalledMod {
        InstalledMod { full_name: full_name.into(), version: "1.0.0".into(), source: "thunderstore".into(), enabled: true, ..Default::default() }
    }

    #[test]
    fn packages_are_laid_out_as_r2modman_does() {
        let route = |path: &str| match install::route(L, path, "Owner-Mod") {
            Dest::Owned(d) => d,
            Dest::Config(d) => format!("settings {d}"),
        };
        assert_eq!(route("main.lua"), "ReturnOfModding/plugins/Owner-Mod/main.lua");
        assert_eq!(route("lib/def.lua"), "ReturnOfModding/plugins/Owner-Mod/lib/def.lua");
        assert_eq!(route("plugins/main.lua"), "ReturnOfModding/plugins/Owner-Mod/main.lua");
        assert_eq!(route("plugins/config/a.lua"), "ReturnOfModding/plugins/Owner-Mod/config/a.lua");
        assert_eq!(route("plugins_data/x.pkg"), "ReturnOfModding/plugins_data/Owner-Mod/x.pkg");
        assert_eq!(route("Extra/plugins/a.lua"), "ReturnOfModding/plugins/Owner-Mod/Extra/a.lua", "folders before the route stay");
        assert_eq!(route("config/a.cfg"), "settings ReturnOfModding/config/Owner-Mod/a.cfg");

        let files = ["icon.png", "README.md", "manifest.json", "ReturnOfModdingPack/d3d12.dll"].map(String::from);
        assert_eq!(loader_files(L, &files), [("ReturnOfModdingPack/d3d12.dll".to_string(), "d3d12.dll".to_string())]);
    }

    #[test]
    fn removing_a_mod_keeps_its_settings_and_cache() {
        let root = root("mods");
        let (pkg, prof) = (root.join("pkg"), root.join("profile"));
        mk(&pkg, &[("manifest.json", "{}"), ("plugins/main.lua", "x"), ("plugins_data/a.sjson", "x"), ("config/a.cfg", "x")]);
        install::install(L, &pkg, &prof, "Owner-Mod").unwrap();
        let rom = prof.join("ReturnOfModding");
        mk(&rom, &[("plugins_data/Owner-Mod/cache/deep/b.bin", "x"), ("plugins_data/Owner-Mod/made/c.txt", "x")]);

        let m = from_thunderstore("Owner-Mod");
        install::set_enabled(L, &prof, &m, false).unwrap();
        assert!(rom.join("plugins/Owner-Mod/main.lua.old").is_file() && rom.join("plugins_data/Owner-Mod/a.sjson.old").is_file());
        install::uninstall(L, &prof, &m).unwrap();
        let left: Vec<String> = crate::files::walk(&rom).iter().map(|f| crate::files::rel(&rom, f)).collect();
        assert_eq!(left, ["config/Owner-Mod/a.cfg", "plugins_data/Owner-Mod/cache/deep/b.bin"], "and the cache is no longer switched off");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn scan_finds_lua_mods_and_what_they_lack() {
        let root = root("scan");
        mk(
            &root.join("ReturnOfModding/plugins"),
            &[
                ("Owner-A/main.lua", "x"),
                ("Owner-A/manifest.json", r#"{"name":"A","version_number":"1.0.0","dependencies":["Hell2Modding-Hell2Modding-1.0.0","SGG_Modding-ENVY-1.2.0"]}"#),
                ("Local-My_Mod/main.lua", "x"),
                ("By-Hand/main.lua.old", "x"),
                ("NotAMod/helper.lua", "x"),
                ("Hell2Modding-GLOBAL/main.lua", "#"),
            ],
        );
        let local = InstalledMod { source: "local".into(), ..from_thunderstore("Local-My_Mod") };
        let p = Profile { mods: vec![from_thunderstore("Hell2Modding-Hell2Modding"), from_thunderstore("Owner-A"), local], ..Default::default() };
        let s = scan(L, &root, &p);
        let rows: Vec<(&str, &str, InstalledBy, bool)> = s.mods.iter().map(|m| (m.key.as_str(), m.name.as_str(), m.installed_by, m.enabled)).collect();
        assert_eq!(rows, [("Owner-A", "A", InstalledBy::Strata, true), ("local:plugins/By-Hand", "By-Hand", InstalledBy::User, false), ("Local-My_Mod", "My Mod", InstalledBy::Strata, true)]);
        let loader = s.loader.unwrap();
        assert_eq!((loader.name.as_str(), loader.present, loader.version.as_deref(), loader.detail), ("Hell2Modding", false, Some("1.0.0"), None));
        let issues: Vec<(IssueKind, Option<&str>)> = s.issues.iter().map(|i| (i.kind, i.other.as_deref())).collect();
        assert_eq!(issues, [(IssueKind::LoaderMissing, None), (IssueKind::MissingDependency, Some("SGG_Modding-ENVY"))]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn local_mods_get_a_folder_name_the_loader_accepts() {
        for (name, folder) in [("Me-MyMod", "Me-MyMod"), ("MyMod", "Local-MyMod"), ("Me-My-Mod", "Me-My_Mod"), ("-MyMod", "Local-MyMod"), ("", "Local-LocalMod")] {
            assert_eq!(local::folder_name(L, name), folder);
            assert_eq!(folder.matches('-').count(), 1);
        }
        let root = root("local");
        mk(&root, &[("build/tool.dll", "x"), ("pkg/manifest.json", r#"{"name":"MyMod","version_number":"0.1.0"}"#), ("pkg/main.lua", "x")]);
        assert!(local::find_packages(L, &root.join("build")).is_empty(), "a DLL alone is no mod");
        assert_eq!(local::find_packages(L, &root)[0].name, "Local-MyMod");
        assert_eq!(local::inspect(L, &root.join("pkg"), Path::new("Me-MyMod-0.1.0.zip")).name, "Me-MyMod");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn imports_a_profile_and_exports_it_again() {
        let root = root("import");
        let src = root.join("r2/Main");
        mk(
            &src,
            &[
                ("d3d12.dll", "x"),
                ("mods.yml", "- name: Hell2Modding-Hell2Modding\n  versionNumber: { major: 1, minor: 0, patch: 90 }\n"),
                ("ReturnOfModding/plugins/Owner-Mod/main.lua", "x"),
                ("ReturnOfModding/plugins/Owner-Mod/manifest.json", r#"{"name":"Mod","version_number":"2.0.0"}"#),
                ("ReturnOfModding/plugins_data/Owner-Gone/cache/a.bin", "x"),
                ("ReturnOfModding/config/Owner-Mod.cfg", "[A]\nb = 1\n"),
                ("ReturnOfModding/LogOutput.log", "log"),
                ("ReturnOfModding/backup/old.log", "log"),
            ],
        );
        let package = |owner: &str, name: &str| format!(r#"{{"name":"{name}","owner":"{owner}","versions":[{{"version_number":"9.0.0","download_url":"https://h/1.zip","is_active":true}}]}}"#);
        let listing = format!("[{},{},{}]", package("Hell2Modding", "Hell2Modding"), package("Owner", "Mod"), package("Owner", "Gone"));
        let index = fixture(crate::sources::builtin("hades-ii").remove(0), &listing);
        assert_eq!(import::other_profiles_in(L, &[("r2modman", root.join("r2"))])[0].plugins, 1);
        let data = root.join("data");
        let p = import::import_folder(L, &data, &src, "Main", &[Arc::new(index)]).unwrap();
        let mods: Vec<(&str, &str)> = p.mods.iter().map(|m| (m.full_name.as_str(), m.version.as_str())).collect();
        assert_eq!(mods, [("Hell2Modding-Hell2Modding", "1.0.90"), ("Owner-Mod", "2.0.0")], "data left of a removed mod is no mod");
        let dir = profile::path(&data, &p.header.id).unwrap();
        assert!((L.present)(&dir));
        assert!(!dir.join("ReturnOfModding/LogOutput.log").exists() && !dir.join("ReturnOfModding/backup").exists());

        let r2z = root.join("out.r2z");
        assert_eq!(import::write_r2z(L, &p, &dir, &r2z).unwrap(), 2);
        let back = import::read_r2z(&fs::read(&r2z).unwrap()).unwrap();
        assert_eq!(back.files[0].0, "ReturnOfModding/config/Owner-Mod.cfg");
        let into = root.join("into");
        assert_eq!(import::write_configs(L, &into, &[back.files[0].clone(), ("config/b.cfg".into(), vec![]), ("BepInEx/config/c.cfg".into(), vec![])]).unwrap(), 2);
        assert!(into.join("ReturnOfModding/config/Owner-Mod.cfg").is_file() && into.join("ReturnOfModding/config/b.cfg").is_file());
        assert!(import::import_folder(L, &data, &root, "No", &[]).unwrap_err().contains("not a Hell2Modding profile"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_exe_is_found_from_either_folder() {
        let root = root("detect");
        mk(&root, &[("Hades II/Ship/Hades2.exe", "x")]);
        let ship = root.join("Hades II").join("Ship");
        for dir in [root.join("Hades II"), ship.clone()] {
            let env = game::detect(&BEP, &Settings { game_dir: Some(dir.display().to_string()), ..Default::default() });
            assert_eq!(env.game_dir, Some(ship.display().to_string()));
            assert!(env.exe.is_some() && env.server_dir.is_none() && env.problems.is_empty());
        }
        let env = game::detect(&BEP, &Settings { game_dir: Some(root.display().to_string()), ..Default::default() });
        assert!(env.exe.is_none() && env.problems[0].contains("Hades2.exe"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn launches_with_the_profile_or_without_mods() {
        let dir = Path::new("C:/p");
        assert_eq!((L.args)(dir, true), ["--rom_modding_root_folder", "C:/p"]);
        assert_eq!((L.args)(dir, false), ["--rom_enabled", "false"]);
    }
}
