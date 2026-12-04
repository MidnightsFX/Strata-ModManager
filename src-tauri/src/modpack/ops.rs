//! What a game whose profiles can follow and publish modpacks answers (`ModpackOps`), and the
//! shapes the Modpacks page and its dialogs use.

use super::{Edits, Origin, PackSource, Plan, SettingRef};
use crate::sources::modhost::Summary;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::AppHandle;
use ts_rs::TS;

pub trait ModpackOps: Send + Sync {
    /// The profile's modpack and what its newest revision would change (None when it follows none).
    fn check(&self, app: &AppHandle, profile: &str) -> Res<Option<PackStatus>>;
    /// Applies a revision with the subscriber's choices (change id -> take it).
    fn apply(&self, app: &AppHandle, profile: &str, revision: &str, choices: &HashMap<String, bool>) -> Res<PackApplied>;
    /// A new profile following a modpack, with its newest revision applied.
    fn subscribe(&self, app: &AppHandle, origin: Origin, name: &str) -> Res<PackApplied>;
    /// What a modpack link or page address points at.
    fn link_info(&self, app: &AppHandle, link: &str) -> Res<PackLinkInfo>;
    /// The turned-on mod sources that are Strata Mod Host servers, with how many modpacks each has.
    fn servers(&self, app: &AppHandle) -> Res<Vec<PackServer>>;
    /// What a profile could put in a modpack, for choosing what to leave out.
    fn contents(&self, app: &AppHandle, profile: &str) -> Res<PackContents>;
    /// For the profile a modpack is published from: what is not published yet (None for others).
    fn author_status(&self, app: &AppHandle, profile: &str) -> Res<Option<AuthorStatus>>;
    /// Publishes the profile as a new modpack; the profile is then the one it is published from.
    fn publish(&self, app: &AppHandle, req: PublishRequest) -> Res<PushOutcome>;
    /// Publishes what changed since the last revision; with `overwrite`, a newer revision on the
    /// server is replaced.
    fn push(&self, app: &AppHandle, profile: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome>;
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackStatus {
    pub origin: Origin,
    pub author: bool,
    pub applied: String,
    pub auto: bool,
    pub mirror: bool,
    /// Keys of the mods the modpack names.
    pub members: Vec<String>,
    /// The newest revision, when it could be checked.
    pub latest: Option<String>,
    /// What applying the newest revision would change.
    pub plan: Plan,
    /// Each change's default choice.
    pub choices: HashMap<String, bool>,
    /// The subscriber and the modpack changed something alike: the update is not applied
    /// without asking.
    pub conflicts: bool,
    pub error: Option<String>,
    /// The game is running with the profile, so nothing can be applied now.
    pub in_use: bool,
    /// Mod sources the newest revision uses that Strata does not have.
    pub missing_sources: Vec<PackSource>,
}

/// A modpack mod that needs a download through the Nexus Mods site.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NexusPending {
    pub name: String,
    pub mod_id: u64,
    pub file_id: u64,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackApplied {
    /// The profile it was applied to.
    pub profile: String,
    /// Changes that did not work, with why; they are offered again next time.
    pub problems: Vec<String>,
    /// Nexus Mods files to download through the site (no Premium account).
    pub nexus: Vec<NexusPending>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackLinkInfo {
    pub origin: Origin,
    pub summary: Summary,
    /// Mod sources the modpack uses that Strata does not have yet.
    pub missing_sources: Vec<PackSource>,
    /// Profiles that follow it already.
    pub following: Vec<String>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackServer {
    pub server: String,
    pub name: String,
    /// How many modpacks it has; None when it is not a Strata Mod Host server or did not answer.
    pub total: Option<usize>,
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackQuery {
    pub server: String,
    pub text: String,
    pub page: usize,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShareMod {
    pub key: String,
    pub name: String,
    pub version: String,
    /// Why it cannot be in a modpack.
    pub unshareable: Option<&'static str>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShareFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PackContents {
    pub mods: Vec<ShareMod>,
    pub files: Vec<ShareFile>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AuthorStatus {
    pub origin: Origin,
    pub applied: String,
    pub auto: bool,
    pub exclude_mods: Vec<String>,
    pub exclude_files: Vec<String>,
    pub exclude_settings: Vec<SettingRef>,
    /// What publishing now would change.
    pub edits: Edits,
    /// Settings files that would be shared for the first time: they can hold passwords, so they
    /// are never published without asking.
    pub new_files: Vec<String>,
    pub changelog: String,
    pub in_use: bool,
    pub signed_in: bool,
    pub unshareable: Vec<String>,
    pub too_big: Vec<String>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase", tag = "outcome")]
#[ts(export)]
pub enum PushOutcome {
    #[serde(rename_all = "camelCase")]
    Published { revision: i64, page_url: String },
    /// The modpack has a newer revision than this profile published (or, for a new modpack,
    /// the name is taken).
    Taken { latest: i64 },
    Unchanged,
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PublishRequest {
    pub id: String,
    pub server: String,
    pub owner: String,
    pub name: String,
    pub description: String,
    pub auto: bool,
    pub exclude_mods: Vec<String>,
    pub exclude_files: Vec<String>,
    /// Replace a modpack of that name that exists already.
    pub overwrite: bool,
}
