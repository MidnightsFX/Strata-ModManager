//! Valheim, a BepInEx game with a dedicated server and modpacks.

pub mod modpack;
#[cfg(test)]
mod real_tests;
pub mod server;

use crate::common::bepinex::{BepGame, BepState, Def, ServerDef};
use crate::common::game::{GameDef, NexusGame, SourceDef};
use tauri::{AppHandle, Manager};

pub const COMMUNITY: &str = "valheim";
const NEXUS_DOMAIN: &str = "valheim";

pub static DEF: GameDef = GameDef { id: "valheim", name: "Valheim", community: Some(COMMUNITY), packages: true, sources: &[SourceDef::Nexus(NexusGame { domain: NEXUS_DOMAIN, id: 3667 })] };

pub static BEP: Def = Def {
    game: &DEF,
    app_id: 892970,
    folder: "Valheim",
    exe: if cfg!(windows) {
        "valheim.exe"
    } else if cfg!(target_os = "macos") {
        "Valheim.app"
    } else {
        "valheim.x86_64"
    },
    loader: "denikson-BepInExPack_Valheim",
    r2modman: "Valheim",
    join: Some(server::join),
    server: Some(ServerDef {
        app_id: 896660,
        exe: if cfg!(windows) { "valheim_server.exe" } else { "valheim_server.x86_64" },
        folder: "Valheim dedicated server",
        bundled: None,
        options: server::options,
        args: server::args,
    }),
};

/// Valheim's modpacks.
pub struct Valheim;

struct State(BepState);

fn manage(app: &AppHandle, st: BepState) {
    app.manage(State(st));
}

pub fn state(app: &AppHandle) -> &BepState {
    &app.state::<State>().inner().0
}

pub fn game() -> BepGame {
    BepGame { def: &BEP, manage, state, modpacks: Some(&Valheim) }
}
