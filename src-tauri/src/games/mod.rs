pub mod rimworld;
pub mod valheim;

use crate::steam::commands::Target;
use crate::util::Res;
use tauri::AppHandle;

/// The Steam side of a game, for the `steam_*` and `workshop_*` commands.
pub fn steam_target(app: &AppHandle, game: &str) -> Res<Target> {
    match game {
        "rimworld" => Ok(rimworld::commands::steam_target(app)),
        _ => Err(format!("Strata does not manage Steam Workshop items for {game}.")),
    }
}
