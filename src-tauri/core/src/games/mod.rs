pub mod conan;
pub mod grounded2;
pub mod hades2;
pub mod minecraft;
pub mod rimworld;
pub mod skyrim;
pub mod valheim;
pub mod vrising;

use crate::common::game::Games;

/// Every game Strata manages, in the order the game picker lists them.
pub fn all() -> Games {
    Games::new(vec![Box::new(rimworld::RimWorld), Box::new(valheim::game()), Box::new(conan::Conan), Box::new(minecraft::Minecraft), Box::new(skyrim::Skyrim(skyrim::Edition::Se)), Box::new(skyrim::Skyrim(skyrim::Edition::Le)), Box::new(grounded2::Grounded2), Box::new(vrising::game()), Box::new(hades2::game())])
}

#[cfg(test)]
mod pack_cases;
