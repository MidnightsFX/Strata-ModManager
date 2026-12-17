use super::commands::{self, ConanState, Entry};
use super::game::APP_ID;
use super::Conan;
use crate::common::mods::{Issue, ModRow};
use crate::common::ops::OpsGuard;
use crate::context::Core;
use crate::steam::shared_library::SharedLibrary;
use crate::steam::steamcmd;
use crate::util::Res;
use std::path::{Path, PathBuf};

pub(super) fn has_pak(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("pak"))))
}

fn steamcmd_content(app: &Core) -> PathBuf {
    steamcmd::content_dir(&app.state::<crate::settings::Shared>().steamcmd_exe(), APP_ID)
}

/// Finds the game and its mods, unless that was done already.
pub(super) fn load(app: &Core) {
    commands::catalog(app.state::<ConanState>(), Some(&steamcmd_content(app)));
}

impl SharedLibrary for Conan {
    fn app_id(&self) -> u32 {
        APP_ID
    }

    fn lock<'a>(&self, app: &'a Core) -> OpsGuard<'a> {
        app.state::<ConanState>().lock_ops()
    }

    fn mods(&self, app: &Core) -> Vec<ModRow> {
        commands::catalog(app.state::<ConanState>(), Some(&steamcmd_content(app))).mods.clone()
    }

    fn rescan(&self, app: &Core) {
        commands::rescan_with(app.state::<ConanState>(), Some(&steamcmd_content(app)));
    }

    fn complete(&self, dir: &Path) -> bool {
        has_pak(dir)
    }

    fn listed(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        Ok(commands::load_profile(app.state::<ConanState>(), profile)?.mods.into_iter().map(|e| e.id).collect())
    }

    fn change_list(&self, app: &Core, profile: &str, add: &[String], drop: &[String]) -> Res<()> {
        commands::edit_list(app.state::<ConanState>(), profile, |p| {
            p.mods.retain(|e| !drop.contains(&e.id));
            for key in add {
                if !p.mods.iter().any(|e| &e.id == key) {
                    p.mods.push(Entry { id: key.clone(), name: None });
                }
            }
            Ok(())
        })
        .map(|_| ())
    }

    fn issues(&self, app: &Core, keys: &[String]) -> Vec<Issue> {
        commands::check_order(app.state::<ConanState>(), keys)
    }
}

#[cfg(test)]
mod tests {
    use super::super::game::{Settings, APP_ID, EXE};
    use super::super::scan::tests::item;
    use crate::context::{tests::Quiet, Core};
    use crate::sources::resolve::{PlanItem, Reason};
    use crate::util::write_json;
    use std::fs;

    #[test]
    fn profiles_list_mods_from_the_workshop_folder() {
        let tmp = std::env::temp_dir().join(format!("strata-conan-library-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let game = tmp.join("lib").join("steamapps").join("common").join("Conan Exiles");
        let content = tmp.join("lib").join("steamapps").join("workshop").join("content").join(APP_ID.to_string());
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(EXE), b"").unwrap();
        item(&content, "111", "Alpha", true, "");
        item(&content, "222", "Beta", true, "");
        let data = tmp.join("data");
        write_json(&data.join("conan").join("settings.json"), &Settings { game_dir: game.display().to_string(), ..Default::default() }).unwrap();
        let app = Core::new(data.clone(), crate::games::all(), Quiet::default());
        let conan = app.games().get("conan").unwrap();
        let id = conan.create_profile(&app, &crate::common::profiles::NewProfile { name: "Main".into(), copy_of: None, options: Default::default() }).unwrap();
        let mods = conan.mods().unwrap();

        let s = mods.scan(&app, &id).unwrap();
        let keys: Vec<(String, bool)> = s.mods.iter().map(|m| (m.key.clone(), m.enabled)).collect();
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert!(keys.iter().all(|(_, on)| !on));

        // Already on disk and as new as Steam's: listed without a download.
        let item = |id: &str| PlanItem { full_name: id.into(), name: None, version: "0".into(), source: "workshop".into(), url: String::new(), size: 0, reason: Reason::Requested, replaces: None };
        let done = mods.install(&app, &id, &[item("222")]).unwrap();
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        let s = mods.scan(&app, &id).unwrap();
        let beta = s.mods.iter().position(|m| m.fetch.as_ref().is_some_and(|f| f.id == "222")).unwrap();
        assert_eq!((beta, s.mods[beta].enabled), (0, true), "listed first");
        let profile: super::super::commands::Profile = crate::common::profiles::load(&data.join("conan"), &id).unwrap();
        assert_eq!(profile.header.revision, 1);

        let key = s.mods[beta].key.clone();
        assert!(!mods.set_enabled(&app, &id, std::slice::from_ref(&key), false).unwrap().mods.iter().any(|m| m.enabled));
        assert!(mods.remove(&app, &id, &[key]).is_ok());
        assert!(content.join("222").is_dir(), "the Workshop keeps its items");
        let _ = fs::remove_dir_all(&tmp);
    }
}
