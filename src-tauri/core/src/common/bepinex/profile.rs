//! Profiles of a game. A profile is a folder that is a complete install of the mod loader
//! (`BepInEx/`, `winhttp.dll`, ...) plus `profile.json`, which lists the mods the app installed.

use super::game::LaunchOptions;
use super::loader::ModLoader;
use crate::common::mods::{ModRef, NEXUS};
use crate::common::profiles::{self as store, ProfileFile, ProfileHeader};
use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NexusRef {
    pub mod_id: u64,
    pub file_id: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    /// "Owner-Name". The mod owns `<loader>/<route>/<fullName>/` for each route it uses.
    pub full_name: String,
    pub version: String,
    /// "thunderstore", "hexium", a custom source's id, "nexus" or "local".
    pub source: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub installed_at: i64,
    /// Shown instead of the package name, for mods whose name is not a package name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nexus: Option<NexusRef>,
    /// A local folder or archive the mod is kept in step with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_path: Option<String>,
    /// For a mod linked to a folder of built DLLs: the ones picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_files: Vec<String>,
    /// The linked source's newest file time when it was last copied in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_stamp: Option<i64>,
    /// Files outside the mod's own folders, relative to the profile (only the mod loader has these).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

impl InstalledMod {
    /// Its key in a modpack.
    pub fn pack_key(&self) -> String {
        match &self.nexus {
            Some(n) => format!("nexus:{}", n.mod_id),
            None => self.full_name.to_lowercase(),
        }
    }

    /// A modpack can name it: it came from a source, not a local folder or build.
    pub fn from_source(&self) -> bool {
        self.linked_path.is_none() && self.source != "local"
    }

    /// Where it can be fetched again; none for a local mod.
    pub fn fetch(&self) -> Option<ModRef> {
        match self.source.as_str() {
            "local" => None,
            NEXUS => self.nexus.as_ref().map(|n| ModRef::new(NEXUS, &n.mod_id.to_string(), Some(n.file_id.to_string()))),
            source => Some(ModRef::new(source, &self.full_name, Some(self.version.clone()))),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    pub mods: Vec<InstalledMod>,
    pub launch: LaunchOptions,
    /// The dedicated server's options, which each game reads its own way (null until set).
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub server: serde_json::Value,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

impl Profile {
    pub fn get(&self, full_name: &str) -> Option<&InstalledMod> {
        self.mods.iter().find(|m| m.full_name.eq_ignore_ascii_case(full_name))
    }
}

pub use store::{delete, path};

pub fn list(data: &Path) -> Vec<Profile> {
    store::list(data)
}

pub fn load(data: &Path, id: &str) -> Res<Profile> {
    store::load(data, id)
}

pub fn save(data: &Path, p: &mut Profile) -> Res<()> {
    store::save(data, p)
}

/// Makes an empty profile folder. The mod loader is installed separately.
pub fn create(l: &ModLoader, data: &Path, name: &str) -> Res<Profile> {
    store::create(data, name, |_: &mut Profile, folder| fs::create_dir_all(folder.join(l.root)).ctx(|| "Could not create the profile folder".to_string()))
}

/// A new profile with a copy of `from`'s folder: its mods, their configs and launch options.
pub fn duplicate(l: &ModLoader, data: &Path, from: &str, name: &str) -> Res<Profile> {
    let src = load(data, from)?;
    let mut p = create(l, data, name)?;
    let to = path(data, &p.header.id)?;
    let _ = fs::remove_dir_all(&to);
    crate::files::copy_tree(&path(data, from)?, &to)?;
    p.mods = src.mods;
    p.launch = src.launch;
    p.server = src.server;
    p.header.notes = src.header.notes;
    save(data, &mut p)?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::super::loader::BEPINEX;
    use super::*;

    #[test]
    fn duplicate_copies_the_folder_and_mods() {
        let data = std::env::temp_dir().join(format!("strata-vprofiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let mut a = create(&BEPINEX, &data, "Main Run").unwrap();
        a.mods.push(InstalledMod { full_name: "Owner-Mod".into(), version: "1.0.0".into(), source: "thunderstore".into(), enabled: true, ..Default::default() });
        save(&data, &mut a).unwrap();
        fs::write(path(&data, "main-run").unwrap().join("BepInEx").join("x.txt"), "x").unwrap();
        let b = duplicate(&BEPINEX, &data, "main-run", "Copy").unwrap();
        assert!(path(&data, &b.header.id).unwrap().join("BepInEx").join("x.txt").is_file());
        let b = load(&data, &b.header.id).unwrap();
        assert_eq!((b.header.name.as_str(), b.mods.len()), ("Copy", 1));
        assert_eq!(list(&data).len(), 2);
        fs::remove_dir_all(&data).unwrap();
    }
}
