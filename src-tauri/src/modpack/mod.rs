//! Modpacks: a shared definition of a profile (its mods at exact versions, where each comes
//! from, and its settings files), and the 3-way merge that brings a subscriber's profile to a
//! new revision while keeping what the subscriber changed since the revision applied before.
//! A game supplies what differs: where its settings files live and which mod is its loader.

mod merge;
mod ops;
mod publish;

pub use merge::*;
pub use ops::*;
pub use publish::*;

use crate::sources::modhost::PackRef;
use crate::sources::{SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::Res;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const FORMAT: u32 = 1;
pub use crate::common::mods::NEXUS;
/// Sources every subscriber has, so a definition names them by id alone.
pub const RESERVED: [&str; 3] = [THUNDERSTORE, HEXIUM, NEXUS];
/// The largest settings file a modpack carries.
pub const MAX_FILE: u64 = 8 << 20;

/// The format Strata Mod Host stores; documented in its `docs/api.md`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub format: u32,
    pub community: String,
    #[serde(default)]
    pub sources: Vec<PackSource>,
    #[serde(default)]
    pub mods: Vec<PackMod>,
    #[serde(default)]
    pub config: Vec<ConfigRef>,
}

/// A source other than the reserved ones. Its id only names it inside the definition;
/// subscribers find their own copy of the source by `listing_url`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackSource {
    pub id: String,
    pub name: String,
    pub listing_url: String,
    pub api_base: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackMod {
    pub source: String,
    /// `Owner-Name`; for Nexus Mods, the folder the mod is installed in.
    pub name: String,
    pub version: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<u64>,
}

impl PackMod {
    /// What identifies the mod across revisions: its name, or a Nexus mod's id.
    pub fn key(&self) -> String {
        match self.mod_id {
            Some(id) if self.source == NEXUS => format!("nexus:{id}"),
            _ => self.name.to_lowercase(),
        }
    }

    pub fn label(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigRef {
    /// Relative to the profile, under one of the game's settings folders.
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

pub fn is_cfg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".cfg")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Refuses definitions this version cannot apply safely. `is_config_path` says which paths the
/// game lets a modpack write.
pub fn check(d: &Definition, community: &str, is_config_path: impl Fn(&str) -> bool) -> Res<()> {
    if d.format != FORMAT {
        return Err(format!("This modpack uses format {}; update Strata to follow it.", d.format));
    }
    if d.community != community {
        return Err(format!("This modpack is for {}, not {community}.", d.community));
    }
    for m in &d.mods {
        let known = RESERVED.contains(&m.source.as_str()) || d.sources.iter().any(|s| s.id == m.source);
        if !known || m.name.is_empty() || (m.source == NEXUS && (m.mod_id.is_none() || m.file_id.is_none())) {
            return Err(format!("The modpack's entry for {} is incomplete.", m.label()));
        }
    }
    for f in &d.config {
        if !is_config_path(&f.path) || f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("The modpack names a settings file Strata will not write: {}", f.path));
        }
    }
    Ok(())
}

/// The local id of the source a definition's mod comes from, or None when this machine does
/// not have that source.
pub fn local_source(d: &Definition, id: &str, sources: &[SourceConfig]) -> Option<String> {
    if RESERVED.contains(&id) {
        return Some(id.to_string());
    }
    let wanted = d.sources.iter().find(|s| s.id == id)?;
    let norm = |u: &str| u.trim_end_matches('/').to_ascii_lowercase();
    sources.iter().find(|s| norm(&s.listing_url) == norm(&wanted.listing_url)).map(|s| s.id.clone())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum Origin {
    /// A modpack on a Strata Mod Host server.
    Modhost(PackRef),
    /// A Thunderstore-style modpack package: its dependencies and its config files.
    #[serde(rename_all = "camelCase")]
    Package { source: String, full_name: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackLink {
    pub origin: Origin,
    /// The profile is the one the modpack is published from.
    #[serde(default)]
    pub author: bool,
    /// The revision (or package version) last applied or published.
    #[serde(default)]
    pub applied: String,
    /// The definition last applied or published: the common ancestor of the next merge.
    #[serde(default)]
    pub base: Definition,
    /// Apply (subscriber) or publish (author) without asking.
    #[serde(default)]
    pub auto: bool,
    /// Make the profile match the modpack exactly instead of keeping the subscriber's changes.
    #[serde(default)]
    pub mirror: bool,
    #[serde(default)]
    pub exclude_mods: Vec<String>,
    #[serde(default)]
    pub exclude_files: Vec<String>,
    /// Settings the author keeps out of the files the modpack shares.
    #[serde(default)]
    pub exclude_settings: Vec<SettingRef>,
}

/// One setting of a settings file, by the file's path in the modpack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingRef {
    pub path: String,
    pub section: String,
    pub key: String,
}

pub type Blobs = Vec<(String, Vec<u8>)>;

/// Contents of the settings files of applied and fetched revisions, by sha256, shared by all
/// profiles: `<data>/modpacks/blobs/<sha256>`.
pub fn blob_path(data: &Path, sha: &str) -> PathBuf {
    data.join("modpacks").join("blobs").join(sha)
}

pub fn store_blob(data: &Path, sha: &str, bytes: &[u8]) -> Res<()> {
    let path = blob_path(data, sha);
    if path.is_file() {
        return Ok(());
    }
    crate::util::write_atomic(&path, bytes)
}

pub fn read_blob(data: &Path, sha: &str) -> Option<String> {
    fs::read(blob_path(data, sha)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}
