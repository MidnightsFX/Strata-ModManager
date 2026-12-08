pub mod conan;
pub mod minecraft;
pub mod rimworld;
pub mod valheim;

use crate::common::game::Games;

/// Every game Strata manages, in the order the game picker lists them.
pub fn all() -> Games {
    Games::new(vec![Box::new(rimworld::RimWorld), Box::new(valheim::Valheim), Box::new(conan::Conan), Box::new(minecraft::Minecraft)])
}

#[cfg(test)]
mod pack_cases;
