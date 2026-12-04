//! A game Strata manages: the facts about it that never change (`GameDef`), what it can do
//! (`Game`), and the registry of every game (`Games`, kept in Tauri's state).

use super::import::Importer;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use tauri::ipc::Invoke;
use tauri::AppHandle;

/// A game's id, such as `rimworld`. It names the game's data folder and prefixes its commands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GameId(String);

impl GameId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for GameId {
    fn from(s: &str) -> Self {
        GameId(s.to_string())
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub struct GameDef {
    pub id: &'static str,
    pub name: &'static str,
    /// The Steam app whose Workshop items are this game's mods.
    pub workshop: Option<u32>,
    /// The Thunderstore and Mod Host community whose packages are this game's mods.
    pub community: Option<&'static str>,
    /// The game's name in Nexus Mods addresses and nxm:// links.
    pub nexus_domain: Option<&'static str>,
}

impl GameDef {
    /// Whether nxm:// and strata:// links can be for this game.
    pub fn takes_links(&self) -> bool {
        self.community.is_some() || self.nexus_domain.is_some()
    }
}

/// Where the game is installed, as `app_info` reports it.
pub struct Detected {
    pub installed: bool,
    pub dir: Option<String>,
}

/// The commands of one game, as `tauri::generate_handler!` builds them.
pub type Commands = Box<dyn Fn(Invoke) -> bool + Send + Sync>;

pub trait Game: Send + Sync {
    fn def(&self) -> &'static GameDef;
    /// Puts the game's own state in Tauri's care. `root` is the app's data folder; the game keeps
    /// its files in `<root>/<id>`.
    fn manage(&self, app: &AppHandle, root: &Path);
    /// The game's own commands, each named `<id>_…`.
    fn commands(&self) -> Commands;
    fn detect(&self, app: &AppHandle) -> Detected;
    /// Where Steam keeps the game's Workshop items, for a game with `def().workshop`.
    fn workshop_dir(&self, _app: &AppHandle) -> Option<PathBuf> {
        None
    }
    fn importer(&self) -> Option<&dyn Importer> {
        None
    }
}

pub struct Games(Vec<Box<dyn Game>>);

impl Games {
    pub fn new(games: Vec<Box<dyn Game>>) -> Self {
        Games(games)
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Game> {
        self.0.iter().map(|g| g.as_ref())
    }

    pub fn get(&self, id: &str) -> Res<&dyn Game> {
        self.iter().find(|g| g.def().id == id).ok_or_else(|| format!("Strata does not know the game {id}."))
    }
}
