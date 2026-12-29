//! What a game whose profiles can follow and publish modpacks answers (`ModpackOps`), and the
//! shapes the Modpacks page and its dialogs use.

use super::code::Shared;
use super::{Edits, Origin, PackSource, Plan, SettingRef};
use crate::context::Core;
use crate::sources::modhost::Summary;
use crate::sources::pending::Pending;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

pub trait ModpackOps: Send + Sync {
    /// The profile's modpack and what its newest revision would change (None when it follows none).
    fn check(&self, app: &Core, profile: &str) -> Res<Option<PackStatus>>;
    /// Applies a revision with the subscriber's choices (change id -> take it).
    fn apply(&self, app: &Core, profile: &str, revision: &str, choices: &HashMap<String, bool>) -> Res<PackApplied>;
    /// A new profile following a modpack, with its newest revision applied.
    fn subscribe(&self, app: &Core, origin: Origin, name: &str) -> Res<PackApplied>;
    /// What a profile could put in a code, and what of it to leave out at first.
    fn share_options(&self, app: &Core, profile: &str) -> Res<ShareOptions>;
    /// The profile, ready to be written as a code or a `.strata` file.
    fn share(&self, app: &Core, req: &ShareRequest) -> Res<Shared>;
    /// What importing someone's code would bring; writes nothing.
    fn read_code(&self, app: &Core, code: &Shared) -> Res<CodePreview>;
    fn import_code(&self, app: &Core, code: &Shared, name: &str) -> Res<PackApplied>;
    /// What a modpack link or page address points at.
    fn link_info(&self, app: &Core, link: &str) -> Res<PackLinkInfo>;
    /// The Strata Mod Host servers that may have the game's modpacks, with how many each has.
    fn servers(&self, app: &Core) -> Res<Vec<PackServer>>;
    /// What a profile could put in a modpack, for choosing what to leave out.
    fn contents(&self, app: &Core, profile: &str) -> Res<PackContents>;
    /// How a profile's mods compare with its modpack's (None when it follows or publishes none).
    fn makeup(&self, app: &Core, profile: &str) -> Res<Option<PackMakeup>>;
    /// For the profile a modpack is published from: what is not published yet (None for others).
    fn author_status(&self, app: &Core, profile: &str) -> Res<Option<AuthorStatus>>;
    /// Publishes the profile as a new modpack; the profile is then the one it is published from.
    fn publish(&self, app: &Core, req: PublishRequest) -> Res<PushOutcome>;
    /// Publishes what changed since the last revision; with `overwrite`, a newer revision on the
    /// server is replaced.
    fn push(&self, app: &Core, profile: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome>;
    /// Replaces the README of the modpack the profile publishes with the markdown file at `path`.
    fn set_readme(&self, app: &Core, profile: &str, path: &str) -> Res<()>;
    /// Replaces the icon of the modpack the profile publishes with the image at `path`.
    fn set_icon(&self, app: &Core, profile: &str, path: &str) -> Res<()>;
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
    /// What runs with the profile (the game or its server, by name), so nothing can be applied now.
    pub in_use: Option<String>,
    /// Mod sources the newest revision uses that Strata does not have.
    pub missing_sources: Vec<PackSource>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackApplied {
    /// The profile it was applied to.
    pub profile: String,
    /// Changes that did not work, with why; they are offered again next time.
    pub problems: Vec<String>,
    /// Files only the user can download, on their sources' sites.
    pub pending: Vec<Pending>,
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
    /// The names of the profile's mods that need it.
    pub needed_by: Vec<String>,
}

/// How a profile's mods compare with the ones its modpack names, which is why their counts differ.
#[derive(Debug, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackMakeup {
    /// How many of the profile's mods the modpack names.
    pub shared: usize,
    /// Mods no modpack can name, such as local folders and builds.
    pub local: Vec<ShareMod>,
    /// Mods it does not name that the ones it names need: installing those brings them along.
    pub dependencies: Vec<ShareMod>,
    /// The profile's other mods it does not name: left out of it, or added here only.
    pub other: Vec<ShareMod>,
    /// Mods it names that the profile does not have.
    pub absent: Vec<String>,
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
pub struct ShareOptions {
    pub mods: Vec<ShareMod>,
    pub files: Vec<CodeFile>,
    /// Settings that look like a password, token or webhook, which start left out.
    pub secrets: Vec<SettingRef>,
}

/// A settings file a profile's code could hold.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodeFile {
    pub path: String,
    /// The size of what the code would hold of it.
    pub size: u64,
    /// How many settings that is, when only the ones not at their default go in; None for a file
    /// that goes in whole, because it does not say what its defaults are.
    pub settings: Option<usize>,
    /// It belongs to a mod the profile no longer has.
    pub leftover: bool,
    pub unshareable: Option<&'static str>,
    pub on: bool,
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShareRequest {
    pub id: String,
    pub exclude_mods: Vec<String>,
    /// The settings files to put in, by path.
    pub files: Vec<String>,
    pub exclude_settings: Vec<SettingRef>,
}

impl ShareOptions {
    /// What sharing the profile puts in the code unless the user chooses otherwise.
    pub fn defaults(&self, profile: &str) -> ShareRequest {
        ShareRequest { id: profile.into(), exclude_mods: vec![], files: self.files.iter().filter(|f| f.on).map(|f| f.path.clone()).collect(), exclude_settings: self.secrets.clone() }
    }
}

/// What someone's code holds, before anything is made of it.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodePreview {
    /// A name for the new profile: the code's, numbered when a profile has it already.
    pub name: String,
    /// What the profile was made for, such as Minecraft's version; empty when the code does not say.
    pub environment: String,
    pub mods: Vec<CodeMod>,
    pub files: Vec<ShareFile>,
    /// Mod sources its mods come from that Strata does not have yet.
    pub missing_sources: Vec<PackSource>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodeMod {
    pub name: String,
    /// Empty for mods that Steam or the game keeps up to date.
    pub version: String,
    pub enabled: bool,
    pub source: String,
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
    pub in_use: Option<String>,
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
    /// The path of a markdown file to publish as the modpack's README.
    pub readme: Option<String>,
    /// The path of a PNG, JPEG or WebP image to publish as the modpack's icon.
    pub icon: Option<String>,
    pub auto: bool,
    pub exclude_mods: Vec<String>,
    pub exclude_files: Vec<String>,
    /// Replace a modpack of that name that exists already.
    pub overwrite: bool,
}
