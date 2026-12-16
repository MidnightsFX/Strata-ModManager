//! Where RimWorld lives on this machine, which version it is, and how to start it.

use crate::games::rimworld::settings::Settings;
use crate::steam::library;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const APP_ID: u32 = 294100;

/// Official content in release order. The game loads them in this order.
pub const OFFICIAL_IDS: [&str; 6] = [
    "ludeon.rimworld",
    "ludeon.rimworld.royalty",
    "ludeon.rimworld.ideology",
    "ludeon.rimworld.biotech",
    "ludeon.rimworld.anomaly",
    "ludeon.rimworld.odyssey",
];

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GameEnv {
    pub steam_root: Option<String>,
    pub game_dir: Option<String>,
    pub workshop_dir: Option<String>,
    /// The game's save data folder (holds Config, Saves, ...).
    pub config_dir: Option<String>,
    /// Full version, e.g. "1.7.5005 rev1082".
    pub version_full: Option<String>,
    /// Major.minor, e.g. "1.7".
    pub version: String,
    pub exe: Option<String>,
    #[serde(skip)]
    pub library: Option<PathBuf>,
    /// Things the user should fix in Settings.
    pub problems: Vec<String>,
}

impl GameEnv {
    pub fn game_dir(&self) -> Option<PathBuf> {
        self.game_dir.as_ref().map(PathBuf::from)
    }
    pub fn config_dir(&self) -> Option<PathBuf> {
        self.config_dir.as_ref().map(PathBuf::from)
    }
    pub fn workshop_dir(&self) -> Option<PathBuf> {
        self.workshop_dir.as_ref().map(PathBuf::from)
    }
}

pub fn default_config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let profile = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
        Some(profile.join(r"AppData\LocalLow\Ludeon Studios\RimWorld by Ludeon Studios"))
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(home.join("Library/Application Support/RimWorld"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(home.join(".config/unity3d/Ludeon Studios/RimWorld by Ludeon Studios"))
    }
}

/// On macOS the game's Data and Mods folders are inside its app bundle, so the bundle is the
/// game folder as well as what gets started.
const MAC_APP: &str = "RimWorldMac.app";

pub fn running() -> bool {
    !crate::common::process::running(&["RimWorld.exe", "RimWorldWin64.exe", "RimWorldWin.exe", "RimWorldLinux", MAC_APP]).is_empty()
}

fn find_exe(game_dir: &Path) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return game_dir.extension().is_some_and(|e| e == "app").then(|| game_dir.to_path_buf());
    }
    let names: &[&str] = if cfg!(windows) { &["RimWorld.exe", "RimWorldWin64.exe", "RimWorldWin.exe"] } else { &["RimWorldLinux"] };
    names.iter().map(|n| game_dir.join(n)).find(|p| p.exists())
}

/// Resolves every path, preferring what the user set in Settings over what was detected.
pub fn detect(settings: &Settings) -> GameEnv {
    let mut env = GameEnv { version: "1.7".into(), ..Default::default() };
    let steam = library::steam_root();
    env.steam_root = steam.as_ref().map(|p| p.display().to_string());
    let found = library::find_app(APP_ID, "RimWorld");

    let game_dir = settings
        .game_dir
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| found.as_ref().map(|f| f.install_dir.clone()))
        .map(|dir| if cfg!(target_os = "macos") && dir.join(MAC_APP).join("Data").exists() { dir.join(MAC_APP) } else { dir });
    match &game_dir {
        Some(dir) if dir.join("Data").exists() => {
            env.game_dir = Some(dir.display().to_string());
            env.exe = find_exe(dir).map(|p| p.display().to_string());
            if let Ok(text) = fs::read_to_string(dir.join("Version.txt")) {
                let full = text.trim().to_string();
                let num = full.split_whitespace().next().unwrap_or("");
                let short: Vec<&str> = num.split('.').take(2).collect();
                if short.len() == 2 {
                    env.version = short.join(".");
                }
                env.version_full = Some(full);
            }
        }
        Some(dir) => env.problems.push(format!("{} is not a RimWorld folder (it has no Data folder).", dir.display())),
        None => env.problems.push("RimWorld was not found. Set the game folder in Settings.".into()),
    }

    // The Workshop folder sits in the library that holds the game.
    env.library = found.as_ref().map(|f| f.library.clone());
    let workshop = settings
        .workshop_dir
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            found
                .as_ref()
                .map(|f| f.library.join("steamapps").join("workshop").join("content").join(APP_ID.to_string()))
        });
    if let Some(ws) = workshop {
        if ws.exists() {
            if env.library.is_none() {
                // steamapps/workshop/content/<appid> -> library root
                env.library = ws.ancestors().nth(4).map(Path::to_path_buf);
            }
            env.workshop_dir = Some(ws.display().to_string());
        } else {
            env.problems.push(format!("The Workshop folder {} does not exist yet.", ws.display()));
        }
    }

    let config = settings
        .config_dir
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(default_config_dir);
    match config {
        Some(c) if c.exists() => env.config_dir = Some(c.display().to_string()),
        Some(c) => env.problems.push(format!(
            "The game's data folder {} does not exist. Start RimWorld once, or set the folder in Settings.",
            c.display()
        )),
        None => env.problems.push("The game's data folder is unknown. Set it in Settings.".into()),
    }
    env
}

/// Starts the game. `save_data` points the game at a profile's own data folder.
pub fn launch(env: &GameEnv, save_data: Option<&Path>, extra_args: &[String]) -> Result<(), String> {
    let mut args: Vec<String> = Vec::new();
    if let Some(dir) = save_data {
        args.push(format!("-savedatafolder={}", dir.display()));
    }
    args.extend(extra_args.iter().cloned());

    if let (Some(exe), Some(dir)) = (&env.exe, &env.game_dir) {
        let exe_path = PathBuf::from(exe);
        let mut cmd = if cfg!(target_os = "macos") {
            let mut c = Command::new("open");
            c.arg("-a").arg(&exe_path).arg("--args");
            c
        } else {
            Command::new(&exe_path)
        };
        cmd.current_dir(dir).args(&args);
        cmd.spawn().map_err(|e| format!("Could not start {exe}: {e}"))?;
        return Ok(());
    }
    Err("RimWorld's program file was not found. Check the game folder in Settings.".into())
}
