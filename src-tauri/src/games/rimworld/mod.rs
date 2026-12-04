//! RimWorld: Steam Workshop and local mods, one shared mod library, profiles as ordered lists
//! written to `ModsConfig.xml`, and a rule-based load order.

pub mod about;
pub mod commands;
pub mod game;
pub mod import;
pub mod issues;
pub mod model;
pub mod modsconfig;
pub mod profiles;
#[cfg(test)]
mod real_install_tests;
pub mod rules;
pub mod saves;
pub mod scan;
pub mod settings;
pub mod sorter;
