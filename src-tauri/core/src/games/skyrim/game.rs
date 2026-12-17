//! Where Skyrim lives on this machine: the game folder, the folders it keeps plugins.txt and its
//! .ini files in, the script extender, and the user's settings for it.

use super::Edition;
use crate::common::deploy::{self, Common, Location};
use crate::steam::library;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "SkyrimSettings")]
pub struct Settings {
    #[serde(flatten)]
    pub common: Common,
    /// Starts the game without the script extender's loader even when it is there.
    pub skip_script_extender: bool,
}

impl deploy::Settings for Settings {
    fn common(&self) -> &Common {
        &self.common
    }
    fn common_mut(&mut self) -> &mut Common {
        &mut self.common
    }
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimEnv")]
pub struct Env {
    #[serde(flatten)]
    pub loc: Location,
    /// The script extender's loader in the game folder, deployed or put there by hand.
    pub script_extender: Option<String>,
    /// Where the game came from, which names its folders: steam, gog, epic or microsoft.
    pub store: String,
    /// The folder of plugins.txt.
    pub local_dir: Option<String>,
    /// Documents\My Games\<game>: its .ini files, saves and logs.
    pub my_games: Option<String>,
}

impl deploy::Env for Env {
    fn loc(&self) -> &Location {
        &self.loc
    }
}

impl Env {
    pub fn game_dir(&self) -> Option<PathBuf> {
        self.loc.game_dir()
    }
    pub fn data_dir(&self) -> Option<PathBuf> {
        self.game_dir().map(|d| d.join("Data"))
    }
    pub fn local_dir(&self) -> Option<PathBuf> {
        self.local_dir.as_ref().map(PathBuf::from)
    }
}

impl Edition {
    pub fn app_id(self) -> u32 {
        match self {
            Edition::Le => 72850,
            Edition::Se => 489830,
        }
    }

    fn steam_dir(self) -> &'static str {
        match self {
            Edition::Le => "Skyrim",
            Edition::Se => "Skyrim Special Edition",
        }
    }

    pub fn exe(self) -> &'static str {
        match self {
            Edition::Le => "TESV.exe",
            Edition::Se => "SkyrimSE.exe",
        }
    }

    pub fn script_extender_exe(self) -> &'static str {
        match self {
            Edition::Le => "skse_loader.exe",
            Edition::Se => "skse64_loader.exe",
        }
    }

    pub fn script_extender(self) -> &'static str {
        match self {
            Edition::Le => "SKSE",
            Edition::Se => "SKSE64",
        }
    }

    /// LOOT's name for the game.
    pub fn loot_game(self) -> &'static str {
        match self {
            Edition::Le => "Skyrim",
            Edition::Se => "Skyrim Special Edition",
        }
    }
}

/// steam, gog, epic or microsoft: each store's Special Edition keeps its own plugins.txt and .ini
/// folders. The installers of GOG and Epic leave their own DLLs in the game folder.
fn store_of(edition: Edition, game_dir: &Path) -> &'static str {
    if edition == Edition::Le {
        "steam"
    } else if game_dir.join("Galaxy64.dll").is_file() {
        "gog"
    } else if game_dir.join("EOSSDK-Win64-Shipping.dll").is_file() {
        "epic"
    } else if game_dir.join("appxmanifest.xml").is_file() {
        "microsoft"
    } else {
        "steam"
    }
}

/// The name of the game's folders under %LOCALAPPDATA% and My Games.
fn folder_name(edition: Edition, store: &str) -> &'static str {
    match (edition, store) {
        (Edition::Le, _) => "Skyrim",
        (Edition::Se, "gog") => "Skyrim Special Edition GOG",
        (Edition::Se, "epic") => "Skyrim Special Edition EPIC",
        (Edition::Se, "microsoft") => "Skyrim Special Edition MS",
        (Edition::Se, _) => "Skyrim Special Edition",
    }
}

/// The user's Documents folder, wherever Windows was told to keep it.
fn documents() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let key = winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders").ok();
        if let Some(p) = key.and_then(|k| k.get_value::<String, _>("Personal").ok()).filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(p));
        }
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Documents"))
}

/// `local_appdata` is %LOCALAPPDATA%, where the game keeps plugins.txt.
pub fn detect(edition: Edition, settings: &Settings, data_dir: &Path, local_appdata: Option<&Path>) -> Env {
    let loc = Location::detect(edition.name(), &settings.common, data_dir, || library::find_app(edition.app_id(), edition.steam_dir()).map(|f| f.install_dir), edition.exe());
    let Some(dir) = loc.game_dir() else { return Env { loc, store: "steam".into(), ..Default::default() } };
    let store = store_of(edition, &dir);
    let folder = folder_name(edition, store);
    Env {
        store: store.into(),
        local_dir: local_appdata.map(|l| l.join(folder).display().to_string()),
        my_games: documents().map(|d| d.join("My Games").join(folder).display().to_string()),
        script_extender: Some(dir.join(edition.script_extender_exe())).filter(|p| p.is_file()).map(|p| p.display().to_string()),
        loc,
    }
}

/// The game's processes, while it runs.
pub fn running(edition: Edition) -> Vec<u32> {
    crate::common::process::running(&[edition.exe(), edition.script_extender_exe()])
}

/// The plugins in a folder, by their names on disk.
pub fn plugin_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| super::plugin::is_plugin(n)).collect())
        .unwrap_or_default();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_store_has_its_own_folders() {
        let dir = std::env::temp_dir().join(format!("strata-skyrim-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(folder_name(Edition::Se, store_of(Edition::Se, &dir)), "Skyrim Special Edition");
        fs::write(dir.join("Galaxy64.dll"), "").unwrap();
        assert_eq!(folder_name(Edition::Se, store_of(Edition::Se, &dir)), "Skyrim Special Edition GOG");
        assert_eq!(folder_name(Edition::Le, store_of(Edition::Le, &dir)), "Skyrim");
        fs::remove_file(dir.join("Galaxy64.dll")).unwrap();
        fs::write(dir.join("EOSSDK-Win64-Shipping.dll"), "").unwrap();
        assert_eq!(folder_name(Edition::Se, store_of(Edition::Se, &dir)), "Skyrim Special Edition EPIC");
        fs::remove_dir_all(&dir).unwrap();
    }
}
