//! A game Strata manages: the facts about it that never change (`GameDef`), what it can do
//! (`Game`), and the registry of every game (`Games`, which the `Core` holds).

use super::config::ConfigOps;
use super::deploy::DeployOps;
use super::mods::{ModsOps, NEXUS, WORKSHOP};
use crate::context::{Core, States};
use crate::modpack::ModpackOps;
use super::import::Importer;
use super::order::LoadOrder;
use super::server::ServerOps;
use super::profiles::{self, NewProfile};
use super::trouble::LogFile;
use crate::sources::curseforge::CURSEFORGE;
use crate::sources::modrinth::MODRINTH;
use crate::sources::{ModSource, HEXIUM, THUNDERSTORE};
use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use super::ops::OpsGuard;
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
    /// Its community on Strata Mod Host (and Thunderstore), where its modpacks are; none for a
    /// game without modpacks.
    pub community: Option<&'static str>,
    /// Its mods come from Thunderstore-style package sources, which `strata://add-source` links add.
    pub packages: bool,
    /// The sources any game can have that this one uses. A game with sources of its own, such as
    /// Valheim's package indexes, adds them in `Game::sources`.
    pub sources: &'static [SourceDef],
}

#[derive(Clone, Copy)]
pub enum SourceDef {
    /// The Steam app whose Workshop items are the game's mods.
    Workshop(u32),
    Nexus(NexusGame),
    /// The game's id on CurseForge.
    CurseForge(u32),
    /// Modrinth, which is all Minecraft.
    Modrinth,
}

impl SourceDef {
    /// The `source` of the `ModRef`s it serves, which also names it among the sources the user
    /// turned off.
    pub fn id(&self) -> &'static str {
        match self {
            SourceDef::Workshop(_) => WORKSHOP,
            SourceDef::Nexus(_) => NEXUS,
            SourceDef::CurseForge(_) => CURSEFORGE,
            SourceDef::Modrinth => MODRINTH,
        }
    }
}

pub fn source_name(id: &str) -> &str {
    match id {
        WORKSHOP => "Steam Workshop",
        NEXUS => "Nexus Mods",
        CURSEFORGE => "CurseForge",
        MODRINTH => "Modrinth",
        THUNDERSTORE => "Thunderstore",
        HEXIUM => "Hexium",
        other => other,
    }
}

#[derive(Clone, Copy)]
pub struct NexusGame {
    /// The game's name in Nexus Mods addresses and nxm:// links.
    pub domain: &'static str,
    /// Its id in the GraphQL API.
    pub id: u64,
}

impl GameDef {
    pub fn workshop(&self) -> Option<u32> {
        self.sources.iter().find_map(|s| if let SourceDef::Workshop(app) = s { Some(*app) } else { None })
    }

    pub fn nexus(&self) -> Option<NexusGame> {
        self.sources.iter().find_map(|s| if let SourceDef::Nexus(n) = s { Some(*n) } else { None })
    }

    /// The sources it names, without the ones in `off`.
    pub fn sources_on<'a>(&'a self, off: &'a [String]) -> impl Iterator<Item = &'a SourceDef> {
        self.sources.iter().filter(|s| !off.iter().any(|o| o == s.id()))
    }

    /// The source `id`, or why the game cannot use it.
    pub fn source(&self, id: &str, off: &[String]) -> Res<SourceDef> {
        let Some(s) = self.sources.iter().find(|s| s.id() == id) else { return Err(format!("{} has no mods on {}.", self.name, source_name(id))) };
        if off.iter().any(|o| o == id) {
            return Err(format!("{} is turned off for {} in Settings → Mod sources.", source_name(id), self.name));
        }
        Ok(*s)
    }
}

