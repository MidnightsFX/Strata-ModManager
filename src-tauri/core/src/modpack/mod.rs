//! Modpacks: a shared definition of a profile (its mods at exact versions, where each comes
//! from, and its settings files), and the 3-way merge that brings a subscriber's profile to a
//! new revision while keeping what the subscriber changed since the revision applied before.
//! A game supplies its mods and how to get them through [`engine::PackGame`].

pub mod code;
pub mod engine;
mod merge;
mod ops;
mod publish;
pub mod share;
mod wire;

pub use merge::*;
pub use ops::*;
pub use publish::*;

pub use crate::common::mods::{NEXUS, WORKSHOP};
use crate::sources::curseforge::CURSEFORGE;
use crate::sources::modhost::PackRef;
use crate::sources::modrinth::MODRINTH;
use crate::sources::{SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::Res;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// Content that ships with the game, such as RimWorld's expansions.
pub const OFFICIAL: &str = "official";
/// Sources every subscriber has, so a definition names them by id alone.
pub const RESERVED: [&str; 7] = [THUNDERSTORE, HEXIUM, NEXUS, WORKSHOP, CURSEFORGE, MODRINTH, OFFICIAL];
/// Names Mod Host keeps for itself, which no custom source may take.
const NOT_SOURCE_IDS: [&str; 2] = ["local", "custom"];
/// The largest settings file a modpack carries.
pub const MAX_FILE: u64 = 8 << 20;

/// A modpack's content, read from either format Strata Mod Host stores and written in the
/// oldest one that holds it (see `wire`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "serde_json::Value", into = "wire::V2")]
pub struct Definition {
    pub community: String,
    /// The mod list's order is the load order.
    pub ordered: bool,
    /// What the game must be for the mods to fit, such as Minecraft's version and loader.
    pub environment: BTreeMap<String, String>,
    pub sources: Vec<PackSource>,
    pub mods: Vec<PackMod>,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PackMod {
    pub source: String,
    /// `Owner-Name` for Thunderstore-style sources; the mod's, item's or project's id for others.
    pub id: String,
    /// What the user sees. For Workshop items, the time of the update.
    pub version: String,
    pub enabled: bool,
    /// The exact file, for sources that have files: Nexus Mods, CurseForge and Modrinth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where content that is not a mod goes, such as Minecraft's `resourcepacks`. On a Nexus mod,
    /// which of its page's files it is, when a profile can use several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The folder a Nexus mod is installed in, which format 1 names it by. Only Strata keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// How a definition's mods are identified and fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Thunderstore, Hexium and custom Thunderstore-style sources: `Owner-Name` at a version.
    Package,
    Nexus,
    Workshop,
    CurseForge,
    Modrinth,
    /// Never downloaded: it comes with the game.
    Official,
}

/// The key of a file from the Nexus page `id`.
pub fn nexus_key(id: &str, slot: Option<&str>) -> String {
    match slot {
        Some(slot) => format!("{NEXUS}:{id}:{slot}"),
        None => format!("{NEXUS}:{id}"),
    }
}

impl PackMod {
    pub fn kind(&self) -> Kind {
        match self.source.as_str() {
            NEXUS => Kind::Nexus,
            WORKSHOP => Kind::Workshop,
            CURSEFORGE => Kind::CurseForge,
            MODRINTH => Kind::Modrinth,
            OFFICIAL => Kind::Official,
            _ => Kind::Package,
        }
    }

    /// What identifies the mod across revisions, the same in both formats.
    pub fn key(&self) -> String {
        match self.kind() {
            Kind::Package => self.id.to_lowercase(),
            Kind::Official => format!("{OFFICIAL}:{}", self.id.to_lowercase()),
            Kind::Nexus => nexus_key(&self.id, self.slot.as_deref()),
            _ => format!("{}:{}", self.source, self.id),
        }
    }

    pub fn label(&self) -> &str {
        self.name.as_deref().or(self.folder.as_deref()).unwrap_or(&self.id)
    }

    /// Whether a revision names the exact download. Steam updates Workshop items by itself, and
    /// official content comes with the game.
    pub fn pinned(&self) -> bool {
        !matches!(self.kind(), Kind::Workshop | Kind::Official)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigRef {
    /// Relative to the profile, under one of the game's settings folders.
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Refuses definitions this version cannot apply safely. `is_config_path` says which paths the
/// game lets a modpack write.
pub fn check(d: &Definition, community: &str, is_config_path: impl Fn(&str) -> bool) -> Res<()> {
    if d.community != community {
        return Err(format!("This modpack is for {}, not {community}.", d.community));
    }
    if let Some(s) = d.sources.iter().find(|s| RESERVED.contains(&s.id.as_str()) || NOT_SOURCE_IDS.contains(&s.id.as_str())) {
        return Err(format!("The modpack names a mod source \"{}\", which is a name Strata keeps for itself.", s.id));
    }
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    // Modrinth ids go into API addresses.
    let base62 = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
    let mut keys = HashSet::new();
    for m in &d.mods {
        let known = RESERVED.contains(&m.source.as_str()) || d.sources.iter().any(|s| s.id == m.source);
        let complete = match m.kind() {
            Kind::Nexus | Kind::CurseForge => number(&m.id) && m.file.as_deref().is_some_and(number),
            Kind::Modrinth => base62(&m.id) && m.file.as_deref().is_some_and(base62),
            Kind::Workshop => number(&m.id) && m.file.is_none(),
            Kind::Package | Kind::Official => !m.id.is_empty() && m.file.is_none(),
        };
        if !known || !complete {
            return Err(format!("The modpack's entry for {} is incomplete.", m.label()));
        }
        if !keys.insert(m.key()) {
            return Err(format!("The modpack lists {} twice.", m.label()));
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
    /// A profile someone shared as a code. `id` names Strata's copy of what the code held; there
    /// is never a newer revision, only what could not be installed from this one.
    Code { id: String, name: String },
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
