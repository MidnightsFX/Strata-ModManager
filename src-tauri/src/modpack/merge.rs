//! Bringing a subscriber's profile from the revision applied before to a new one.

use super::{ConfigRef, Definition, PackMod};
use crate::formats::ini::{self, Dialect};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// A mod the profile has, as the merge sees it.
pub struct LocalMod {
    /// The same as the [`PackMod::key`] of the mod's entry.
    pub key: String,
    pub name: String,
    pub label: String,
    pub version: String,
    pub enabled: bool,
    /// It came from a source; a modpack never changes local folders or builds.
    pub from_source: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ModAction {
    Install,
    /// The subscriber had the mod already and the modpack now names it.
    Adopt,
    Update,
    /// The subscriber removed it and the modpack changed it since.
    Reinstall,
    Remove,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModChange {
    /// What the subscriber's choice refers to.
    pub id: String,
    pub key: String,
    pub name: String,
    pub action: ModAction,
    /// The version installed now.
    pub local: Option<String>,
    /// The version to install.
    pub version: Option<String>,
    /// On or off afterwards, when that changes (or for a new mod, always).
    pub enabled: Option<bool>,
    /// The subscriber and the modpack both changed it; taking the pack's is the default.
    pub conflict: bool,
    pub default_on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FileAction {
    /// The profile does not have it yet.
    Create,
    /// Some settings change; the rest of the file stays.
    Settings,
    /// The whole file is replaced.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingChange {
    pub id: String,
    pub section: String,
    pub key: String,
    pub local: Option<String>,
    pub value: String,
    pub conflict: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileChange {
    /// The choice for Create and Replace; Settings are chosen one by one.
    pub id: String,
    pub path: String,
    pub action: FileAction,
    pub settings: Vec<SettingChange>,
    pub conflict: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "PackPlan")]
pub struct Plan {
    pub mods: Vec<ModChange>,
    pub files: Vec<FileChange>,
}

impl Plan {
    pub fn has_conflicts(&self) -> bool {
        self.mods.iter().any(|m| m.conflict) || self.files.iter().any(|f| f.conflict || f.settings.iter().any(|s| s.conflict))
    }

    /// Every choice with its default: take the modpack's change, except reinstalling what the
    /// subscriber removed.
    pub fn defaults(&self) -> HashMap<String, bool> {
        let mods = self.mods.iter().map(|m| (m.id.clone(), m.default_on));
        let files = self.files.iter().flat_map(|f| match f.action {
            FileAction::Settings => f.settings.iter().map(|s| (s.id.clone(), true)).collect::<Vec<_>>(),
            _ => vec![(f.id.clone(), true)],
        });
        mods.chain(files).collect()
    }
}

/// Settings files' contents for the merge: the base's and remote's by sha256, and the
/// profile's own by path (only the paths the remote names; absent when the profile lacks one).
pub struct Texts<'a> {
    pub blobs: &'a HashMap<String, String>,
    pub local: &'a HashMap<String, String>,
}

/// Every mod `start` needs, directly or through others, `needs` giving each mod's direct
/// dependencies (lowercase names).
fn closure(start: impl IntoIterator<Item = String>, needs: &HashMap<String, Vec<String>>) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = start.into_iter().collect();
    while let Some(k) = stack.pop() {
        if seen.insert(k.clone()) {
            stack.extend(needs.get(&k).into_iter().flatten().cloned());
        }
    }
    seen
}

/// What bringing the profile from `base` to `remote` changes. Without `mirror` the
/// subscriber's own changes since `base` are kept: their own mods, mods they removed or
/// switched, and settings they edited. With it the profile is made to match `remote`. Neither
/// touches the mod loader's presence, local or linked mods, or mods still needed by others.
pub fn plan(base: &Definition, remote: &Definition, local: &[LocalMod], needs: &HashMap<String, Vec<String>>, texts: &Texts, mirror: bool, is_loader: impl Fn(&str) -> bool) -> Plan {
    let b: HashMap<String, &PackMod> = base.mods.iter().map(|m| (m.key(), m)).collect();
    let r: HashMap<String, &PackMod> = remote.mods.iter().map(|m| (m.key(), m)).collect();
    let l: HashMap<String, &LocalMod> = local.iter().map(|m| (m.key.clone(), m)).collect();
    let stays = r.keys().cloned().chain(local.iter().filter(|m| !m.from_source || (!mirror && !b.contains_key(&m.key))).map(|m| m.key.clone()));
    let needed = closure(stays, needs);

    let mut out = Plan::default();
    for rm in &remote.mods {
        let key = rm.key();
        let change = |action, local: Option<&LocalMod>, version: Option<&str>, enabled: Option<bool>, conflict| ModChange {
            id: format!("mod:{key}"),
            key: key.clone(),
            name: rm.label().to_string(),
            action,
            local: local.map(|m| m.version.clone()),
            version: version.map(str::to_string),
            enabled: enabled.filter(|e| *e || !is_loader(&rm.name)),
            conflict,
            default_on: action != ModAction::Reinstall,
        };
        let align = |m: &LocalMod, first: bool| {
            let v = (m.version != rm.version).then_some(rm.version.as_str());
            let e = (m.enabled != rm.enabled).then_some(rm.enabled);
            let action = match v {
                _ if first => ModAction::Adopt,
                Some(_) => ModAction::Update,
                None => ModAction::Toggle,
            };
            (v.is_some() || e.is_some()).then(|| change(action, Some(m), v, e, false))
        };
        let c = match (b.get(&key), l.get(&key)) {
            (_, Some(m)) if !m.from_source => None,
            (None, None) => Some(change(ModAction::Install, None, Some(&rm.version), Some(rm.enabled), false)),
            (Some(_), None) if mirror => Some(change(ModAction::Install, None, Some(&rm.version), Some(rm.enabled), false)),
            (Some(bm), None) => (bm.version != rm.version || bm.enabled != rm.enabled).then(|| change(ModAction::Reinstall, None, Some(&rm.version), Some(rm.enabled), false)),
            (None, Some(m)) => align(m, !mirror),
            (Some(_), Some(m)) if mirror => align(m, false),
            (Some(bm), Some(m)) => {
                let (bv, rv, lv) = (&bm.version, &rm.version, &m.version);
                let v = (rv != bv && lv != rv).then_some(rv.as_str());
                let conflict = v.is_some() && lv != bv;
                let e = (rm.enabled != bm.enabled && m.enabled != rm.enabled).then_some(rm.enabled);
                let action = if v.is_some() { ModAction::Update } else { ModAction::Toggle };
                (v.is_some() || e.is_some()).then(|| change(action, Some(m), v, e, conflict))
            }
        };
        if let Some(c) = c.filter(|c| c.version.is_some() || c.enabled.is_some()) {
            out.mods.push(c);
        }
    }
    for m in local.iter().filter(|m| m.from_source && !is_loader(&m.name)) {
        let key = m.key.clone();
        if r.contains_key(&key) || needed.contains(&key) || !(mirror || b.contains_key(&key)) {
            continue;
        }
        out.mods.push(ModChange {
            id: format!("mod:{key}"),
            name: m.label.clone(),
            key,
            action: ModAction::Remove,
            local: Some(m.version.clone()),
            version: None,
            enabled: None,
            conflict: false,
            default_on: true,
        });
    }

    let bf: HashMap<&str, &ConfigRef> = base.config.iter().map(|f| (f.path.as_str(), f)).collect();
    for rf in &remote.config {
        let Some(rt) = texts.blobs.get(&rf.sha256) else { continue };
        let path = rf.path.as_str();
        let file = |action, settings, conflict| FileChange { id: format!("file:{path}"), path: path.to_string(), action, settings, conflict };
        let lt = texts.local.get(path);
        let bt = bf.get(path).and_then(|f| texts.blobs.get(&f.sha256));
        let c = match (lt, bt) {
            (None, _) => Some(file(FileAction::Create, vec![], false)),
            (Some(lt), _) if mirror => (!same_file(path, lt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            _ if bf.get(path).is_some_and(|f| f.sha256 == rf.sha256) => None,
            (Some(lt), bt) if Dialect::of(path).is_some() => {
                let s = merge_settings(path, bt.map(String::as_str), rt, lt);
                (!s.is_empty()).then(|| file(FileAction::Settings, s, false))
            }
            (Some(lt), None) => (!same_file(path, lt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            (Some(lt), Some(bt)) if same_file(path, lt, bt) => (!same_file(path, bt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            (Some(lt), Some(_)) => (!same_file(path, lt, rt)).then(|| file(FileAction::Replace, vec![], true)),
        };
        out.files.extend(c);
    }
    out
}

/// The settings of a `.cfg` or `.ini` to change, key by key: what the modpack changed since
/// `base` unless the subscriber changed it too (then a conflict). Without a base (the profile had
/// the file before the modpack named it), every setting the modpack sets differently.
pub fn merge_settings(path: &str, base: Option<&str>, remote: &str, local: &str) -> Vec<SettingChange> {
    let Some(d) = Dialect::of(path) else { return vec![] };
    let b = base.map(|t| ini::entries(d, t));
    let l = ini::entries(d, local);
    let mut out = Vec::new();
    for s in ini::parse(d, remote) {
        for e in s.entries {
            let id = (s.name.clone(), e.key.clone());
            let bv = b.as_ref().map(|b| b.get(&id).map(|x| x.value.as_str()));
            let le = l.get(&id);
            let lv = le.map(|x| x.value.as_str());
            let r = e.value.as_str();
            let at_default = || le.is_some_and(|x| x.default.as_deref().is_some_and(|d| same_value(d, &x.value)));
            let (change, conflict) = match bv {
                None => (lv.is_none_or(|lv| !same_value(lv, r)), false),
                Some(Some(bv)) if same_value(bv, r) => (false, false),
                Some(bv) => match lv {
                    None => (true, false),
                    Some(lv) if bv.is_some_and(|bv| same_value(lv, bv)) => (true, false),
                    Some(_) if bv.is_none() && at_default() => (true, false),
                    Some(lv) if same_value(lv, r) => (false, false),
                    Some(_) => (true, true),
                },
            };
            if change {
                out.push(SettingChange { id: format!("set:{path}|{}|{}", s.name, e.key), section: s.name.clone(), key: e.key, local: lv.map(str::to_string), value: e.value, conflict });
            }
        }
    }
    out
}

/// Whether two values of a setting mean the same: numbers by value, true/false in any case,
/// lists whatever the spacing after their commas.
pub fn same_value(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    if a == b {
        return true;
    }
    if let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>()) {
        return x == y;
    }
    if a.eq_ignore_ascii_case(b) && ["true", "false"].contains(&a.to_ascii_lowercase().as_str()) {
        return true;
    }
    fn list(s: &str) -> Vec<&str> {
        s.split(',').map(str::trim).collect()
    }
    a.contains(',') && list(a) == list(b)
}

/// Whether two copies of a settings file hold the same settings, ignoring what the game or
/// an editor changes without changing a setting: line endings, a BOM, section order and
/// comments in `.cfg` and `.ini` files, and formatting in JSON and YAML.
pub fn same_file(path: &str, a: &str, b: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if let Some(d) = Dialect::of(path) {
        let (x, y) = (ini::entries(d, a), ini::entries(d, b));
        return x.len() == y.len() && x.iter().all(|(k, e)| y.get(k).is_some_and(|f| same_value(&e.value, &f.value)));
    }
    let strip = |s: &str| s.trim_start_matches('\u{feff}').to_string();
    if lower.ends_with(".json") {
        if let (Ok(x), Ok(y)) = (serde_json::from_str::<serde_json::Value>(&strip(a)), serde_json::from_str::<serde_json::Value>(&strip(b))) {
            return x == y;
        }
    }
    if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        if let (Ok(x), Ok(y)) = (serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&strip(a)), serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&strip(b))) {
            return x == y;
        }
    }
    let norm = |s: &str| strip(s).replace("\r\n", "\n").trim_end().to_string();
    norm(a) == norm(b)
}

/// The definition to merge against next time: the remote one, except for the entries whose
/// change failed (or is still waiting for a Nexus download), which keep their old state so
/// the next check offers them again.
pub fn next_base(base: &Definition, remote: &Definition, failed_mods: &HashSet<String>, failed_files: &HashSet<String>) -> Definition {
    let mut out = remote.clone();
    out.mods.retain(|m| !failed_mods.contains(&m.key()));
    out.mods.extend(base.mods.iter().filter(|m| failed_mods.contains(&m.key())).cloned());
    out.config.retain(|f| !failed_files.contains(&f.path));
    out.config.extend(base.config.iter().filter(|f| failed_files.contains(&f.path)).cloned());
    for s in &base.sources {
        if !out.sources.iter().any(|o| o.id == s.id) && out.mods.iter().any(|m| m.source == s.id) {
            out.sources.push(s.clone());
        }
    }
    out
}