/// Where the game is installed, as `app_info` reports it.
pub struct Detected {
    pub installed: bool,
    pub dir: Option<String>,
}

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
    /// Keeps the game's own state among `states`. `root` is the app's data folder; the game keeps
    /// its files in `<root>/<id>`.
    fn manage(&self, states: &mut States, root: &Path);
    fn detect(&self, app: &Core) -> Detected;
    /// `<app data>/<id>`: the game's settings, profiles and caches.
    fn data_dir(&self, app: &Core) -> PathBuf;
    /// Makes `id` the profile in use. Returns where its mod list was written for the game, if
    /// it was.
    fn switch_profile(&self, app: &Core, id: &str) -> Res<Option<String>>;
    /// Makes the profile `req` asks for and returns its id.
    fn create_profile(&self, app: &Core, req: &NewProfile) -> Res<String>;
    /// Starts the game with the profile's mods.
    fn launch(&self, app: &Core, profile: &str, req: &LaunchRequest) -> Res<Launched>;
    /// Moves a profile to the trash. Called with `profile_lock` held.
    fn delete_profile(&self, app: &Core, id: &str) -> Res<()> {
        profiles::delete(&self.data_dir(app), id)
    }
    /// Held while a profile's files change, for a game whose other commands change them too.
    fn profile_lock<'a>(&self, _app: &'a Core) -> Option<OpsGuard<'a>> {
        None
    }
    /// Forgets what strata-cli may have changed on disk: the settings are read again, and the mods
    /// folders on the next load.
    fn reread(&self, app: &Core);
    /// The `profile.json` keys profile summaries carry in `extra`.
    fn summary_fields(&self) -> &'static [&'static str] {
        &[]
    }
    /// Where Steam keeps the game's Workshop items, for a game with `def().workshop()`.
    fn workshop_dir(&self, _app: &Core) -> Option<PathBuf> {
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
    /// A game whose mods Strata keeps in a mods folder and puts into the game folder.
    fn deploy<'a>(&self, _app: &'a Core) -> Option<&'a dyn DeployOps> {
        None
    }
    /// A game modded with BepInEx, whose profiles each hold a BepInEx install.
    fn bepinex<'a>(&self, _app: &'a Core) -> Option<&'a crate::common::bepinex::BepState> {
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
    /// The logs and crash reports the game and its server leave for a profile, for a game that
    /// can tell from them which mods are in trouble.
    fn logs(&self, _app: &Core, _profile: &str) -> Vec<LogFile> {
        Vec::new()
    }
    /// The ids of the sources the user turned off for this game.
    fn sources_off(&self, _app: &Core) -> Vec<String> {
        Vec::new()
    }
    /// Where the game's mods come from: the sources `def()` names that the user did not turn off.
    /// A game with sources of its own puts them first.
    fn sources(&self, app: &Core) -> Vec<Arc<dyn ModSource>> {
        crate::sources::shared(self.def(), app, &self.sources_off(app))
    }
    /// Loads what the window loads when it shows the game, for a program that goes straight to
    /// searching or installing: package listings, the mods on disk. Returns what failed to load.
    fn prepare(&self, _app: &Core) -> Vec<String> {
        Vec::new()
    }
    /// The profile in use, which every game keeps as `activeProfile` in its settings file.
    fn active_profile(&self, app: &Core) -> Option<String> {
        settings_file(&self.data_dir(app)).get("activeProfile").and_then(Value::as_str).map(str::to_string)
    }
    /// Turns the sources `off` off and the rest on. Every game keeps them as `disabledSources` in
    /// its settings file.
    fn set_sources_off(&self, app: &Core, off: &[String]) -> Res<()> {
        let dir = self.data_dir(app);
        {
            let _lock = self.profile_lock(app);
            let mut s = settings_file(&dir);
            s.insert("disabledSources".into(), Value::from(off.to_vec()));
            write_json(&dir.join("settings.json"), &s)?;
        }
        self.reread(app);
        Ok(())
    }
}

fn settings_file(dir: &Path) -> Map<String, Value> {
    read_json(&dir.join("settings.json")).unwrap_or_default()
}

/// The source `id` of the game, or why it cannot be used.
pub fn source_on(app: &Core, g: &dyn Game, id: &str) -> Res<SourceDef> {
    g.def().source(id, &g.sources_off(app))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{minecraft, rimworld, valheim};

    static ALL: GameDef = GameDef { id: "test", name: "Test", community: None, packages: false, sources: &[SourceDef::Workshop(1), SourceDef::Nexus(NexusGame { domain: "test", id: 2 }), SourceDef::CurseForge(3)] };

    fn ids<'a>(s: impl Iterator<Item = &'a SourceDef>) -> Vec<&'static str> {
        s.map(|s| s.id()).collect()
    }

    #[test]
    fn each_game_names_the_sources_it_uses() {
        assert_eq!(ids(rimworld::DEF.sources.iter()), [WORKSHOP]);
        assert_eq!(ids(valheim::DEF.sources.iter()), [NEXUS]);
        assert_eq!(ids(minecraft::DEF.sources.iter()), [MODRINTH, CURSEFORGE]);
        assert_eq!((rimworld::DEF.workshop(), valheim::DEF.nexus().map(|n| n.domain)), (Some(294100), Some("valheim")));
    }

    #[test]
    fn a_source_turned_off_is_left_out_and_refused() {
        let off = vec![NEXUS.to_string()];
        assert_eq!(ids(ALL.sources_on(&off)), [WORKSHOP, CURSEFORGE]);
        assert_eq!(ids(ALL.sources_on(&[])), [WORKSHOP, NEXUS, CURSEFORGE]);
        assert_eq!(ALL.source(CURSEFORGE, &off).map(|s| s.id()), Ok(CURSEFORGE));
        assert_eq!(ALL.source(NEXUS, &off).err().as_deref(), Some("Nexus Mods is turned off for Test in Settings → Mod sources."));
        assert_eq!(valheim::DEF.source(CURSEFORGE, &[]).err().as_deref(), Some("Valheim has no mods on CurseForge."));
    }
}
