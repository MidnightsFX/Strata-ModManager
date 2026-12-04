//! The installed mods, as the backend modules share them.

use crate::common::mods::ModRow;
use std::collections::HashMap;

/// Every installed mod, looked up by the id the game uses.
#[derive(Debug, Default)]
pub struct Catalog {
    pub mods: Vec<ModRow>,
    index: HashMap<String, usize>,
}

impl Catalog {
    pub fn new(mods: Vec<ModRow>) -> Self {
        let index = mods.iter().enumerate().map(|(i, m)| (m.key.clone(), i)).collect();
        Catalog { mods, index }
    }

    pub fn get(&self, id: &str) -> Option<&ModRow> {
        self.index.get(id).map(|i| &self.mods[*i])
    }

    /// Finds an installed mod by package id, accepting the `_steam` variant.
    pub fn find(&self, package_id: &str) -> Option<&ModRow> {
        self.get(package_id).or_else(|| self.get(&format!("{package_id}_steam")))
    }

    pub fn by_workshop_id(&self, workshop_id: &str) -> Option<&ModRow> {
        self.mods.iter().find(|m| m.workshop_id() == Some(workshop_id) && m.problem.is_none())
    }
}
