//! Valheim profiles. A profile is a folder that is a complete BepInEx install
//! (`BepInEx/`, `winhttp.dll`, ...) plus `profile.json`, which lists the mods the app installed.

use super::game::LaunchOptions;
use super::server::ServerOptions;
use crate::profiles::{check_id, slug};
use crate::util::{now, read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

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
    /// "Owner-Name". The mod owns `BepInEx/<route>/<fullName>/` for each route it uses.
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VProfile {
    pub id: String,
    pub name: String,
    pub mods: Vec<InstalledMod>,
    pub launch: LaunchOptions,
    pub server: ServerOptions,
    pub notes: String,
    pub created: i64,
    pub modified: i64,
    pub last_launched: Option<i64>,
    /// The Gale or r2modman profile folder it was copied from.
    pub imported_from: Option<String>,
    /// The modpack the profile follows or publishes. A copy of the profile is not linked.
    pub modpack: Option<super::modpack::PackLink>,
}

impl VProfile {
    pub fn get(&self, full_name: &str) -> Option<&InstalledMod> {
        self.mods.iter().find(|m| m.full_name.eq_ignore_ascii_case(full_name))
    }

    pub fn summary(&self) -> VProfileSummary {
        VProfileSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            mod_count: self.mods.len(),
            modified: self.modified,
            last_launched: self.last_launched,
            modpack: self.modpack.as_ref().map(|l| l.origin.clone()),
            publishes: self.modpack.as_ref().is_some_and(|l| l.author),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VProfileSummary {
    pub id: String,
    pub name: String,
    pub mod_count: usize,
    pub modified: i64,
    pub last_launched: Option<i64>,
    pub modpack: Option<super::modpack::Origin>,
    /// The profile is the one its modpack is published from.
    pub publishes: bool,
}

pub fn dir(data: &Path) -> PathBuf {
    data.join("profiles")
}

pub fn path(data: &Path, id: &str) -> Res<PathBuf> {
    check_id(id)?;
    Ok(dir(data).join(id))
}

pub fn list(data: &Path) -> Vec<VProfile> {
    let mut out: Vec<VProfile> = fs::read_dir(dir(data))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let mut p: VProfile = read_json(&e.path().join("profile.json")).ok()?;
                    p.id = e.file_name().to_string_lossy().into_owned();
                    Some(p)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

pub fn load(data: &Path, id: &str) -> Res<VProfile> {
    let mut p: VProfile = read_json(&path(data, id)?.join("profile.json"))?;
    p.id = id.to_string();
    Ok(p)
}

pub fn save(data: &Path, p: &mut VProfile) -> Res<()> {
    p.modified = now();
    write_json(&path(data, &p.id)?.join("profile.json"), p)
}

fn check_name(data: &Path, name: &str, except: Option<&str>) -> Res<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    if list(data).iter().any(|p| p.name.eq_ignore_ascii_case(name) && Some(p.id.as_str()) != except) {
        return Err(format!("There is already a profile called \"{name}\"."));
    }
    Ok(name.to_string())
}

/// Makes an empty profile folder. The mod loader is installed separately.
pub fn create(data: &Path, name: &str) -> Res<VProfile> {
    let name = check_name(data, name, None)?;
    let base = slug(&name);
    let mut id = base.clone();
    let mut n = 2;
    while dir(data).join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let t = now();
    let mut p = VProfile { id, name, created: t, ..Default::default() };
    fs::create_dir_all(path(data, &p.id)?.join("BepInEx")).ctx(|| "Could not create the profile folder".to_string())?;
    save(data, &mut p)?;
    Ok(p)
}

/// A new profile with a copy of `from`'s folder: its mods, their configs and launch options.
pub fn duplicate(data: &Path, from: &str, name: &str) -> Res<VProfile> {
    let src = load(data, from)?;
    let mut p = create(data, name)?;
    let to = path(data, &p.id)?;
    let _ = fs::remove_dir_all(&to);
    super::files::copy_tree(&path(data, from)?, &to)?;
    p.mods = src.mods;
    p.launch = src.launch;
    p.server = src.server;
    p.notes = src.notes;
    save(data, &mut p)?;
    Ok(p)
}

pub fn rename(data: &Path, id: &str, name: &str) -> Res<VProfile> {
    let mut p = load(data, id)?;
    p.name = check_name(data, name, Some(id))?;
    save(data, &mut p)?;
    Ok(p)
}

/// Moves the profile's folder to `deleted-profiles` instead of erasing it.
pub fn delete(data: &Path, id: &str) -> Res<()> {
    let from = path(data, id)?;
    let trash = data.join("deleted-profiles");
    fs::create_dir_all(&trash).ctx(|| format!("Could not create {}", trash.display()))?;
    fs::rename(&from, trash.join(format!("{id}-{}", now()))).ctx(|| format!("Could not move {} away", from.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_duplicate_rename_delete() {
        let data = std::env::temp_dir().join(format!("strata-vprofiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let mut a = create(&data, "Main Run").unwrap();
        assert_eq!(a.id, "main-run");
        assert!(create(&data, "main run").is_err());
        a.mods.push(InstalledMod {
            full_name: "Owner-Mod".into(),
            version: "1.0.0".into(),
            source: "thunderstore".into(),
            enabled: true,
            installed_at: 0,
            display_name: None,
            ..Default::default()
        });
        save(&data, &mut a).unwrap();
        fs::write(path(&data, "main-run").unwrap().join("BepInEx").join("x.txt"), "x").unwrap();
        let b = duplicate(&data, "main-run", "Copy").unwrap();
        assert_eq!(b.mods.len(), 1);
        assert!(path(&data, &b.id).unwrap().join("BepInEx").join("x.txt").is_file());
        assert_eq!(load(&data, &b.id).unwrap().name, "Copy");
        rename(&data, &b.id, "Second").unwrap();
        assert_eq!(list(&data).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Main Run", "Second"]);
        delete(&data, &b.id).unwrap();
        assert_eq!(list(&data).len(), 1);
        fs::remove_dir_all(&data).unwrap();
    }
}
