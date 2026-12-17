//! Minecraft: Java Edition. Each profile is an instance folder that a Minecraft Launcher
//! installation uses as its game folder. Mods, resource packs and shader packs come from Modrinth
//! and CurseForge; Strata writes the Fabric or Quilt version file and the installation, and the
//! user presses Play in the launcher.

pub mod commands;
pub mod game;
mod install;
mod jar;
pub mod launcher;
mod logs;
mod modpack;
#[cfg(test)]
mod real_tests;
mod scan;

use crate::common::config::ConfigOps;
use crate::common::game::{Detected, Game, GameDef, LaunchRequest, Launched, SourceDef};
use crate::common::mods::{InstallResult, ModRef, ModsOps, Scan};
use crate::common::profiles::{self, NewProfile};
use crate::common::trouble::LogFile;
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::util::Res;
use commands::{state, MinecraftState};
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;

pub static DEF: GameDef = GameDef { id: "minecraft", name: "Minecraft", community: Some("minecraft"), packages: false, sources: &[SourceDef::Modrinth, SourceDef::CurseForge(game::CURSEFORGE_GAME)] };

pub struct Minecraft;

impl Game for Minecraft {
    fn def(&self) -> &'static GameDef {
        &DEF
    }

    fn manage(&self, states: &mut States, root: &Path) {
        states.manage(MinecraftState::new(root.join(DEF.id)));
    }

    fn detect(&self, app: &Core) -> Detected {
        let env = state(app).lock().env.clone();
        Detected { installed: env.minecraft_dir.is_some() && env.launcher.is_some(), dir: env.minecraft_dir }
    }

    fn data_dir(&self, app: &Core) -> PathBuf {
        state(app).data_dir.clone()
    }

    fn reread(&self, app: &Core) {
        state(app).reread();
    }

    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>> {
        commands::switch_profile(state(app), id)?;
        Ok(None)
    }

    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String> {
        commands::create_profile(state(app), req)
    }

    fn launch(&self, app: &Core, profile: &str, _req: &LaunchRequest) -> Res<Launched> {
        Ok(Launched { warnings: commands::launch(state(app), profile)? })
    }

    fn delete_profile(&self, app: &Core, id: &str) -> Res<()> {
        let st = state(app);
        commands::forget_installation(st, id);
        profiles::delete(&st.data_dir, id)
    }

    fn profile_lock<'a>(&self, app: &'a Core) -> Option<OpsGuard<'a>> {
        Some(app.state::<MinecraftState>().lock_ops())
    }

    fn summary_fields(&self) -> &'static [&'static str] {
        &["setup"]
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

    fn sources_off(&self, app: &Core) -> Vec<String> {
        state(app).lock().settings.disabled_sources.clone()
    }

    fn logs(&self, app: &Core, profile: &str) -> Vec<LogFile> {
        state(app).dir(profile).map(|d| logs::files(&d)).unwrap_or_default()
    }
}

impl ModsOps for Minecraft {
    fn scan(&self, app: &Core, profile: &str) -> Res<Scan> {
        commands::mods_scan(state(app), profile)
    }

    fn set_enabled(&self, app: &Core, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        commands::mods_set_enabled(state(app), profile, keys, enabled)
    }

    fn remove(&self, app: &Core, profile: &str, keys: &[String]) -> Res<Scan> {
        commands::mods_remove(state(app), profile, keys)
    }

    fn plan(&self, app: &Core, profile: &str, requests: &[Request]) -> Res<Plan> {
        commands::mods_plan(state(app), profile, requests)
    }

    fn plan_updates(&self, app: &Core, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        commands::mods_plan_updates(state(app), profile, keys)
    }

    fn install(&self, app: &Core, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        commands::mods_install(app, profile, items)
    }

    fn install_file(&self, app: &Core, profile: &str, fetch: &ModRef, path: &Path) -> Res<InstallResult> {
        commands::mods_install_file(app, profile, fetch, path)
    }
}

impl ConfigOps for Minecraft {
    fn dir(&self, app: &Core, profile: &str) -> Res<PathBuf> {
        Ok(state(app).dir(profile)?.join("config"))
    }

    fn owners(&self, app: &Core, profile: &str) -> Res<Vec<String>> {
        Ok(commands::mods_scan(state(app), profile)?.mods.into_iter().flat_map(|m| [m.name, m.package]).collect())
    }
}
