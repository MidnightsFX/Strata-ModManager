//! The Valheim dedicated server, started with a profile's BepInEx.

use crate::util::{split_args, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerOptions {
    pub name: String,
    pub port: u16,
    pub world: String,
    pub password: String,
    pub public: bool,
    pub crossplay: bool,
    /// Where worlds are kept. Empty means the profile's own `server` folder.
    pub save_dir: String,
    /// World preset: Normal, Casual, Easy, Hard, Hardcore, Immersive or Hammer. Empty: none.
    pub preset: String,
    /// World modifiers, e.g. "combat" → "hard".
    pub modifiers: BTreeMap<String, String>,
    /// Seconds between saves; 0 keeps the game's default.
    pub save_interval: u32,
    /// Backups to keep; 0 keeps the game's default.
    pub backups: u32,
    pub extra_args: String,
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions {
            name: "Valheim server".into(),
            port: 2456,
            world: "Dedicated".into(),
            password: String::new(),
            public: false,
            crossplay: false,
            save_dir: String::new(),
            preset: String::new(),
            modifiers: BTreeMap::new(),
            save_interval: 0,
            backups: 0,
            extra_args: String::new(),
        }
    }
}

impl ServerOptions {
    /// The game's own rules for names and passwords, checked before it refuses to start.
    pub fn validate(&self) -> Res<()> {
        if self.name.trim().is_empty() || self.world.trim().is_empty() {
            return Err("The server needs a name and a world.".into());
        }
        if self.public && self.password.is_empty() {
            return Err("A public server needs a password.".into());
        }
        if !self.password.is_empty() {
            if self.password.chars().count() < 5 {
                return Err("The server password needs at least 5 characters.".into());
            }
            if self.name.contains(&self.password) {
                return Err("The server password cannot be part of the server name.".into());
            }
        }
        Ok(())
    }

    pub fn args(&self, save_dir: &Path, log: &Path) -> Vec<String> {
        let mut a: Vec<String> = ["-nographics", "-batchmode"].map(String::from).to_vec();
        let mut kv = |k: &str, v: String| {
            a.push(k.into());
            a.push(v);
        };
        kv("-name", self.name.trim().into());
        kv("-port", self.port.to_string());
        kv("-world", self.world.trim().into());
        if !self.password.is_empty() {
            kv("-password", self.password.clone());
        }
        kv("-public", if self.public { "1" } else { "0" }.into());
        kv("-savedir", save_dir.display().to_string());
        kv("-logFile", log.display().to_string());
        if !self.preset.is_empty() {
            kv("-preset", self.preset.clone());
        }
        if self.save_interval > 0 {
            kv("-saveinterval", self.save_interval.to_string());
        }
        if self.backups > 0 {
            kv("-backups", self.backups.to_string());
        }
        for (k, v) in &self.modifiers {
            a.push("-modifier".into());
            a.push(k.clone());
            a.push(v.clone());
        }
        if self.crossplay {
            a.push("-crossplay".into());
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

/// The server's arguments, with worlds in the profile's `server` folder unless set elsewhere.
pub fn args(v: &Value, profile_dir: &Path) -> Res<(Vec<String>, PathBuf)> {
    let o = read(v)?;
    o.validate()?;
    let save_dir = if o.save_dir.trim().is_empty() { profile_dir.join("server") } else { PathBuf::from(o.save_dir.trim()) };
    let log = profile_dir.join("server.log");
    Ok((o.args(&save_dir, &log), log))
}

/// Joins the profile's own server on this machine.
pub fn join(v: &Value) -> Res<(String, Option<String>)> {
    let o = read(v)?;
    Ok((format!("127.0.0.1:{}", o.port), Some(o.password).filter(|pw| !pw.is_empty())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_rules() {
        let mut o = ServerOptions { name: "Viking".into(), ..Default::default() };
        assert!(o.validate().is_ok());
        o.public = true;
        assert!(o.validate().is_err());
        o.password = "abc".into();
        assert!(o.validate().is_err());
        o.password = "king1".into();
        assert!(o.validate().is_ok());
        o.password = "Vikin".into();
        assert!(o.validate().is_err());
    }

    #[test]
    fn arguments() {
        let mut o = ServerOptions { password: "secret1".into(), preset: "Hard".into(), crossplay: true, ..Default::default() };
        o.modifiers.insert("combat".into(), "hard".into());
        let a = o.args(Path::new("S"), Path::new("L"));
        let s = a.join(" ");
        assert!(s.starts_with("-nographics -batchmode -name Valheim server -port 2456 -world Dedicated -password secret1 -public 0 -savedir S -logFile L"));
        assert!(s.contains("-preset Hard"));
        assert!(s.contains("-modifier combat hard"));
        assert!(s.ends_with("-crossplay"));
    }

    #[test]
    fn profiles_without_server_options_get_the_defaults() {
        let o = options(&Value::Null).unwrap();
        assert_eq!(o["port"], 2456);
        assert_eq!(join(&serde_json::json!({ "port": 2500, "password": "" })).unwrap(), ("127.0.0.1:2500".to_string(), None));
        let (a, log) = args(&Value::Null, Path::new("P")).unwrap();
        assert!(a.join(" ").contains(&format!("-savedir {}", Path::new("P").join("server").display())));
        assert_eq!(log, Path::new("P").join("server.log"));
    }
}
