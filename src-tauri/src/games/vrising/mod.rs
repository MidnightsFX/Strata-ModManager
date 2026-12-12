//! V Rising, a BepInEx game. Its BepInEx is the IL2CPP build, and most mods run on the server,
//! which Strata starts from the dedicated server or the copy inside the game's folder.

#[cfg(test)]
mod real_tests;
pub mod server;

use crate::common::bepinex::{BepGame, BepState, Def, ServerDef};
use crate::common::game::{GameDef, NexusGame, SourceDef};
use tauri::{AppHandle, Manager};

pub static DEF: GameDef = GameDef { id: "vrising", name: "V Rising", community: Some("v-rising"), packages: true, sources: &[SourceDef::Nexus(NexusGame { domain: "vrising", id: 4527 })] };

pub static BEP: Def = Def {
    game: &DEF,
    app_id: 1604030,
    folder: "VRising",
    exe: "VRising.exe",
    loader: "BepInEx-BepInExPack_V_Rising",
    r2modman: "VRising",
    join: None,
    server: Some(ServerDef {
        app_id: 1829350,
        exe: "VRisingServer.exe",
        folder: "VRisingDedicatedServer",
        bundled: Some("VRising_Server"),
        options: server::options,
        args: server::args,
    }),
};

struct State(BepState);

fn manage(app: &AppHandle, st: BepState) {
    app.manage(State(st));
}

fn state(app: &AppHandle) -> &BepState {
    &app.state::<State>().inner().0
}

pub fn game() -> BepGame {
    BepGame { def: &BEP, manage, state, modpacks: None }
}
