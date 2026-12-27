//! V Rising, a BepInEx game. Its BepInEx is the IL2CPP build, and most mods run on the server,
//! which Strata starts from the dedicated server or the copy inside the game's folder.

#[cfg(test)]
mod real_tests;
pub mod server;

use crate::common::bepinex::loader::BEPINEX;
use crate::common::bepinex::{BepGame, BepState, Def, ServerDef};
use crate::common::game::{GameDef, NexusGame, SourceDef};
use crate::context::{Core, States};

pub static DEF: GameDef = GameDef { id: "vrising", name: "V Rising", community: Some("v-rising"), packages: true, sources: &[SourceDef::Nexus(NexusGame { domain: "vrising", id: 4527 })] };

pub static BEP: Def = Def {
    game: &DEF,
    app_id: 1604030,
    folder: "VRising",
    bin: None,
    exe: "VRising.exe",
    loader: &BEPINEX,
    pack: "BepInEx-BepInExPack_V_Rising",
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

fn manage(states: &mut States, st: BepState) {
    states.manage(State(st));
}

fn state(app: &Core) -> &BepState {
    &app.state::<State>().0
}

pub fn game() -> BepGame {
    BepGame { def: &BEP, manage, state }
}
