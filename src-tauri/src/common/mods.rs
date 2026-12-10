//! What every game says about its mods: where a mod can be fetched from (`ModRef`), one row per
//! installed mod (`ModRow`), the problems in a mod list (`Issue`), and how a game whose profiles
//! hold their own mod files installs and removes them (`ModsOps`).

use super::trouble::LogSpot;
use super::Severity;
use crate::sources::resolve::{Plan, PlanItem, Request};
use crate::util::Res;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

/// A mod as its source knows it: enough to fetch it again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModRef {
    /// `workshop`, `nexus`, or the id of a Thunderstore-style index (`thunderstore`, `hexium`, a
    /// custom one).
    pub source: String,
    /// The mod within its source: a Workshop item id, a Nexus mod id, `Owner-Name`.
    pub id: String,
    /// A version (`1.2.3`) or, on Nexus, a file id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub version: Option<String>,
}

pub const WORKSHOP: &str = "workshop";
pub const NEXUS: &str = "nexus";

impl ModRef {
    pub fn new(source: &str, id: &str, version: Option<String>) -> Self {
        ModRef { source: source.to_string(), id: id.to_string(), version }
    }

    pub fn workshop(id: &str) -> Self {
        ModRef::new(WORKSHOP, id, None)
    }

    pub fn workshop_id(&self) -> Option<&str> {
        (self.source == WORKSHOP).then_some(self.id.as_str())
    }
}

/// Who put a mod's files where the game finds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InstalledBy {
    /// It comes with the game (RimWorld's Core and expansions).
    Game,
    /// The Steam client, for a Workshop subscription.
    Steam,
    /// Strata, which can update and remove it.
    Strata,
    /// Someone or something else: by hand, a build, another mod manager.
    User,
}

/// A mod another one needs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Dependency {
    /// The key of the mod that meets it.
    pub key: String,
    pub name: Option<String>,
    /// The oldest version that will do.
    pub version: Option<String>,
    pub fetch: Option<ModRef>,
    pub url: Option<String>,
    /// Other keys that meet it too.
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModRow {
    /// The game's id for the mod, unique among the installed ones: RimWorld's ModsConfig id,
    /// Valheim's package name or `local:<folder>`.
    pub key: String,
    /// The package id or package name as its author wrote it.
    pub package: String,
    pub name: String,
    pub authors: Vec<String>,
    pub description: String,
    pub website: Option<String>,
    pub version: Option<String>,
    /// A newer version its source has.
    pub latest: Option<String>,
    /// Where it can be fetched again; none for a mod that came from nowhere Strata knows.
    pub fetch: Option<ModRef>,
    /// What a modpack names it by; None when no modpack can.
    pub pack_key: Option<String>,
    pub installed_by: InstalledBy,
    /// Its files are switched on. A game that leaves mods out of a load order rather than
    /// switching off their files keeps this on.
    pub enabled: bool,
    /// Its author marked it deprecated.
    pub deprecated: bool,
    /// Local image files.
    pub icon: Option<String>,
    pub preview: Option<String>,
    /// The folders that hold its files.
    pub folders: Vec<String>,
    /// Its code files (Valheim's DLLs), to spot a mod installed twice.
    pub files: Vec<String>,
    pub dependencies: Vec<Dependency>,
    /// Keys it must load after and before, and keys it does not work with.
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible_with: Vec<String>,
    /// Game versions it says it supports, and whether the installed one is among them.
    pub supported_versions: Vec<String>,
    pub supports_current: bool,
    pub installed_at: Option<i64>,
    /// When its source last changed it.
    pub updated: Option<i64>,
    pub size: Option<u64>,
    /// The local folder or archive it is kept in step with.
    pub linked_path: Option<String>,
    /// Why it cannot be used, e.g. it shares its package id with another.
    pub problem: Option<String>,
}

impl ModRow {
    pub fn workshop_id(&self) -> Option<&str> {
        self.fetch.as_ref().and_then(ModRef::workshop_id)
    }
}

