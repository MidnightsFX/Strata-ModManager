use crate::common::game::GameId;
use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// The `identifier` in tauri.conf.json, which names the data folder.
pub const IDENTIFIER: &str = "strata.modmanager";

/// The app's data folder: `STRATA_DATA_DIR` when it is set, else `strata.modmanager` in the
/// system's data folder, which is where Tauri puts an app's data too.
pub fn data_root() -> Res<PathBuf> {
    if let Some(dir) = std::env::var_os("STRATA_DATA_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    dirs::data_dir().map(|d| d.join(IDENTIFIER)).ok_or_else(|| "The system names no folder for app data.".into())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub active_game: Option<GameId>,
    /// The app is registered as the handler of nxm:// links.
    pub nexus_links: bool,
    /// The nxm:// handler that was registered before the app took over, put back when it stops.
    pub nexus_previous_handler: Option<String>,
    /// Other managers' profile folders the start-up import has offered (lowercase paths).
    pub import_seen: Vec<String>,
    /// The user asked not to be offered imports at start-up again.
    pub import_prompt_off: bool,
    /// A SteamCMD program the user chose; otherwise the copy the app sets up is used.
    pub steamcmd_path: Option<String>,
    /// Games the user turned off: they leave the game strip, and links and imports pass them by.
    pub disabled_games: Vec<GameId>,
    /// The welcome setup was finished or skipped. Settings saved before the setup existed lack
    /// it and count as done, so only a new install (no `app.json` yet) shows the setup.
    #[serde(default = "yes")]
    pub onboarded: bool,
}

fn yes() -> bool {
    true
}

impl AppSettings {
    pub fn game_on(&self, id: &GameId) -> bool {
        !self.disabled_games.contains(id)
    }
}

pub struct Shared {
    pub root_dir: PathBuf,
    app: Mutex<AppSettings>,
}

impl Shared {
    pub fn new(root_dir: PathBuf) -> Self {
        let app = read_json(&root_dir.join("app.json")).unwrap_or_default();
        Shared { root_dir, app: Mutex::new(app) }
    }

    pub fn settings(&self) -> MutexGuard<'_, AppSettings> {
        self.app.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save(&self, s: AppSettings) -> Res<()> {
        write_json(&self.root_dir.join("app.json"), &s)?;
        *self.settings() = s;
        Ok(())
    }

    /// Where the app sets up its own copy of SteamCMD.
    pub fn steamcmd_dir(&self) -> PathBuf {
        self.root_dir.join("steamcmd")
    }

    pub fn steamcmd_exe(&self) -> PathBuf {
        self.settings()
            .steamcmd_path
            .clone()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.steamcmd_dir().join(crate::steam::steamcmd::exe_name()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_install_gets_the_welcome_setup() {
        assert!(!AppSettings::default().onboarded);
        assert!(serde_json::from_str::<AppSettings>(r#"{"activeGame":"valheim"}"#).unwrap().onboarded);
        assert!(!serde_json::from_str::<AppSettings>(r#"{"onboarded":false}"#).unwrap().onboarded);
        let dir = std::env::temp_dir().join(format!("strata-onboarding-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!Shared::new(dir.clone()).settings().onboarded);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_data_folder_is_named_like_tauris() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
    }
}
