//! The dedicated server (Steam app 443030), started with a profile's mods and settings files.

use super::commands::{self, ConanState};
use super::{game, modlist, Conan};
use crate::common::config::ConfigOps;
use crate::common::process::LaunchPlan;
use crate::common::server::ServerOps;
use crate::formats::ini::{self, Dialect};
use crate::util::{split_args, write_atomic, Ctx, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use ts_rs::TS;

/// The launcher at the top of the server folder starts this program, which opens a console of its
/// own, so Ctrl+C sent to the launcher never reaches it. Strata starts it directly.
const PROGRAM: &str = "ConanSandbox/Binaries/Win64/ConanSandboxServer-Win64-Shipping.exe";

fn program(server_dir: &Path) -> PathBuf {
    PROGRAM.split('/').fold(server_dir.to_path_buf(), |p, part| p.join(part))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "ConanServerOptions")]
pub struct ServerOptions {
    pub name: String,
    pub password: String,
    pub admin_password: String,
    pub port: u16,
    pub query_port: u16,
    pub max_players: u32,
    pub extra_args: String,
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions { name: "Conan Exiles server".into(), password: String::new(), admin_password: String::new(), port: 7777, query_port: 27015, max_players: 40, extra_args: String::new() }
    }
}

impl ServerOptions {
    pub fn validate(&self) -> Res<()> {
        if self.name.trim().is_empty() {
            return Err("The server needs a name.".into());
        }
        if self.port == 0 || self.query_port == 0 || self.max_players == 0 {
            return Err("The ports and the player limit cannot be 0.".into());
        }
        // The server also listens on the port after the game port, for pings.
        if self.query_port == self.port || self.query_port == self.port.wrapping_add(1) {
            return Err(format!("The query port cannot be {} or {}: the server uses both.", self.port, self.port.wrapping_add(1)));
        }
        Ok(())
    }

    pub fn args(&self) -> Vec<String> {
        let mut a = vec!["-log".to_string(), format!("-Port={}", self.port), format!("-QueryPort={}", self.query_port), format!("-MaxPlayers={}", self.max_players)];
        a.extend(split_args(&self.extra_args));
        a
    }

    /// The options the server reads from its settings files: (file, section, key, value).
    fn ini(&self) -> [(&'static str, &'static str, &'static str, String); 3] {
        [
            ("Engine.ini", "OnlineSubsystem", "ServerName", self.name.trim().to_string()),
            ("Engine.ini", "OnlineSubsystem", "ServerPassword", self.password.clone()),
            ("ServerSettings.ini", "ServerSettings", "AdminPassword", self.admin_password.clone()),
        ]
    }
}

fn settings_dir(server_dir: &Path) -> PathBuf {
    server_dir.join("ConanSandbox").join("Saved").join("Config").join("WindowsServer")
}

fn inis(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini"))).collect()).unwrap_or_default()
}

/// A profile's server settings files. The first time, they are copied from the installed
/// server, or start as an empty `ServerSettings.ini`.
pub fn profile_settings(dir: &Path, server_dir: Option<&Path>) -> Res<PathBuf> {
    if dir.is_dir() {
        return Ok(dir.to_path_buf());
    }
    fs::create_dir_all(dir).ctx(|| format!("Could not create {}", dir.display()))?;
    let from = server_dir.map(settings_dir).map(|d| inis(&d)).unwrap_or_default();
    for f in &from {
        fs::copy(f, dir.join(f.file_name().unwrap_or_default())).ctx(|| format!("Could not copy {}", f.display()))?;
    }
    if from.is_empty() {
        write_atomic(&dir.join("ServerSettings.ini"), b"[ServerSettings]\r\n")?;
    }
    Ok(dir.to_path_buf())
}

/// Puts the profile's settings files in the server's settings folder, with the options set.
fn place_settings(profile_dir: &Path, server_dir: &Path, o: &ServerOptions) -> Res<()> {
    let dest = settings_dir(server_dir);
    fs::create_dir_all(&dest).ctx(|| format!("Could not create {}", dest.display()))?;
    for f in inis(profile_dir) {
        fs::copy(&f, dest.join(f.file_name().unwrap_or_default())).ctx(|| format!("Could not copy {}", f.display()))?;
    }
    for file in ["Engine.ini", "ServerSettings.ini"] {
        let changes: Vec<ini::Change> = o.ini().into_iter().filter(|(f, ..)| *f == file).map(|(_, s, k, v)| (s.to_string(), k.to_string(), v)).collect();
        let path = dest.join(file);
        let text = fs::read_to_string(&path).unwrap_or_default();
        write_atomic(&path, ini::upsert(Dialect::Ini, &text, &changes).as_bytes())?;
    }
    Ok(())
}

fn state(app: &AppHandle) -> tauri::State<'_, ConanState> {
    app.state::<ConanState>()
}

