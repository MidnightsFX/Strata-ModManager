//! The V Rising server's options. Saves and settings go to `-persistentDataPath`, by default the
//! profile's `server` folder; `Settings\ServerHostSettings.json` and
//! `Settings\ServerGameSettings.json` there override the server's own defaults.

use crate::util::{split_args, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerOptions {
    pub name: String,
    /// The world's save folder.
    pub save_name: String,
    pub password: String,
    pub game_port: u16,
    pub query_port: u16,
    /// 0 keeps the server's setting.
    pub max_users: u32,
    /// Listed on Steam's and Epic's server lists.
    pub public: bool,
    pub lan: bool,
    /// Game settings preset, such as StandardPvE. Empty: the server's setting.
    pub preset: String,
    /// Difficulty_Easy, Difficulty_Normal or Difficulty_Brutal. Empty: the server's setting.
    pub difficulty: String,
    /// Where saves and settings are kept. Empty means the profile's own `server` folder.
    pub save_dir: String,
    pub extra_args: String,
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions {
            name: "V Rising server".into(),
            save_name: "world1".into(),
            password: String::new(),
            game_port: 9876,
            query_port: 9877,
            max_users: 0,
            public: false,
            lan: false,
            preset: String::new(),
            difficulty: String::new(),
            save_dir: String::new(),
            extra_args: String::new(),
        }
    }
}

impl ServerOptions {
    pub fn validate(&self) -> Res<()> {
        if self.name.trim().is_empty() || self.save_name.trim().is_empty() {
            return Err("The server needs a name and a save name.".into());
        }
        if self.save_name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            return Err("The save name is a folder name, so it cannot hold \\ / : * ? \" < > |.".into());
        }
        if self.game_port == self.query_port {
            return Err("The game port and the query port must differ.".into());
        }
        Ok(())
    }

    pub fn args(&self, data_dir: &Path, log: &Path) -> Vec<String> {
        let mut a = Vec::new();
        let mut kv = |k: &str, v: String| {
            a.push(k.to_string());
            a.push(v);
        };
        kv("-persistentDataPath", data_dir.display().to_string());
        kv("-serverName", self.name.trim().into());
        kv("-saveName", self.save_name.trim().into());
        kv("-logFile", log.display().to_string());
        kv("-gamePort", self.game_port.to_string());
        kv("-queryPort", self.query_port.to_string());
        if !self.password.is_empty() {
            kv("-password", self.password.clone());
        }
        if self.max_users > 0 {
            kv("-maxUsers", self.max_users.to_string());
        }
        kv("-listOnSteam", self.public.to_string());
        kv("-listOnEOS", self.public.to_string());
        kv("-lanMode", self.lan.to_string());
        if !self.preset.trim().is_empty() {
            kv("-preset", self.preset.trim().into());
        }
        if !self.difficulty.trim().is_empty() {
            kv("-difficultyPreset", self.difficulty.trim().into());
        }
        a.extend(split_args(&self.extra_args));
        a
    }
}

fn read(v: &Value) -> Res<ServerOptions> {
    if v.is_null() {
        return Ok(ServerOptions::default());
    }
    serde_json::from_value(v.clone()).map_err(|e| format!("Those server options are not valid: {e}"))
}

pub fn options(v: &Value) -> Res<Value> {
    serde_json::to_value(read(v)?).map_err(|e| e.to_string())
}

pub fn args(v: &Value, profile_dir: &Path) -> Res<(Vec<String>, PathBuf)> {
    let o = read(v)?;
    o.validate()?;
    let data_dir = if o.save_dir.trim().is_empty() { profile_dir.join("server") } else { PathBuf::from(o.save_dir.trim()) };
    let log = profile_dir.join("server.log");
    Ok((o.args(&data_dir, &log), log))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let mut o = ServerOptions::default();
        assert!(o.validate().is_ok());
        o.save_name = "a/b".into();
        assert!(o.validate().is_err());
        o.save_name = "world2".into();
        o.query_port = o.game_port;
        assert!(o.validate().is_err());
    }

    #[test]
    fn arguments() {
        let o = ServerOptions { password: "secret".into(), max_users: 10, preset: "StandardPvE".into(), extra_args: "-fps 60".into(), ..Default::default() };
        let s = o.args(Path::new("D"), Path::new("L")).join(" ");
        assert!(s.starts_with("-persistentDataPath D -serverName V Rising server -saveName world1 -logFile L -gamePort 9876 -queryPort 9877 -password secret -maxUsers 10"));
        assert!(s.contains("-listOnSteam false -listOnEOS false -lanMode false -preset StandardPvE"));
        assert!(!s.contains("-difficultyPreset"));
        assert!(s.ends_with("-fps 60"));
    }

    #[test]
    fn profiles_without_server_options_keep_their_server_in_the_profile() {
        assert_eq!(options(&Value::Null).unwrap()["gamePort"], 9876);
        let (a, log) = args(&Value::Null, Path::new("P")).unwrap();
        assert_eq!(a[..2], ["-persistentDataPath".to_string(), Path::new("P").join("server").display().to_string()]);
        assert_eq!(log, Path::new("P").join("server.log"));
    }
}
