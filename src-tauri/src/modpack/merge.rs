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
    /// The exact file installed, for sources that have files.
    pub file: Option<String>,
    pub enabled: bool,
    /// It came from a source; a modpack never changes local folders or builds.
    pub from_source: bool,
}

/// Whether two (version, file) pairs name the same download: the same file where both know
/// it, else the same version.
fn same_pin(a: (&str, Option<&str>), b: (&str, Option<&str>)) -> bool {
    match (a.1, b.1) {
        (Some(x), Some(y)) => x == y,
        _ => a.0 == b.0,
    }
}

impl LocalMod {
    fn pin(&self) -> (&str, Option<&str>) {
        (&self.version, self.file.as_deref())
    }
}

impl PackMod {
    fn pin(&self) -> (&str, Option<&str>) {
        (&self.version, self.file.as_deref())
    }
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

/// Taking the modpack's load order. Choosing against it keeps the profile's own order.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OrderChange {
    /// The subscriber reordered the same mods differently.
    pub conflict: bool,
    /// The mods that change place.
    pub moved: Vec<String>,
}

/// The game the modpack is made for differs from the profile's, as the game describes them.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EnvironmentChange {
    pub from: String,
    pub to: String,
    /// The profile can take the modpack's: declining holds the revision's installs and updates.
    /// Otherwise it is only a warning.
    pub choice: bool,
}

pub const ORDER: &str = "order";
pub const ENVIRONMENT: &str = "environment";

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "PackPlan")]
pub struct Plan {
    pub mods: Vec<ModChange>,
    pub files: Vec<FileChange>,
    pub order: Option<OrderChange>,
    pub environment: Option<EnvironmentChange>,
}

impl Plan {
    pub fn has_conflicts(&self) -> bool {
        self.mods.iter().any(|m| m.conflict) || self.files.iter().any(|f| f.conflict || f.settings.iter().any(|s| s.conflict)) || self.order.as_ref().is_some_and(|o| o.conflict)
    }

    /// Every choice with its default: take the modpack's change, except reinstalling what the
    /// subscriber removed.
    pub fn defaults(&self) -> HashMap<String, bool> {
        let mods = self.mods.iter().map(|m| (m.id.clone(), m.default_on));
        let files = self.files.iter().flat_map(|f| match f.action {
            FileAction::Settings => f.settings.iter().map(|s| (s.id.clone(), true)).collect::<Vec<_>>(),
            _ => vec![(f.id.clone(), true)],
        });
        let order = self.order.as_ref().map(|_| (ORDER.to_string(), true));
        let environment = self.environment.as_ref().filter(|e| e.choice).map(|_| (ENVIRONMENT.to_string(), true));
        mods.chain(files).chain(order).chain(environment).collect()
    }
}

/// Settings files' contents for the merge: the base's and remote's by sha256, and the
/// profile's own by path (only the paths the remote names; absent when the profile lacks one).
pub struct Texts<'a> {
    pub blobs: &'a HashMap<String, String>,
    pub local: &'a HashMap<String, String>,
    /// Which files merge setting by setting.
    pub dialect: &'a dyn Fn(&str) -> Option<Dialect>,
}