impl ServerOps for Conan {
    fn exe(&self) -> &'static str {
        PROGRAM
    }

    fn steam_app(&self) -> Option<u32> {
        Some(game::SERVER_APP_ID)
    }

    fn installed_dir(&self, app: &AppHandle) -> Option<PathBuf> {
        game::server_dir(&state(app).lock().settings).filter(|d| program(d).is_file())
    }

    fn plan(&self, app: &AppHandle, profile: &str, server_dir: &Path) -> Res<(LaunchPlan, PathBuf)> {
        let o = commands::load_profile(&state(app), profile)?.server;
        o.validate()?;
        let args = std::iter::once("ConanSandbox".to_string()).chain(o.args()).collect();
        let plan = LaunchPlan { program: program(server_dir), args, cwd: server_dir.to_path_buf(), env: Vec::new() };
        Ok((plan, server_dir.join("ConanSandbox").join("Saved").join("Logs").join("ConanSandbox.log")))
    }

    fn prepare(&self, app: &AppHandle, profile: &str, server_dir: &Path, _replace_foreign: bool) -> Res<()> {
        let st = state(app);
        let p = commands::load_profile(&st, profile)?;
        let paks = commands::paks(&st, &p, "the server")?;
        modlist::write(&server_dir.join("ConanSandbox").join("Mods").join(modlist::FILE), &paks)?;
        let dir = profile_settings(&commands::settings_dir(&st, profile), Some(server_dir))?;
        place_settings(&dir, server_dir, &p.server)
    }

    fn options(&self, app: &AppHandle, profile: &str) -> Res<Value> {
        serde_json::to_value(commands::load_profile(&state(app), profile)?.server).map_err(|e| e.to_string())
    }

    fn set_options(&self, app: &AppHandle, profile: &str, options: Value) -> Res<()> {
        let o: ServerOptions = serde_json::from_value(options).map_err(|e| format!("Bad server options: {e}"))?;
        o.validate()?;
        let st = state(app);
        let _ops = st.lock_ops();
        let mut p = commands::load_profile(&st, profile)?;
        p.server = o;
        commands::store_profile(&st, &mut p)
    }
}

impl ConfigOps for Conan {
    fn dir(&self, app: &AppHandle, profile: &str) -> Res<PathBuf> {
        let server = crate::common::server::server_dir(app, self, self).map(|(d, _)| d);
        profile_settings(&commands::settings_dir(&state(app), profile), server.as_deref())
    }

    fn owners(&self, _app: &AppHandle, _profile: &str) -> Res<Vec<String>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_become_arguments_and_settings() {
        let mut o = ServerOptions { name: "Exiles".into(), password: "pw".into(), extra_args: "-MULTIHOME=10.0.0.2".into(), ..Default::default() };
        assert!(o.validate().is_ok());
        assert_eq!(o.args().join(" "), "-log -Port=7777 -QueryPort=27015 -MaxPlayers=40 -MULTIHOME=10.0.0.2");
        o.query_port = 7778;
        assert!(o.validate().is_err());

        let root = std::env::temp_dir().join(format!("strata-conan-server-{}", std::process::id()));
        let (server, profile) = (root.join("server"), root.join("profile"));
        fs::create_dir_all(settings_dir(&server)).unwrap();
        fs::write(settings_dir(&server).join("Game.ini"), "[/Script/Engine.GameSession]\r\nMaxPlayers=40\r\n").unwrap();
        let dir = profile_settings(&profile, Some(&server)).unwrap();
        fs::write(dir.join("Engine.ini"), "[OnlineSubsystem]\r\nServerName=Old\r\n").unwrap();
        place_settings(&dir, &server, &o).unwrap();
        let engine = fs::read_to_string(settings_dir(&server).join("Engine.ini")).unwrap();
        assert!(engine.contains("ServerName=Exiles") && engine.contains("ServerPassword=pw") && !engine.contains("Old"));
        assert!(fs::read_to_string(settings_dir(&server).join("ServerSettings.ini")).unwrap().contains("AdminPassword="));
        assert!(dir.join("Game.ini").is_file());
        fs::remove_dir_all(&root).unwrap();
    }
}
