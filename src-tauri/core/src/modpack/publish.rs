//! Turning an author's profile into the next revision of their modpack.

use super::{same_file, same_value, Definition, PackMod};
use crate::formats::ini::{self, Dialect};
use serde::Serialize;
use std::collections::HashMap;
use ts_rs::TS;

/// What an author's profile holds now, to publish.
pub struct Snapshot {
    pub definition: Definition,
    /// The settings files' contents by SHA-256.
    pub blobs: HashMap<String, Vec<u8>>,
    /// Mods a modpack cannot name: local folders and builds, and mods from sources this app no longer has.
    pub unshareable: Vec<String>,
    pub too_big: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModEdit {
    pub key: String,
    pub name: String,
    /// The version published before; None for a mod new to the modpack.
    pub from: Option<String>,
    /// The version to publish; None for a mod leaving it.
    pub to: Option<String>,
    /// On or off now, when that changed (or for a new mod).
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingEdit {
    pub section: String,
    pub key: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FileEditAction {
    Add,
    Remove,
    Change,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileEdit {
    pub path: String,
    pub action: FileEditAction,
    /// For .cfg files: the settings that differ.
    pub settings: Vec<SettingEdit>,
}

/// The game the modpack is made for, before and after, as the game describes it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct EnvironmentEdit {
    pub from: String,
    pub to: String,
}

/// How an author's profile differs from what was published last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export, rename = "PackEdits")]
pub struct Edits {
    pub mods: Vec<ModEdit>,
    pub files: Vec<FileEdit>,
    /// Mods that stay in the modpack are in a different load order.
    pub order: bool,
    pub environment: Option<EnvironmentEdit>,
}

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.mods.is_empty() && self.files.is_empty() && !self.order && self.environment.is_none()
    }

    /// Settings files that would be shared for the first time.
    pub fn new_files(&self) -> Vec<String> {
        self.files.iter().filter(|f| f.action == FileEditAction::Add).map(|f| f.path.clone()).collect()
    }
}

/// The settings that differ between two copies of a settings file. A setting new in `now` that
/// holds its declared default is not a difference: BepInEx writes those when a mod adds a setting.
fn setting_edits(d: Dialect, before: Option<&str>, now: &str) -> Vec<SettingEdit> {
    let old = before.map(|t| ini::entries(d, t)).unwrap_or_default();
    let new = ini::entries(d, now);
    let edit = |(s, k): &(String, String), from: Option<&str>, to: Option<&str>| SettingEdit { section: s.clone(), key: k.clone(), from: from.map(str::to_string), to: to.map(str::to_string) };
    let mut out = Vec::new();
    for (id, e) in &new {
        match old.get(id) {
            Some(o) if same_value(&o.value, &e.value) => {}
            Some(o) => out.push(edit(id, Some(&o.value), Some(&e.value))),
            None if e.default.as_deref().is_some_and(|d| same_value(d, &e.value)) => {}
            None => out.push(edit(id, None, Some(&e.value))),
        }
    }
    out.extend(old.iter().filter(|(id, _)| !new.contains_key(*id)).map(|(id, o)| edit(id, Some(&o.value), None)));
    out.sort_by(|a, b| (&a.section, &a.key).cmp(&(&b.section, &b.key)));
    out
}

/// The settings of a BepInEx `.cfg` that are not at the default it declares, as a file of only
/// those; None when there are none. BepInEx keeps the settings of such a file and adds the others
/// at their defaults. A setting with no declared default counts as changed: BepInEx writes one
/// that way when no mod has asked for it yet, and some mods only do once a world loads. A file
/// that is not in BepInEx's form comes back whole.
pub fn changed_settings(text: &str) -> Option<String> {
    let changed = setting_edits(Dialect::Cfg, None, text).into_iter().map(|e| (e.section, e.key)).collect();
    let picked = ini::pick(Dialect::Cfg, text, &changed).unwrap_or_else(|| text.to_string());
    (!picked.is_empty()).then_some(picked)
}

/// The definition to publish and how it differs from the one published last (`base`, whose
/// settings files `base_text` reads by SHA-256). A settings file that differs only in what
/// BepInEx rewrites (order, comments, line endings, number formatting, new settings at their
/// default) keeps the published copy, and a new .cfg file holding only defaults stays out: the
/// game writes it for every subscriber anyway. A mod a revision cannot pin keeps its published
/// version, so Steam updating it is no reason for a revision.
pub fn to_publish(base: &Definition, snap: &Snapshot, base_text: impl Fn(&str) -> Option<String>, dialect: impl Fn(&str) -> Option<Dialect>) -> (Definition, Edits) {
    let mut d = snap.definition.clone();
    let mut edits = Edits::default();
    let old: HashMap<String, &PackMod> = base.mods.iter().map(|m| (m.key(), m)).collect();
    for m in &mut d.mods {
        let key = m.key();
        let name = m.label().to_string();
        match old.get(&key) {
            None => edits.mods.push(ModEdit { key, name, from: None, to: Some(m.version.clone()), enabled: Some(m.enabled) }),
            Some(o) => {
                if !m.pinned() {
                    m.version = o.version.clone();
                }
                let toggled = o.enabled != m.enabled;
                if o.version != m.version || o.file != m.file || toggled {
                    edits.mods.push(ModEdit { key, name, from: Some(o.version.clone()), to: Some(m.version.clone()), enabled: toggled.then_some(m.enabled) });
                }
            }
        }
    }
    for o in &base.mods {
        if !d.mods.iter().any(|m| m.key() == o.key()) {
            edits.mods.push(ModEdit { key: o.key(), name: o.label().to_string(), from: Some(o.version.clone()), to: None, enabled: None });
        }
    }
    edits.mods.sort_by_key(|m| m.name.to_lowercase());
    if d.ordered {
        let keys = |l: &[PackMod]| l.iter().map(PackMod::key).collect::<Vec<_>>();
        let (before, now) = (keys(&base.mods), keys(&d.mods));
        let shared = |l: &[String], other: &[String]| l.iter().filter(|k| other.contains(k)).cloned().collect::<Vec<_>>();
        edits.order = shared(&before, &now) != shared(&now, &before);
    }

    let text = |sha: &str| snap.blobs.get(sha).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    let mut config = Vec::new();
    for c in &d.config {
        let file = |action, settings| FileEdit { path: c.path.clone(), action, settings };
        let dialect = dialect(&c.path);
        match base.config.iter().find(|o| o.path == c.path) {
            Some(o) if o.sha256 == c.sha256 => config.push(c.clone()),
            Some(o) => {
                let now = text(&c.sha256);
                let (same, settings) = match base_text(&o.sha256) {
                    Some(before) if let Some(d) = dialect => {
                        let s = setting_edits(d, Some(&before), &now);
                        (s.is_empty(), s)
                    }
                    Some(before) => (same_file(dialect, &c.path, &before, &now), vec![]),
                    None => (false, vec![]),
                };
                if same {
                    config.push(o.clone());
                } else {
                    config.push(c.clone());
                    edits.files.push(file(FileEditAction::Change, settings));
                }
            }
            None => {
                let settings = dialect.map(|d| setting_edits(d, None, &text(&c.sha256))).unwrap_or_default();
                if dialect == Some(Dialect::Cfg) && settings.is_empty() {
                    continue;
                }
                config.push(c.clone());
                edits.files.push(file(FileEditAction::Add, settings));
            }
        }
    }
    for o in &base.config {
        if !d.config.iter().any(|c| c.path == o.path) {
            edits.files.push(FileEdit { path: o.path.clone(), action: FileEditAction::Remove, settings: vec![] });
        }
    }
    edits.files.sort_by(|a, b| a.path.cmp(&b.path));
    d.config = config;
    (d, edits)
}

/// The revision's notes, with settings files named relative to `config_dir` and the others by `file_name`.
pub fn changelog(e: &Edits, config_dir: &str, file_name: impl Fn(&str) -> Option<&'static str>) -> String {
    let mut lines = Vec::new();
    if let Some(env) = &e.environment {
        lines.push(format!("Moves to {}", env.to));
    }
    for m in &e.mods {
        let on = |prefix: &str| match m.enabled {
            Some(true) => format!("{prefix}turns it on"),
            Some(false) => format!("{prefix}turns it off"),
            None => String::new(),
        };
        lines.push(match (&m.from, &m.to) {
            (None, Some(v)) => format!("Adds {} {v}{}", m.name, if m.enabled == Some(false) { ", turned off" } else { "" }),
            (Some(_), None) => format!("Removes {}", m.name),
            (Some(a), Some(b)) if a != b || m.enabled.is_none() => format!("Updates {} to {b}{}", m.name, on(" and ")),
            _ => format!("Turns {} {}", m.name, if m.enabled == Some(true) { "on" } else { "off" }),
        });
    }
    if e.order {
        lines.push("Changes the load order".to_string());
    }
    for f in &e.files {
        let named = file_name(&f.path);
        let name = named.unwrap_or(f.path.strip_prefix(config_dir).unwrap_or(&f.path));
        lines.push(match f.action {
            FileEditAction::Add if named.is_some() => format!("Shares {name}"),
            FileEditAction::Change if named.is_some() => format!("Changes {name}"),
            FileEditAction::Add => format!("Adds the settings file {name}"),
            FileEditAction::Remove => format!("Stops sharing {name}"),
            FileEditAction::Change => format!("Changes settings in {name}"),
        });
    }
    lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
}
