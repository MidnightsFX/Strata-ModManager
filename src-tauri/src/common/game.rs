//! A game Strata manages: the facts about it that never change (`GameDef`), what it can do
//! (`Game`), and the registry of every game (`Games`, kept in Tauri's state).

use super::config::ConfigOps;
use super::mods::ModsOps;
use crate::modpack::ModpackOps;
use super::import::Importer;
use super::order::LoadOrder;
use super::server::ServerOps;
use super::profiles::{self, NewProfile};
use crate::sources::ModSource;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use tauri::ipc::Invoke;
use tauri::AppHandle;
use ts_rs::TS;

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
    pub nexus: Option<NexusGame>,
    /// The game's id on CurseForge.
    pub curseforge: Option<u32>,
}

#[derive(Clone, Copy)]
pub struct NexusGame {
    /// The game's name in Nexus Mods addresses and nxm:// links.
    pub domain: &'static str,
    /// Its id in the GraphQL API.
    pub id: u64,
}

impl GameDef {
    /// Whether nxm:// and strata:// links can be for this game.
    pub fn takes_links(&self) -> bool {
        self.community.is_some() || self.nexus.is_some()
    }
}

/// Where the game is installed, as `app_info` reports it.
pub struct Detected {
    pub installed: bool,
    pub dir: Option<String>,
}

/// The commands of one game, as `tauri::generate_handler!` builds them.
pub type Commands = Box<dyn Fn(Invoke) -> bool + Send + Sync>;

/// How to start the game. A game ignores what it cannot do.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct LaunchRequest {
    /// Without mods.
    pub vanilla: bool,
    /// Replaces loader files in the game folder that something other than Strata put there.
    pub replace_foreign: bool,
    /// Joins the profile's own server once the game is up.
    pub join: bool,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
pub struct Launched {
    /// What the user should know about this start, such as rebuilt mods copied in first.
    pub warnings: Vec<String>,
}

pub trait Game: Send + Sync {
    fn def(&self) -> &'static GameDef;
    /// Puts the game's own state in Tauri's care. `root` is the app's data folder; the game keeps
    /// its files in `<root>/<id>`.
    fn manage(&self, app: &AppHandle, root: &Path);
    /// The game's own commands, each named `<id>_…`.
    fn commands(&self) -> Commands;
    fn detect(&self, app: &AppHandle) -> Detected;
    /// `<app data>/<id>`: the game's settings, profiles and caches.
    fn data_dir(&self, app: &AppHandle) -> PathBuf;
    /// Makes `id` the profile in use. Returns where its mod list was written for the game, if
    /// it was.
    fn switch_profile(&self, app: &AppHandle, id: &str) -> Res<Option<String>>;
    /// Makes the profile `req` asks for and returns its id.
    fn create_profile(&self, app: &AppHandle, req: &NewProfile) -> Res<String>;
    /// Starts the game with the profile's mods.
    fn launch(&self, app: &AppHandle, profile: &str, req: &LaunchRequest) -> Res<Launched>;
    /// Moves a profile to the trash. Called with `profile_lock` held.
    fn delete_profile(&self, app: &AppHandle, id: &str) -> Res<()> {
        profiles::delete(&self.data_dir(app), id)
    }
    /// Held while a profile's files change, for a game whose other commands change them too.
    fn profile_lock<'a>(&self, _app: &'a AppHandle) -> Option<MutexGuard<'a, ()>> {
        None
    }
    /// The `profile.json` keys profile summaries carry in `extra`.
    fn summary_fields(&self) -> &'static [&'static str] {
        &[]
    }
    /// Where Steam keeps the game's Workshop items, for a game with `def().workshop`.
    fn workshop_dir(&self, _app: &AppHandle) -> Option<PathBuf> {
        None
    }
    fn importer(&self) -> Option<&dyn Importer> {
        None
    }
    /// A game whose profiles hold their own copy of each mod.
    fn mods(&self) -> Option<&dyn ModsOps> {
        None
    }
    /// A game whose mods load in the order of the profile's list.
    fn load_order(&self) -> Option<&dyn LoadOrder> {
        None
    }
    /// A game whose profiles can follow and publish modpacks on Strata Mod Host.
    fn modpacks(&self) -> Option<&dyn ModpackOps> {
        None
    }
    /// A game whose profiles have settings files to edit.
    fn config(&self) -> Option<&dyn ConfigOps> {
        None
    }
    /// A game with a dedicated server Strata runs.
    fn server(&self) -> Option<&dyn ServerOps> {
        None
    }
    /// Where the game's mods come from. The default is the Steam Workshop and Nexus Mods, as
    /// `def()` names them; a game with sources of its own puts them first.
    fn sources(&self, app: &AppHandle) -> Vec<Arc<dyn ModSource>> {
        crate::sources::shared(self.def(), app)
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