/// Every mod `start` needs, directly or through others, `needs` giving each mod's direct
/// dependencies (lowercase names).
pub(super) fn closure(start: impl IntoIterator<Item = String>, needs: &HashMap<String, Vec<String>>) -> HashSet<String> {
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
            enabled: enabled.filter(|e| *e || !is_loader(&rm.id)),
            conflict,
            default_on: action != ModAction::Reinstall,
        };
        let pinned = rm.pinned();
        let differs = |a: (&str, Option<&str>), b: (&str, Option<&str>)| pinned && !same_pin(a, b);
        let align = |m: &LocalMod, first: bool| {
            let v = differs(m.pin(), rm.pin()).then_some(rm.version.as_str());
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
            (Some(bm), None) => (differs(bm.pin(), rm.pin()) || bm.enabled != rm.enabled).then(|| change(ModAction::Reinstall, None, Some(&rm.version), Some(rm.enabled), false)),
            (None, Some(m)) => align(m, !mirror),
            (Some(_), Some(m)) if mirror => align(m, false),
            (Some(bm), Some(m)) => {
                let (bp, rp, lp) = (bm.pin(), rm.pin(), m.pin());
                let v = (differs(rp, bp) && differs(lp, rp)).then_some(rm.version.as_str());
                let conflict = v.is_some() && differs(lp, bp);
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
        let dialect = (texts.dialect)(path);
        let file = |action, settings, conflict| FileChange { id: format!("file:{path}"), path: path.to_string(), action, settings, conflict };
        let lt = texts.local.get(path);
        let bt = bf.get(path).and_then(|f| texts.blobs.get(&f.sha256));
        let c = match (lt, bt) {
            (None, _) => Some(file(FileAction::Create, vec![], false)),
            (Some(lt), _) if mirror => (!same_file(dialect, path, lt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            _ if bf.get(path).is_some_and(|f| f.sha256 == rf.sha256) => None,
            (Some(lt), bt) if let Some(d) = dialect => {
                let s = merge_settings(d, path, bt.map(String::as_str), rt, lt);
                (!s.is_empty()).then(|| file(FileAction::Settings, s, false))
            }
            (Some(lt), None) => (!same_file(dialect, path, lt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            (Some(lt), Some(bt)) if same_file(dialect, path, lt, bt) => (!same_file(dialect, path, bt, rt)).then(|| file(FileAction::Replace, vec![], false)),
            (Some(lt), Some(_)) => (!same_file(dialect, path, lt, rt)).then(|| file(FileAction::Replace, vec![], true)),
        };
        out.files.extend(c);
    }
    out
}

/// Whose load order wins, by the relative order of the mods all three lists have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderSide {
    Remote,
    Local,
    /// Both reordered those mods, differently.
    Conflict,
}

pub fn order_side(base: &[String], remote: &[String], local: &[String]) -> OrderSide {
    let all: HashSet<&String> = base.iter().filter(|k| remote.contains(k) && local.contains(k)).collect();
    let shared = |l: &[String]| l.iter().filter(|k| all.contains(k)).cloned().collect::<Vec<_>>();
    let (b, r, l) = (shared(base), shared(remote), shared(local));
    if l == b || l == r {
        OrderSide::Remote
    } else if r == b {
        OrderSide::Local
    } else {
        OrderSide::Conflict
    }
}

/// The profile's load order after a merge: the `present` keys in the order of `remote` (when
/// `take_remote`) or `local`, the others placed after their nearest preceding neighbour in their
/// own list, but never ahead of a key `lead` names (RimWorld's Core and expansions).
pub fn arrange(remote: &[String], local: &[String], take_remote: bool, present: &HashSet<String>, lead: impl Fn(&str) -> bool) -> Vec<String> {
    let (first, second) = if take_remote { (remote, local) } else { (local, remote) };
    let mut out: Vec<String> = Vec::new();
    for k in first.iter().filter(|k| present.contains(*k)) {
        if !out.contains(k) {
            out.push(k.clone());
        }
    }
    for (i, k) in second.iter().enumerate() {
        if !present.contains(k) || out.contains(k) {
            continue;
        }
        let after_leads = out.iter().rposition(|o| lead(o)).map_or(0, |p| p + 1);
        let at = second[..i].iter().rev().find_map(|n| out.iter().position(|o| o == n)).map_or(after_leads, |p| (p + 1).max(after_leads));
        out.insert(at, k.clone());
    }
    out
}

/// The keys of `b` that are not in the longest common subsequence of `a` and `b`: the mods
/// that change place going from order `a` to order `b`.
fn moved(a: &[String], b: &[String]) -> HashSet<String> {
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut kept) = (0, 0, HashSet::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            kept.insert(&b[j]);
            (i, j) = (i + 1, j + 1);
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    b.iter().filter(|k| !kept.contains(k)).cloned().collect()
}

/// The keys in the load order once `changes` are taken: `on` (the mods that are on, in order)
/// less those the changes remove or turn off, plus those they turn on.
fn after_changes(on: &[String], changes: &[ModChange]) -> HashSet<String> {
    let off: HashSet<&String> = changes.iter().filter(|c| c.action == ModAction::Remove || c.enabled == Some(false)).map(|c| &c.key).collect();
    on.iter().filter(|k| !off.contains(k)).cloned().chain(changes.iter().filter(|c| c.action != ModAction::Remove && c.enabled == Some(true)).map(|c| c.key.clone())).collect()
}

/// The load-order entry of a plan for an ordered modpack, assuming every change is taken:
/// offered when taking the modpack's order would place mods differently from keeping the
/// profile's own. `local` is the profile's mods in load order; one that is off has no place.
pub fn plan_order(base: &Definition, remote: &Definition, local: &[LocalMod], changes: &[ModChange], mirror: bool, lead: impl Fn(&str) -> bool) -> Option<OrderChange> {
    if !remote.ordered {
        return None;
    }
    let keys = |d: &Definition| d.mods.iter().map(PackMod::key).collect::<Vec<_>>();
    let (b, r) = (keys(base), keys(remote));
    let l: Vec<String> = local.iter().filter(|m| m.enabled).map(|m| m.key.clone()).collect();
    let side = if mirror { OrderSide::Remote } else { order_side(&b, &r, &l) };
    if side == OrderSide::Local {
        return None;
    }
    let present = after_changes(&l, changes);
    let keep = arrange(&r, &l, false, &present, &lead);
    let take = arrange(&r, &l, true, &present, &lead);
    if keep == take {
        return None;
    }
    let names: HashMap<String, &str> = remote.mods.iter().map(|m| (m.key(), m.label())).chain(local.iter().map(|m| (m.key.clone(), m.label.as_str()))).collect();
    let moved = moved(&keep, &take);
    let moved = take.iter().filter(|k| moved.contains(*k)).map(|k| names.get(k).map_or(k.clone(), |n| n.to_string())).collect();
    Some(OrderChange { conflict: side == OrderSide::Conflict, moved })
}

/// The settings of a `.cfg` or `.ini` to change, key by key: what the modpack changed since
/// `base` unless the subscriber changed it too (then a conflict). Without a base (the profile had
/// the file before the modpack named it), every setting the modpack sets differently.
pub fn merge_settings(d: Dialect, path: &str, base: Option<&str>, remote: &str, local: &str) -> Vec<SettingChange> {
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
pub fn same_file(dialect: Option<Dialect>, path: &str, a: &str, b: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if let Some(d) = dialect {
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
/// change failed (or is still waiting for a download), which keep their old state and place so
/// the next check offers them again. A declined environment change (`held_environment`) is
/// offered again too.
pub fn next_base(base: &Definition, remote: &Definition, failed_mods: &HashSet<String>, failed_files: &HashSet<String>, held_environment: bool) -> Definition {
    let mut out = remote.clone();
    if held_environment {
        out.environment = base.environment.clone();
    }
    out.mods.retain(|m| !failed_mods.contains(&m.key()));
    for (i, m) in base.mods.iter().enumerate().filter(|(_, m)| failed_mods.contains(&m.key())) {
        let at = base.mods[..i].iter().rev().find_map(|n| out.mods.iter().position(|o| o.key() == n.key())).map_or(0, |p| p + 1);
        out.mods.insert(at, m.clone());
    }
    out.config.retain(|f| !failed_files.contains(&f.path));
    out.config.extend(base.config.iter().filter(|f| failed_files.contains(&f.path)).cloned());
    for s in &base.sources {
        if !out.sources.iter().any(|o| o.id == s.id) && out.mods.iter().any(|m| m.source == s.id) {
            out.sources.push(s.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(l: &str) -> Vec<String> {
        l.split_whitespace().map(str::to_string).collect()
    }

    fn pack(l: &str) -> Definition {
        let mods = keys(l).into_iter().map(|k| PackMod { source: "thunderstore".into(), id: k, version: "1".into(), enabled: true, ..Default::default() }).collect();
        Definition { ordered: true, mods, ..Default::default() }
    }

    /// The profile's mods in load order; a key ending in `-` is installed but off.
    fn have(l: &str) -> Vec<LocalMod> {
        l.split_whitespace().map(|k| (k.trim_end_matches('-').to_string(), !k.ends_with('-'))).map(|(k, enabled)| LocalMod { name: k.clone(), label: k.to_uppercase(), key: k, version: "1".into(), file: None, enabled, from_source: true }).collect()
    }

    fn change(key: &str, action: ModAction) -> ModChange {
        let enabled = matches!(action, ModAction::Install | ModAction::Reinstall).then_some(true);
        ModChange { id: format!("mod:{key}"), key: key.into(), name: key.into(), action, local: None, version: None, enabled, conflict: false, default_on: true }
    }

    /// (base, remote, local, changes, mirror) -> the order entry and the order the profile ends up with when it takes it.
    fn order(base: &str, remote: &str, local: &str, changes: &[ModChange], mirror: bool) -> (Option<OrderChange>, Vec<String>) {
        let (b, r, l) = (pack(base), pack(remote), have(local));
        let entry = plan_order(&b, &r, &l, changes, mirror, |k| k == "core" || k == "dlc");
        let on: Vec<String> = l.iter().filter(|m| m.enabled).map(|m| m.key.clone()).collect();
        let present = after_changes(&on, changes);
        let take = entry.is_some() || mirror;
        (entry, arrange(&keys(remote), &on, take, &present, |k| k == "core" || k == "dlc"))
    }

    fn enable(key: &str) -> ModChange {
        ModChange { enabled: Some(true), ..change(key, ModAction::Adopt) }
    }

    fn moved(l: &str, conflict: bool) -> Option<OrderChange> {
        Some(OrderChange { conflict, moved: keys(l).iter().map(|k| k.to_uppercase()).collect() })
    }

    #[test]
    fn load_orders_merge() {
        use ModAction::*;
        // (case, base, remote, local, changes, mirror, entry, final order)
        type Case = (&'static str, &'static str, &'static str, &'static str, Vec<ModChange>, bool, Option<OrderChange>, &'static str);
        let cases: Vec<Case> = vec![
            ("adds only", "a b", "a b c", "a b", vec![change("c", Install)], false, None, "a b c"),
            ("first subscribe takes the pack's order", "", "b c a", "a b", vec![change("c", Install)], false, moved("a", false), "b c a"),
            ("local reorder, remote adds", "a b c", "a b c d", "c a b", vec![change("d", Install)], false, None, "c d a b"),
            ("remote reorder", "a b c", "c a b", "a b c", vec![], false, moved("c", false), "c a b"),
            ("both reordered alike", "a b c", "c a b", "c a b", vec![], false, None, "c a b"),
            ("both reordered differently", "a b c", "c a b", "b a c", vec![], false, moved("a b", true), "c a b"),
            ("own mods stay by their neighbours", "a b c", "c a", "a x b y c", vec![change("b", Remove)], false, moved("c", false), "c a x y"),
            ("own mod first stays behind core", "core a b", "core b a", "x core a b", vec![], false, moved("x a", false), "core x b a"),
            ("own mods stay behind the game's content", "core a", "core dlc a", "core x a", vec![change("dlc", Install)], false, None, "core dlc x a"),
            ("even below a mod above core", "h core a", "h core dlc a", "h core x a", vec![change("dlc", Install)], false, None, "h core dlc x a"),
            ("mirror takes the pack's order", "a b c", "c a b", "b a c", vec![], true, moved("a b", false), "c a b"),
            ("a mod that is off has no place", "a b c", "c a b", "a c b-", vec![], false, moved("a", false), "c a"),
            ("a mod turned on takes the pack's place", "a b c", "c a b", "a c b-", vec![enable("b")], false, moved("c", false), "c a b"),
        ];
        for (name, base, remote, local, changes, mirror, entry, end) in cases {
            assert_eq!(order(base, remote, local, &changes, mirror), (entry, keys(end)), "{name}");
        }
    }

    #[test]
    fn declined_and_failed_installs_are_left_out_of_the_order() {
        let present: HashSet<String> = keys("a c x").into_iter().collect();
        assert_eq!(arrange(&keys("a b c"), &keys("a x c"), true, &present, |_| false), keys("a x c"));
        assert_eq!(arrange(&keys("c b a"), &keys("a x c"), true, &present, |_| false), keys("c a x"));
    }

    #[test]
    fn an_order_change_is_not_offered_again() {
        // Taken: the profile now has the pack's order.
        assert_eq!(order("c a b", "c a b", "c a b", &[], false).0, None);
        // Declined: the base moved on, so only the subscriber's own order differs.
        assert_eq!(order("c a b", "c a b", "a b c", &[], false).0, None);
    }

    #[test]
    fn versions_compare_by_file_and_workshop_items_by_nothing() {
        let entry = |source: &str, version: &str, file: Option<&str>| PackMod { source: source.into(), id: "7".into(), version: version.into(), file: file.map(str::to_string), enabled: true, ..Default::default() };
        let local = |key: &str, version: &str, file: Option<&str>| LocalMod { key: key.into(), name: String::new(), label: String::new(), version: version.into(), file: file.map(str::to_string), enabled: true, from_source: true };
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty, dialect: &Dialect::of };
        let run = |b: PackMod, r: PackMod, l: LocalMod| {
            let def = |m| Definition { mods: vec![m], ..Default::default() };
            plan(&def(b), &def(r), &[l], &HashMap::new(), &texts, false, |_| false).mods.into_iter().map(|c| (c.action, c.version)).collect::<Vec<_>>()
        };
        let cf = run(entry("curseforge", "1.0", Some("10")), entry("curseforge", "1.0", Some("11")), local("curseforge:7", "1.0", Some("10")));
        assert_eq!(cf, [(ModAction::Update, Some("1.0".to_string()))]);
        let ws = run(entry("workshop", "100", None), entry("workshop", "200", None), local("workshop:7", "300", None));
        assert_eq!(ws, []);
    }

    #[test]
    fn workshop_updates_are_no_reason_to_publish() {
        let m = |version: &str| PackMod { source: "workshop".into(), id: "7".into(), version: version.into(), enabled: true, ..Default::default() };
        let base = Definition { mods: vec![m("100")], ..Default::default() };
        let snap = crate::modpack::Snapshot { definition: Definition { mods: vec![m("300")], ..Default::default() }, blobs: HashMap::new(), unshareable: vec![], too_big: vec![] };
        let (d, edits) = crate::modpack::to_publish(&base, &snap, |_| None, Dialect::of);
        assert!(edits.is_empty());
        assert_eq!(d.mods[0].version, "100");
    }

    #[test]
    fn failed_entries_keep_their_place_and_a_held_environment_stays() {
        let mut base = pack("a b c");
        base.environment.insert("minecraft".into(), "1.21.1".into());
        let mut remote = pack("c a d");
        remote.environment.insert("minecraft".into(), "1.21.4".into());
        let failed: HashSet<String> = ["b".to_string(), "d".to_string()].into();
        let next = next_base(&base, &remote, &failed, &HashSet::new(), true);
        assert_eq!(next.mods.iter().map(PackMod::key).collect::<Vec<_>>(), ["c", "a", "b"]);
        assert_eq!(next.environment["minecraft"], "1.21.1");
        assert!(next.ordered);
    }
}
