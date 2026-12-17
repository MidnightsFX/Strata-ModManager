use super::commands::{self, AppState};
use super::game::APP_ID;
use super::profiles::{self, ProfileEntry};
use super::RimWorld;
use crate::common::mods::{Issue, ModRow};
use crate::common::ops::OpsGuard;
use crate::context::Core;
use crate::steam::shared_library::SharedLibrary;
use crate::steam::steamcmd;
use crate::util::Res;
use std::path::{Path, PathBuf};

pub(super) fn has_about(dir: &Path) -> bool {
    crate::util::child_ci(dir, "About").and_then(|a| crate::util::child_ci(&a, "About.xml")).is_some()
}

fn steamcmd_content(app: &Core) -> PathBuf {
    steamcmd::content_dir(&app.state::<crate::settings::Shared>().steamcmd_exe(), APP_ID)
}

/// Finds the game and its mods, unless that was done already.
pub(super) fn load(app: &Core) {
    commands::catalog(app.state::<AppState>(), Some(&steamcmd_content(app)));
}

impl SharedLibrary for RimWorld {
    fn app_id(&self) -> u32 {
        APP_ID
    }

    fn lock<'a>(&self, app: &'a Core) -> OpsGuard<'a> {
        app.state::<AppState>().lock_ops()
    }

    fn mods(&self, app: &Core) -> Vec<ModRow> {
        commands::catalog(app.state::<AppState>(), Some(&steamcmd_content(app))).mods.clone()
    }

    fn rescan(&self, app: &Core) {
        commands::rescan_with(app.state::<AppState>(), Some(&steamcmd_content(app)));
    }

    fn complete(&self, dir: &Path) -> bool {
        has_about(dir)
    }

    fn listed(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        Ok(profiles::load(&app.state::<AppState>().data_dir, profile)?.mods.into_iter().map(|e| e.id).collect())
    }

    fn change_list(&self, app: &Core, profile: &str, add: &[String], drop: &[String]) -> Res<()> {
        commands::edit_list(app.state::<AppState>(), profile, |p| {
            p.mods.retain(|e| !drop.contains(&e.id));
            for key in add {
                if !p.mods.iter().any(|e| &e.id == key) {
                    p.mods.push(ProfileEntry { id: key.clone(), ..Default::default() });
                }
            }
            Ok(())
        })
        .map(|_| ())
    }

    fn issues(&self, app: &Core, keys: &[String]) -> Vec<Issue> {
        commands::check_order(app.state::<AppState>(), keys)
    }
}

#[cfg(test)]
mod tests {
    use super::super::settings::Settings;
    use crate::context::{tests::Quiet, Core};
    use crate::sources::resolve::{PlanItem, Reason};
    use crate::util::write_json;
    use std::fs;
    use std::path::Path;

    fn about(dir: &Path, name: &str, id: &str) {
        fs::create_dir_all(dir.join("About")).unwrap();
        fs::write(dir.join("About").join("About.xml"), format!("<ModMetaData><name>{name}</name><packageId>{id}</packageId></ModMetaData>")).unwrap();
    }

    #[test]
    fn profiles_list_mods_from_the_workshop_folder() {
        let tmp = std::env::temp_dir().join(format!("strata-rimworld-library-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let game = tmp.join("game");
        let workshop = tmp.join("workshop");
        about(&game.join("Data").join("Core"), "Core", "ludeon.rimworld");
        about(&workshop.join("111"), "Harmony", "brrainz.harmony");
        about(&workshop.join("222"), "Hugs", "unlimitedhugs.hugslib");
        let data = tmp.join("data");
        let s = |p: &Path| Some(p.display().to_string());
        let settings = Settings { game_dir: s(&game), workshop_dir: s(&workshop), config_dir: s(&tmp.join("config")), ..Default::default() };
        write_json(&data.join("rimworld").join("settings.json"), &settings).unwrap();
        let app = Core::new(data.clone(), crate::games::all(), Quiet::default());
        let rw = app.games().get("rimworld").unwrap();
        let id = rw.create_profile(&app, &crate::common::profiles::NewProfile { name: "Main".into(), copy_of: None, options: Default::default() }).unwrap();
        let mods = rw.mods().unwrap();

        let keys = |id: &str| mods.scan(&app, id).unwrap().mods.iter().map(|m| (m.key.clone(), m.enabled)).collect::<Vec<_>>();
        assert!(keys(&id).contains(&("brrainz.harmony".into(), false)), "{:?}", keys(&id));

        let item = |id: &str| PlanItem { full_name: id.into(), name: None, version: "0".into(), source: "workshop".into(), url: String::new(), size: 0, reason: Reason::Requested, replaces: None };
        let done = mods.install(&app, &id, &[item("222"), item("111")]).unwrap();
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        let listed = super::super::profiles::load(&data.join("rimworld"), &id).unwrap();
        let tail: Vec<&str> = listed.mods.iter().rev().take(2).map(|e| e.id.as_str()).collect();
        assert_eq!(tail, ["unlimitedhugs.hugslib", "brrainz.harmony"], "what the plan needs first comes first");

        mods.set_enabled(&app, &id, &["brrainz.harmony".into()], false).unwrap();
        assert!(keys(&id).contains(&("brrainz.harmony".into(), false)));
        mods.remove(&app, &id, &["unlimitedhugs.hugslib".into()]).unwrap();
        assert!(workshop.join("222").is_dir(), "the Workshop keeps its items");
        let _ = fs::remove_dir_all(&tmp);
    }
}