/// Where a load-order rule came from. Later variants are stronger and win when rules conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RuleSource {
    /// The community rules database.
    Community,
    /// A mod must load after a mod it needs.
    Dependency,
    /// The mod's own description of itself (RimWorld's About.xml).
    About,
    /// The user's own rules.
    User,
    /// Strata's own rules.
    Builtin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum IssueKind {
    /// The game's mod loader is missing, so no mod loads.
    LoaderMissing,
    /// In the list but not installed. `other` is an installed mod that may replace it.
    NotInstalled,
    /// It needs `other`, which is not installed.
    MissingDependency,
    /// It needs `other`, which is installed but not on.
    DependencyDisabled,
    /// It needs `version` of `other`, which is older.
    DependencyTooOld,
    /// It and `other` say they do not work together.
    Incompatible,
    /// A rule puts it and `other` in an order the list does not keep.
    LoadOrder,
    /// It does not list the installed game version.
    WrongVersion,
    /// It is in the list twice.
    Duplicate,
    /// It and `other` hold the same code, so the game loads only one of them.
    DuplicateFiles,
    /// It cannot be used.
    Unusable,
    /// `version` is out.
    UpdateAvailable,
    /// Its author marked it deprecated.
    Deprecated,
    /// The game said so in a log; `log` says where.
    Logged,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Issue {
    pub severity: Severity,
    pub kind: IssueKind,
    /// The mod it is about; none for the mod list as a whole.
    pub key: Option<String>,
    /// The other mod involved.
    pub other: Option<String>,
    /// Where to get the missing mod.
    pub fetch: Option<ModRef>,
    pub version: Option<String>,
    pub rule: Option<RuleSource>,
    pub message: String,
    pub log: Option<LogSpot>,
}

impl Issue {
    pub fn new(severity: Severity, kind: IssueKind, key: Option<&str>, message: String) -> Self {
        Issue { severity, kind, key: key.map(str::to_string), other: None, fetch: None, version: None, rule: None, message, log: None }
    }

    pub fn other(mut self, other: &str) -> Self {
        self.other = Some(other.to_string());
        self
    }
}

/// The game's mod loader in a profile, for a game that installs one apart from the mods.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LoaderInfo {
    pub name: String,
    pub present: bool,
    pub version: Option<String>,
    /// Strata installed it, so it can update it.
    pub managed: bool,
    /// More to show about it, such as the version of the part that injects it.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Scan {
    pub mods: Vec<ModRow>,
    pub loader: Option<LoaderInfo>,
    pub issues: Vec<Issue>,
    /// Problems the logs show that the user hid, left out of `issues`.
    pub hidden: Vec<Issue>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstallResult {
    pub scan: Scan,
    /// Mods that failed, with why.
    pub errors: Vec<String>,
}

/// How far an install is, sent as `mods-progress` events.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "InstallProgress")]
pub struct Progress {
    pub full_name: String,
    /// `download`, `install` or `done`.
    pub stage: String,
    pub done: u64,
    pub total: Option<u64>,
}

/// Reports (mod, stage, bytes so far, total).
pub type ProgressFn<'a> = &'a (dyn Fn(&str, &'static str, u64, Option<u64>) + Sync);

/// Sends install progress to the window.
pub fn emitter(app: &AppHandle) -> impl Fn(&str, &'static str, u64, Option<u64>) + Sync + '_ {
    move |full_name, stage, done, total| {
        let _ = app.emit("mods-progress", Progress { full_name: full_name.to_string(), stage: stage.to_string(), done, total });
    }
}

/// A game whose profiles hold their own copy of each mod's files.
pub trait ModsOps: Send + Sync {
    fn scan(&self, app: &AppHandle, profile: &str) -> Res<Scan>;
    /// `keys` are `ModRow::key`s.
    fn set_enabled(&self, app: &AppHandle, profile: &str, keys: &[String], enabled: bool) -> Res<Scan>;
    fn remove(&self, app: &AppHandle, profile: &str, keys: &[String]) -> Res<Scan>;
    /// What installing `requests` brings along.
    fn plan(&self, app: &AppHandle, profile: &str, requests: &[Request]) -> Res<Plan>;
    /// Updates for the given mods (all of them when `keys` is None), with what they need.
    fn plan_updates(&self, app: &AppHandle, profile: &str, keys: Option<&[String]>) -> Res<Plan>;
    fn install(&self, app: &AppHandle, profile: &str, items: &[PlanItem]) -> Res<InstallResult>;
    /// Installs `fetch` from a file the user downloaded on its source's site.
    fn install_file(&self, _app: &AppHandle, _profile: &str, fetch: &ModRef, _path: &std::path::Path) -> Res<InstallResult> {
        Err(format!("Strata cannot install {} from a downloaded file.", fetch.id))
    }
}
