//! Profiles: named mod lists, stored one folder each like r2modman does.
//!
//! A profile either shares the game's own data folder (its list is written to the game's
//! ModsConfig.xml) or is *isolated*: it gets its own data folder with its own mod settings and
//! saves, and the game is started with `-savedatafolder` pointing at it.

use crate::games::rimworld::model::Catalog;
use crate::common::profiles::{self as store, ProfileFile, ProfileHeader};
use crate::util::{Ctx, Res};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEntry {
    /// The game's id for the mod, or `steam:<workshop id>` when only the Workshop item is known.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workshop_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    /// Active mods in load order.
    pub mods: Vec<ProfileEntry>,
    pub isolated: bool,
    pub launch_args: String,
}

impl ProfileFile for Profile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

/// What RimWorld's profile cards show beyond the name and mod count.
pub const SUMMARY_FIELDS: &[&str] = &["isolated"];

pub use store::dir;

pub fn list(data: &Path) -> Vec<Profile> {
    store::list(data)
}

pub fn load(data: &Path, id: &str) -> Res<Profile> {
    store::load(data, id)
}

pub fn save(data: &Path, p: &mut Profile) -> Res<()> {
    store::save(data, p)
}

/// The isolated data folder handed to the game with `-savedatafolder`.
pub fn save_data_dir(data: &Path, id: &str) -> PathBuf {
    dir(data).join(id).join("data")
}

pub fn create(data: &Path, name: &str, mods: Vec<ProfileEntry>, isolated: bool) -> Res<Profile> {
    store::create(data, name, |p: &mut Profile, folder| {
        p.mods = mods;
        p.isolated = isolated;
        if isolated {
            fs::create_dir_all(folder.join("data").join("Config")).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

/// Copies the game's mod settings (Config/*.xml except the mod list) into an isolated profile.
pub fn copy_settings(from_save_data: &Path, to_save_data: &Path) -> Res<usize> {
    let src = from_save_data.join("Config");
    let dst = to_save_data.join("Config");
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    let mut copied = 0;
    for e in fs::read_dir(&src).ctx(|| format!("Could not read {}", src.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let path = e.path();
        if path.is_file() && name.to_lowercase().ends_with(".xml") && !name.eq_ignore_ascii_case("ModsConfig.xml") {
            fs::copy(&path, dst.join(&name)).map_err(|e| e.to_string())?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Fills in Workshop ids and names from installed mods, and replaces `steam:<id>`
/// placeholders once that Workshop item is installed.
pub fn enrich(entries: &mut Vec<ProfileEntry>, catalog: &Catalog) {
    for e in entries.iter_mut() {
        if let Some(ws) = e.id.strip_prefix("steam:") {
            if let Some(m) = catalog.by_workshop_id(ws) {
                e.id = m.key.clone();
            }
        }
        if let Some(m) = catalog.get(&e.id) {
            if let Some(ws) = m.workshop_id() {
                e.workshop_id = Some(ws.to_string());
            }
            e.name = Some(m.name.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.id.clone()));
}

// ---- Share codes -------------------------------------------------------------------------

const CODE_PREFIX: &str = "RWMM1-";

#[derive(Serialize, Deserialize)]
struct Shared {
    n: String,
    /// `[id, workshop id]` pairs; the workshop id is empty when unknown.
    m: Vec<(String, String)>,
}

/// A compact text code for a profile that can be pasted in chat.
pub fn to_code(p: &Profile) -> Res<String> {
    let shared = Shared {
        n: p.header.name.clone(),
        m: p.mods.iter().map(|e| (e.id.clone(), e.workshop_id.clone().unwrap_or_default())).collect(),
    };
    let json = serde_json::to_vec(&shared).map_err(|e| e.to_string())?;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&json).map_err(|e| e.to_string())?;
    let bytes = enc.finish().map_err(|e| e.to_string())?;
    Ok(format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

pub fn from_code(code: &str) -> Res<(String, Vec<ProfileEntry>)> {
    let body: String = code.trim().strip_prefix(CODE_PREFIX).ok_or("This is not a profile code.")?.split_whitespace().collect();
    let bytes = URL_SAFE_NO_PAD.decode(body.as_bytes()).map_err(|_| "The profile code is damaged.")?;
    let mut json = Vec::new();
    flate2::read::DeflateDecoder::new(&bytes[..])
        .take(16 * 1024 * 1024)
        .read_to_end(&mut json)
        .map_err(|_| "The profile code is damaged.")?;
    let shared: Shared = serde_json::from_slice(&json).map_err(|_| "The profile code is damaged.")?;
    let entries = shared
        .m
        .into_iter()
        .map(|(id, ws)| ProfileEntry { id: id.to_lowercase(), workshop_id: (!ws.is_empty()).then_some(ws), name: None })
        .collect();
    Ok((shared.n, entries))
}

/// The file format for exported profiles.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFile {
    pub format: String,
    pub game: String,
    pub name: String,
    pub mods: Vec<ProfileEntry>,
}

pub const EXPORT_FORMAT: &str = "strata/profile@1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trip() {
        let p = Profile {
            header: ProfileHeader { name: "Medieval run".into(), ..Default::default() },
            mods: vec![
                ProfileEntry { id: "brrainz.harmony".into(), workshop_id: Some("2009463077".into()), name: Some("Harmony".into()) },
                ProfileEntry { id: "ludeon.rimworld".into(), workshop_id: None, name: None },
            ],
            ..Default::default()
        };
        let code = to_code(&p).unwrap();
        assert!(code.starts_with(CODE_PREFIX));
        let (name, entries) = from_code(&format!("  {code}\n")).unwrap();
        assert_eq!(name, "Medieval run");
        assert_eq!(entries[0].workshop_id.as_deref(), Some("2009463077"));
        assert_eq!(entries[1].workshop_id, None);
        assert!(from_code("RWMM1-garbage!!").is_err());
        assert!(from_code("hello").is_err());
    }

    #[test]
    fn isolated_profiles_get_a_data_folder() {
        let tmp = std::env::temp_dir().join(format!("strata-profiles-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let p = create(&tmp, "Test", vec![], true).unwrap();
        assert!(save_data_dir(&tmp, &p.header.id).join("Config").exists());
        let q = create(&tmp, "Test 2", vec![], false).unwrap();
        assert!(!save_data_dir(&tmp, &q.header.id).exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
