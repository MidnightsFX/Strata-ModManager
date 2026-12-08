//! Where Conan Exiles lives on this machine, which edition it is, and the user's settings for it.

use crate::steam::{library, vdf};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const APP_ID: u32 = 440900;
pub const SERVER_APP_ID: u32 = 443030;
/// The Steam beta that holds the UE4 game from before Enhanced.
const LEGACY_BRANCH: &str = "conan-exiles-legacy";
const DIR_NAME: &str = "Conan Exiles";
pub const EXE: &str = "ConanSandbox.exe";
/// BattlEye's launcher, which Funcom's launcher runs to start the game under BattlEye.
const BATTLEYE_EXE: &str = "ConanSandbox_BE.exe";
/// The game's own process, which BattlEye's launcher starts.
const GAME_EXE: &str = "ConanSandbox-Win64-Shipping.exe";

/// The game's processes, while it starts or runs.
pub fn running() -> Vec<u32> {
    crate::common::process::running(&[BATTLEYE_EXE, GAME_EXE])
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "ConanSettings")]
pub struct Settings {
    /// Overrides the detected game folder. Empty means "detect".
    pub game_dir: String,
    /// Overrides the detected dedicated server folder. Empty means "detect".
    pub server_dir: String,
    #[ts(optional)]
    pub active_profile: Option<String>,
    /// Mod sources the user turned off, by id.
    pub disabled_sources: Vec<String>,
    /// Mods the user set to load before all others, by key.
    pub load_first: Vec<String>,
    /// Mods the user set to load after all others, by key.
    pub load_last: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ConanEdition")]
pub enum Edition {
    #[default]
    Enhanced,
    Legacy,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ConanEnv")]
pub struct Env {
    pub game_dir: Option<String>,
    pub exe: Option<String>,
    /// Where Steam keeps the game's Workshop items.
    pub workshop_dir: Option<String>,
    pub edition: Edition,
    /// Steam's build id of the installed game.
    pub build: Option<String>,
    /// Steam's install of the dedicated server, or the folder the user chose.
    pub server_dir: Option<String>,
    /// Things the user should fix in Settings.
    pub problems: Vec<String>,
}

impl Env {
    pub fn game_dir(&self) -> Option<PathBuf> {
        self.game_dir.as_ref().map(PathBuf::from)
    }
    pub fn workshop_dir(&self) -> Option<PathBuf> {
        self.workshop_dir.as_ref().map(PathBuf::from)
    }
    pub fn battleye_exe(&self) -> Option<PathBuf> {
        self.game_dir().map(|d| d.join("ConanSandbox").join("Binaries").join("Win64").join(BATTLEYE_EXE)).filter(|e| e.is_file())
    }
    /// The folder of loose mod paks and of the mod list.
    pub fn mods_dir(&self) -> Option<PathBuf> {
        self.game_dir().map(|d| d.join("ConanSandbox").join("Mods"))
    }
}

/// The path with each folder's name cased as on disk. Steam's registry keeps its own folder in
/// lowercase, and the mod list should name paks the way the game itself does.
fn on_disk(p: PathBuf) -> PathBuf {
    let Ok(real) = fs::canonicalize(&p) else { return p };
    let text = real.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        Some(_) => p,
        None => real,
    }
}

/// `…/steamapps/common/<game>` → the library that holds it.
fn library_of(game_dir: &Path) -> Option<PathBuf> {
    let steamapps = game_dir.parent()?.parent()?;
    steamapps.file_name()?.eq_ignore_ascii_case("steamapps").then(|| steamapps.parent().map(Path::to_path_buf))?
}

/// The installed edition and build, from the app manifest Steam keeps beside the game.
fn manifest(library: &Path) -> (Edition, Option<String>) {
    let path = library.join("steamapps").join(format!("appmanifest_{APP_ID}.acf"));
    let Some(doc) = fs::read_to_string(path).ok().and_then(|t| vdf::parse(&t).ok()) else { return (Edition::Enhanced, None) };
    let state = doc.get("AppState");
    let beta = ["MountedConfig", "UserConfig"].iter().find_map(|k| state.and_then(|s| s.get(k)).and_then(|c| c.str("BetaKey")).filter(|b| !b.is_empty()));
    let edition = if beta.is_some_and(|b| b.eq_ignore_ascii_case(LEGACY_BRANCH)) { Edition::Legacy } else { Edition::Enhanced };
    (edition, state.and_then(|s| s.str("buildid")).map(str::to_string))
}

pub fn detect(settings: &Settings) -> Env {
    let chosen = Some(settings.game_dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from);
    let found = library::find_app(APP_ID, DIR_NAME);
    let game_dir = chosen.or_else(|| found.as_ref().map(|f| f.install_dir.clone())).map(on_disk);
    let library = game_dir.as_deref().and_then(library_of).or_else(|| found.map(|f| on_disk(f.library)));
    let (edition, build) = library.as_deref().map(manifest).unwrap_or_default();
    let exe = game_dir.as_ref().map(|d| d.join(EXE)).filter(|e| e.is_file());
    let mut problems = Vec::new();
    match &game_dir {
        None => problems.push("Conan Exiles was not found. Set its folder in Settings.".to_string()),
        Some(d) if exe.is_none() => problems.push(format!("{EXE} is not in {}.", d.display())),
        _ => {}
    }
    Env {
        game_dir: game_dir.map(|d| d.display().to_string()),
        exe: exe.map(|e| e.display().to_string()),
        workshop_dir: library.map(|l| l.join("steamapps").join("workshop").join("content").join(APP_ID.to_string()).display().to_string()),
        edition,
        build,
        server_dir: server_dir(settings).map(|d| d.display().to_string()),
        problems,
    }
}

/// Where the dedicated server is: the folder the user chose, or Steam's install of it.
pub fn server_dir(settings: &Settings) -> Option<PathBuf> {
    let chosen = settings.server_dir.trim();
    if !chosen.is_empty() {
        return Some(PathBuf::from(chosen));
    }
    library::find_app(SERVER_APP_ID, "Conan Exiles Dedicated Server").map(|f| f.install_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_two_folders_up() {
        assert_eq!(library_of(Path::new(r"D:\Steam\steamapps\common\Conan Exiles")), Some(PathBuf::from(r"D:\Steam")));
        assert_eq!(library_of(Path::new(r"D:\Games\Conan Exiles")), None);
    }

    #[test]
    fn the_legacy_beta_is_the_legacy_edition() {
        let lib = std::env::temp_dir().join(format!("strata-conan-manifest-{}", std::process::id()));
        fs::create_dir_all(lib.join("steamapps")).unwrap();
        let write = |beta: &str| {
            let text = format!("\"AppState\"\n{{\n\t\"buildid\"\t\t\"27040835\"\n\t\"UserConfig\"\n\t{{\n\t\t\"BetaKey\"\t\t\"{beta}\"\n\t}}\n}}\n");
            fs::write(lib.join("steamapps").join(format!("appmanifest_{APP_ID}.acf")), text).unwrap();
        };
        write(LEGACY_BRANCH);
        assert_eq!(manifest(&lib), (Edition::Legacy, Some("27040835".into())));
        write("");
        assert_eq!(manifest(&lib).0, Edition::Enhanced);
        fs::remove_dir_all(&lib).unwrap();
    }
}
