//! Modpacks: a shared definition of a profile (its mods at exact versions, where each comes
//! from, and its settings files), and the 3-way merge that brings a subscriber's profile to a
//! new revision while keeping what the subscriber changed since the revision applied before.

use super::cfg;
use super::files::{rel, walk};
use super::install::{is_loader, route, Dest};
use super::profile::InstalledMod;
use crate::sources::index::{split_dependency, version_key};
use crate::sources::modhost::PackRef;
use crate::sources::{SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const FORMAT: u32 = 1;
pub const NEXUS: &str = "nexus";
pub const CONFIG_DIR: &str = "BepInEx/config/";
/// The settings files the config editor lists and a modpack can carry.
pub const CONFIG_EXTENSIONS: [&str; 6] = ["cfg", "yml", "yaml", "json", "txt", "ini"];
const MAX_FILE: u64 = 8 << 20;

/// The format Strata Mod Host stores; documented in its `docs/api.md`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub format: u32,
    pub community: String,
    #[serde(default)]
    pub sources: Vec<PackSource>,
    #[serde(default)]
    pub mods: Vec<ModRef>,
    #[serde(default)]
    pub config: Vec<ConfigRef>,
}

/// A source other than Thunderstore, Hexium and Nexus. Its id only names it inside the
/// definition; subscribers find their own copy of the source by `listing_url`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackSource {
    pub id: String,
    pub name: String,
    pub listing_url: String,
    pub api_base: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModRef {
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

impl ModRef {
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
    /// Relative to the profile, under `BepInEx/config/`.
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

pub fn local_key(m: &InstalledMod) -> String {
    match &m.nexus {
        Some(n) => format!("nexus:{}", n.mod_id),
        None => m.full_name.to_lowercase(),
    }
}

/// Mods a modpack can name: ones that came from a source, not local folders or builds.
pub fn from_source(m: &InstalledMod) -> bool {
    m.linked_path.is_none() && m.source != "local"
}

pub fn is_config_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(CONFIG_DIR) else { return false };
    let ext_ok = rest.rsplit_once('.').is_some_and(|(_, e)| CONFIG_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)));
    ext_ok && !rest.contains('\\') && rest.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

fn is_cfg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".cfg")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Refuses definitions this version cannot apply safely.
pub fn check(d: &Definition, community: &str) -> Res<()> {
    if d.format != FORMAT {
        return Err(format!("This modpack uses format {}; update Strata to follow it.", d.format));
    }
    if d.community != community {
        return Err(format!("This modpack is for {}, not {community}.", d.community));
    }
    for m in &d.mods {
        let known = [THUNDERSTORE, HEXIUM, NEXUS].contains(&m.source.as_str()) || d.sources.iter().any(|s| s.id == m.source);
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
    if [THUNDERSTORE, HEXIUM, NEXUS].contains(&id) {
        return Some(id.to_string());
    }
    let wanted = d.sources.iter().find(|s| s.id == id)?;
    let norm = |u: &str| u.trim_end_matches('/').to_ascii_lowercase();
    sources.iter().find(|s| norm(&s.listing_url) == norm(&wanted.listing_url)).map(|s| s.id.clone())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingRef {
    pub path: String,
    pub section: String,
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileAction {
    /// The profile does not have it yet.
    Create,
    /// Some settings change; the rest of the file stays.
    Settings,
    /// The whole file is replaced.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingChange {
    pub id: String,
    pub section: String,
    pub key: String,
    pub local: Option<String>,
    pub value: String,
    pub conflict: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    /// The choice for Create and Replace; Settings are chosen one by one.
    pub id: String,
    pub path: String,
    pub action: FileAction,
    pub settings: Vec<SettingChange>,
    pub conflict: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub mods: Vec<ModChange>,
    pub files: Vec<FileChange>,
}

impl Plan {
    /// Old BepInExPacks stop starting the game after a game update, while new ones still run old
    /// plugins, so a modpack never puts a loader older than `newest` in place.
    pub fn keep_loader_current(&mut self, newest: &str) {
        let floor = version_key(newest);
        self.mods.retain_mut(|c| match &c.version {
            Some(v) if is_loader(&c.key) && version_key(v) < floor => {
                let current = c.local.as_deref().is_some_and(|l| version_key(l) >= floor);
                c.version = (!current).then(|| newest.to_string());
                c.version.is_some() || c.enabled.is_some()
            }
            _ => true,
        });
    }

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
pub fn plan(base: &Definition, remote: &Definition, local: &[InstalledMod], needs: &HashMap<String, Vec<String>>, texts: &Texts, mirror: bool) -> Plan {
    let b: HashMap<String, &ModRef> = base.mods.iter().map(|m| (m.key(), m)).collect();
    let r: HashMap<String, &ModRef> = remote.mods.iter().map(|m| (m.key(), m)).collect();
    let l: HashMap<String, &InstalledMod> = local.iter().map(|m| (local_key(m), m)).collect();
    let stays = r.keys().cloned().chain(local.iter().filter(|m| !from_source(m) || (!mirror && !b.contains_key(&local_key(m)))).map(local_key));
    let needed = closure(stays, needs);

    let mut out = Plan::default();
    for rm in &remote.mods {
        let key = rm.key();
        let change = |action, local: Option<&InstalledMod>, version: Option<&str>, enabled: Option<bool>, conflict| ModChange {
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
        let align = |m: &InstalledMod, first: bool| {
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
            (_, Some(m)) if !from_source(m) => None,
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
    for m in local.iter().filter(|m| from_source(m) && !is_loader(&m.full_name)) {
        let key = local_key(m);
        if r.contains_key(&key) || needed.contains(&key) || !(mirror || b.contains_key(&key)) {
            continue;
        }
        out.mods.push(ModChange {
            id: format!("mod:{key}"),
            name: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()),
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
            (Some(lt), bt) if is_cfg(path) => {
                let s = merge_cfg(path, bt.map(String::as_str), rt, lt);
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

/// The settings of a `.cfg` to change, key by key: what the modpack changed since `base`
/// unless the subscriber changed it too (then a conflict). Without a base (the profile had the
/// file before the modpack named it), every setting the modpack sets differently.
pub fn merge_cfg(path: &str, base: Option<&str>, remote: &str, local: &str) -> Vec<SettingChange> {
    let b = base.map(cfg::entries);
    let l = cfg::entries(local);
    let mut out = Vec::new();
    for s in cfg::parse(remote) {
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
/// comments in `.cfg` files, and formatting in JSON and YAML.
pub fn same_file(path: &str, a: &str, b: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".cfg") {
        let (x, y) = (cfg::entries(a), cfg::entries(b));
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

/// What an author's profile holds now, to publish.
pub struct Snapshot {
    pub definition: Definition,
    /// The settings files' contents by SHA-256.
    pub blobs: HashMap<String, Vec<u8>>,
    /// Mods a modpack cannot name: local folders and builds, and mods from sources this app no longer has.
    pub unshareable: Vec<String>,
    pub too_big: Vec<String>,
}

/// Why a mod cannot be in a modpack, if it cannot.
pub fn unshareable(m: &InstalledMod, sources: &[SourceConfig]) -> Option<&'static str> {
    if m.linked_path.is_some() {
        Some("It is kept in step with a folder on this computer.")
    } else if m.source == "local" {
        Some("It was installed from a file, so others could not download it.")
    } else if m.source == NEXUS && m.nexus.is_none() {
        Some("Strata does not know its Nexus Mods file.")
    } else if ![THUNDERSTORE, HEXIUM, NEXUS].contains(&m.source.as_str()) && !sources.iter().any(|s| s.id == m.source) {
        Some("Its mod source is no longer one of yours.")
    } else {
        None
    }
}

/// The profile's mods from sources and its settings files, less the mods, files and settings the author left out.
pub fn snapshot(dir: &Path, community: &str, mods: &[InstalledMod], sources: &[SourceConfig], exclude_mods: &[String], exclude_files: &[String], exclude_settings: &[SettingRef]) -> Res<Snapshot> {
    let mut d = Definition { format: FORMAT, community: community.to_string(), ..Default::default() };
    let mut unshareable = Vec::new();
    for m in mods {
        if exclude_mods.contains(&local_key(m)) {
            continue;
        }
        if self::unshareable(m, sources).is_some() {
            unshareable.push(m.display_name.clone().unwrap_or_else(|| m.full_name.clone()));
            continue;
        }
        let builtin = [THUNDERSTORE, HEXIUM, NEXUS].contains(&m.source.as_str());
        if let Some(s) = sources.iter().find(|s| !builtin && s.id == m.source && !d.sources.iter().any(|x| x.id == s.id)) {
            d.sources.push(PackSource { id: s.id.clone(), name: s.name.clone(), listing_url: s.listing_url.clone(), api_base: s.api_base.clone() });
        }
        let nexus = m.nexus.as_ref();
        d.mods.push(ModRef {
            source: m.source.clone(),
            name: m.full_name.clone(),
            version: m.version.clone(),
            enabled: m.enabled,
            display_name: m.display_name.clone(),
            mod_id: nexus.map(|n| n.mod_id),
            file_id: nexus.map(|n| n.file_id),
        });
    }
    d.mods.sort_by_key(ModRef::key);
    d.sources.sort_by(|a, b| a.id.cmp(&b.id));
    let (mut blobs, mut too_big) = (HashMap::new(), Vec::new());
    for f in walk(&dir.join(CONFIG_DIR)) {
        let path = rel(dir, &f);
        if !is_config_path(&path) || exclude_files.contains(&path) {
            continue;
        }
        if fs::metadata(&f).map_or(0, |m| m.len()) > MAX_FILE {
            too_big.push(path);
            continue;
        }
        let mut bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let keep_out: Vec<(String, String)> = exclude_settings.iter().filter(|s| s.path == path).map(|s| (s.section.clone(), s.key.clone())).collect();
        if !keep_out.is_empty() && is_cfg(&path) {
            bytes = cfg::remove(&String::from_utf8_lossy(&bytes), &keep_out).into_bytes();
        }
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.insert(sha, bytes);
    }
    d.config.sort_by(|a, b| a.path.cmp(&b.path));
    too_big.sort();
    Ok(Snapshot { definition: d, blobs, unshareable, too_big })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingEdit {
    pub section: String,
    pub key: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileEditAction {
    Add,
    Remove,
    Change,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEdit {
    pub path: String,
    pub action: FileEditAction,
    /// For .cfg files: the settings that differ.
    pub settings: Vec<SettingEdit>,
}

/// How an author's profile differs from what was published last.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Edits {
    pub mods: Vec<ModEdit>,
    pub files: Vec<FileEdit>,
}

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.mods.is_empty() && self.files.is_empty()
    }

    /// Settings files that would be shared for the first time.
    pub fn new_files(&self) -> Vec<String> {
        self.files.iter().filter(|f| f.action == FileEditAction::Add).map(|f| f.path.clone()).collect()
    }
}

/// The settings that differ between two copies of a .cfg file. A setting new in `now` that holds
/// its declared default is not a difference: BepInEx writes those when a mod adds a setting.
fn cfg_edits(before: Option<&str>, now: &str) -> Vec<SettingEdit> {
    let old = before.map(cfg::entries).unwrap_or_default();
    let new = cfg::entries(now);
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

/// The definition to publish and how it differs from the one published last (`base`, whose
/// settings files `base_text` reads by SHA-256). A settings file that differs only in what
/// BepInEx rewrites (order, comments, line endings, number formatting, new settings at their
/// default) keeps the published copy, and a new .cfg file holding only defaults stays out: the
/// game writes it for every subscriber anyway.
pub fn to_publish(base: &Definition, snap: &Snapshot, base_text: impl Fn(&str) -> Option<String>) -> (Definition, Edits) {
    let mut d = snap.definition.clone();
    let mut edits = Edits::default();
    let old: HashMap<String, &ModRef> = base.mods.iter().map(|m| (m.key(), m)).collect();
    for m in &d.mods {
        let key = m.key();
        let name = m.label().to_string();
        match old.get(&key) {
            None => edits.mods.push(ModEdit { key, name, from: None, to: Some(m.version.clone()), enabled: Some(m.enabled) }),
            Some(o) => {
                let toggled = o.enabled != m.enabled;
                if o.version != m.version || o.file_id != m.file_id || toggled {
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

    let text = |sha: &str| snap.blobs.get(sha).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    let mut config = Vec::new();
    for c in &d.config {
        let file = |action, settings| FileEdit { path: c.path.clone(), action, settings };
        match base.config.iter().find(|o| o.path == c.path) {
            Some(o) if o.sha256 == c.sha256 => config.push(c.clone()),
            Some(o) => {
                let now = text(&c.sha256);
                let (same, settings) = match base_text(&o.sha256) {
                    Some(before) if is_cfg(&c.path) => {
                        let s = cfg_edits(Some(&before), &now);
                        (s.is_empty(), s)
                    }
                    Some(before) => (same_file(&c.path, &before, &now), vec![]),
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
                let settings = if is_cfg(&c.path) { cfg_edits(None, &text(&c.sha256)) } else { vec![] };
                if is_cfg(&c.path) && settings.is_empty() {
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

pub fn changelog(e: &Edits) -> String {
    let mut lines = Vec::new();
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
    for f in &e.files {
        let name = f.path.strip_prefix(CONFIG_DIR).unwrap_or(&f.path);
        lines.push(match f.action {
            FileEditAction::Add => format!("Adds the settings file {name}"),
            FileEditAction::Remove => format!("Stops sharing {name}"),
            FileEditAction::Change => format!("Changes settings in {name}"),
        });
    }
    lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
}

pub type Blobs = Vec<(String, Vec<u8>)>;

/// The definition a Thunderstore-style modpack package stands for: its dependencies at the
/// versions it names, itself, and the config files it carries (returned with their contents).
pub fn from_package(dir: &Path, community: &str, source: &SourceConfig, full_name: &str, version: &str) -> Res<(Definition, Blobs)> {
    let manifest = super::scan::read_manifest(&dir.join("manifest.json")).ok_or_else(|| format!("{full_name} has no manifest.json"))?;
    let mut d = Definition { format: FORMAT, community: community.to_string(), ..Default::default() };
    if ![THUNDERSTORE, HEXIUM].contains(&source.id.as_str()) {
        d.sources.push(PackSource { id: source.id.clone(), name: source.name.clone(), listing_url: source.listing_url.clone(), api_base: source.api_base.clone() });
    }
    let mut seen = HashSet::new();
    let deps = manifest.dependencies.iter().filter_map(|dep| split_dependency(dep));
    for (name, v) in deps.chain([(full_name, version)]) {
        if seen.insert(name.to_lowercase()) {
            d.mods.push(ModRef { source: source.id.clone(), name: name.to_string(), version: v.to_string(), enabled: true, display_name: None, mod_id: None, file_id: None });
        }
    }
    let mut blobs = Vec::new();
    for f in walk(dir) {
        let Dest::Config(path) = route(&rel(dir, &f), full_name) else { continue };
        if !is_config_path(&path) || fs::metadata(&f).map_or(true, |m| m.len() > MAX_FILE) {
            continue;
        }
        let bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.push((sha, bytes));
    }
    d.config.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((d, blobs))
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, version: &str, enabled: bool) -> ModRef {
        ModRef { source: THUNDERSTORE.into(), name: name.into(), version: version.into(), enabled, display_name: None, mod_id: None, file_id: None }
    }

    fn def(mods: &[ModRef]) -> Definition {
        Definition { format: FORMAT, community: "valheim".into(), mods: mods.to_vec(), ..Default::default() }
    }

    fn have(name: &str, version: &str, enabled: bool) -> InstalledMod {
        InstalledMod { full_name: name.into(), version: version.into(), source: THUNDERSTORE.into(), enabled, ..Default::default() }
    }

    /// (key, action, version, enabled, conflict, default_on)
    type Row = (String, ModAction, Option<String>, Option<bool>, bool, bool);

    fn mod_plan(base: &[ModRef], remote: &[ModRef], local: &[InstalledMod], mirror: bool) -> Vec<Row> {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        plan(&def(base), &def(remote), local, &HashMap::new(), &texts, mirror)
            .mods
            .into_iter()
            .map(|c| (c.key, c.action, c.version, c.enabled, c.conflict, c.default_on))
            .collect()
    }

    fn row(key: &str, action: ModAction, version: Option<&str>, enabled: Option<bool>, conflict: bool) -> Row {
        (key.into(), action, version.map(str::to_string), enabled, conflict, action != ModAction::Reinstall)
    }

    #[test]
    fn mod_rules() {
        use ModAction::*;
        let a1 = r("O-A", "1.0.0", true);
        let a2 = r("O-A", "2.0.0", true);
        let a1_off = r("O-A", "1.0.0", false);
        let la = |v: &str, on: bool| have("O-A", v, on);
        type Case = (&'static str, Vec<ModRef>, Vec<ModRef>, Vec<InstalledMod>, Vec<Row>);
        // (name, base, remote, local, changes)
        let cases: Vec<Case> = vec![
            ("subscriber's own mod", vec![], vec![], vec![la("1.0.0", true)], vec![]),
            ("new in the pack", vec![], vec![a1_off.clone()], vec![], vec![row("o-a", Install, Some("1.0.0"), Some(false), false)]),
            ("first contact: the pack wins", vec![], vec![a2.clone()], vec![la("1.0.0", false)], vec![row("o-a", Adopt, Some("2.0.0"), Some(true), false)]),
            ("first contact, already equal", vec![], vec![a1.clone()], vec![la("1.0.0", true)], vec![]),
            ("dropped by the pack", vec![a1.clone()], vec![], vec![la("1.0.0", true)], vec![row("o-a", Remove, None, None, false)]),
            ("dropped, subscriber removed it too", vec![a1.clone()], vec![], vec![], vec![]),
            ("removed by the subscriber, unchanged", vec![a1.clone()], vec![a1.clone()], vec![], vec![]),
            ("removed by the subscriber, updated", vec![a1.clone()], vec![a2.clone()], vec![], vec![row("o-a", Reinstall, Some("2.0.0"), Some(true), false)]),
            ("updated by the pack", vec![a1.clone()], vec![a2.clone()], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, false)]),
            ("subscriber pinned another version", vec![a1.clone()], vec![a1.clone()], vec![la("0.9.0", true)], vec![]),
            ("both moved it to the same version", vec![a1.clone()], vec![a2.clone()], vec![la("2.0.0", true)], vec![]),
            ("both moved it apart", vec![a1.clone()], vec![a2.clone()], vec![la("0.9.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, true)]),
            ("switched off by the pack", vec![a1.clone()], vec![a1_off.clone()], vec![la("1.0.0", true)], vec![row("o-a", Toggle, None, Some(false), false)]),
            ("switched off by the subscriber", vec![a1.clone()], vec![a1.clone()], vec![la("1.0.0", false)], vec![]),
            ("updated and switched off", vec![a1.clone()], vec![r("O-A", "2.0.0", false)], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), Some(false), false)]),
        ];
        for (name, base, remote, local, want) in cases {
            assert_eq!(mod_plan(&base, &remote, &local, false), want, "{name}");
        }
    }

    #[test]
    fn local_linked_loader_and_needed_mods_are_left_alone() {
        let mut local_copy = have("O-A", "0.1.0", true);
        local_copy.source = "local".into();
        let mut linked = have("O-B", "0.1.0", true);
        linked.linked_path = Some("C:/build".into());
        let loader = have("denikson-BepInExPack_Valheim", "5.4.0", true);
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("denikson-BepInExPack_Valheim", "5.4.0", true), r("O-Lib", "1.0.0", true)];
        let remote = [r("O-A", "2.0.0", true), r("O-B", "1.0.0", false), r("denikson-BepInExPack_Valheim", "5.4.1", false)];
        let lib = have("O-Lib", "1.0.0", true);
        let mine = have("Me-Mine", "1.0.0", true);
        let needs = HashMap::from([("me-mine".to_string(), vec!["o-lib".to_string()])]);
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        let p = plan(&def(&base), &def(&remote), &[local_copy, linked, loader, lib, mine], &needs, &texts, false);
        let got: Vec<(&str, ModAction, Option<&str>, Option<bool>)> = p.mods.iter().map(|c| (c.key.as_str(), c.action, c.version.as_deref(), c.enabled)).collect();
        assert_eq!(got, [("denikson-bepinexpack_valheim", ModAction::Update, Some("5.4.1"), None)], "the loader is updated but never switched off; O-Lib is still needed");
    }

    #[test]
    fn an_old_pinned_loader_is_not_put_in_place() {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        let remote = def(&[r("denikson-BepInExPack_Valheim", "5.4.2202", true), r("O-A", "1.0.0", true)]);
        let versions = |local: &[InstalledMod]| {
            let mut p = plan(&def(&[]), &remote, local, &HashMap::new(), &texts, false);
            p.keep_loader_current("5.4.2360");
            p.mods.iter().map(|c| (c.key.clone(), c.version.clone())).collect::<Vec<_>>()
        };
        let a = ("o-a".to_string(), Some("1.0.0".to_string()));
        let loader = |v: &str| ("denikson-bepinexpack_valheim".to_string(), Some(v.to_string()));
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2360", true)]), std::slice::from_ref(&a), "the newest stays");
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2100", true)]), [loader("5.4.2360"), a.clone()], "an older one goes to the newest");
        assert_eq!(versions(&[]), [loader("5.4.2360"), a], "a new profile gets the newest");
    }

    #[test]
    fn mirror_matches_the_pack() {
        use ModAction::*;
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)];
        let remote = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)];
        let local = [have("O-A", "0.9.0", false), have("Me-Mine", "1.0.0", true)];
        let got = mod_plan(&base, &remote, &local, true);
        assert_eq!(
            got,
            [row("o-a", Update, Some("1.0.0"), Some(true), false), row("o-b", Install, Some("1.0.0"), Some(true), false), row("o-c", Install, Some("1.0.0"), Some(true), false), row("me-mine", Remove, None, None, false)]
        );
    }

    #[test]
    fn nexus_mods_are_known_by_id() {
        let mut n1 = r("Better UI", "2.0", true);
        n1.source = NEXUS.into();
        n1.mod_id = Some(189);
        n1.file_id = Some(1);
        let mut n2 = n1.clone();
        n2.name = "BetterUI_Renamed".into();
        n2.version = "2.1".into();
        let mut l = have("Better UI", "2.0", true);
        l.source = NEXUS.into();
        l.nexus = Some(super::super::profile::NexusRef { mod_id: 189, file_id: 1 });
        assert_eq!(mod_plan(&[n1], &[n2], &[l], false), [row("nexus:189", ModAction::Update, Some("2.1"), None, false)]);
    }

    const B: &str = "[General]\r\n# Setting type: Int32\r\n# Default value: 5\r\nA = 1\r\n# Default value: 5\r\nB = 1\r\n# Default value: 5\r\nC = 1\r\n# Default value: 5\r\nD = 1\r\n";

    fn settings(base: Option<&str>, remote: &str, local: &str) -> Vec<(String, Option<String>, String, bool)> {
        merge_cfg("BepInEx/config/x.cfg", base, remote, local).into_iter().map(|s| (s.key, s.local, s.value, s.conflict)).collect()
    }

    #[test]
    fn cfg_three_way() {
        // A: pack changed, subscriber not -> set. B: subscriber changed, pack not -> keep.
        // C: both changed differently -> conflict. D: both changed alike -> nothing.
        let remote = B.replace("A = 1", "A = 2").replace("C = 1", "C = 2").replace("D = 1", "D = 3.0") + "# Default value: 5\r\nE = 7\r\n";
        let local = B.replace("B = 1", "B = 9").replace("C = 1", "C = 9").replace("D = 1", "D = 3");
        let s = |k: &str, l: Option<&str>, v: &str, c: bool| (k.to_string(), l.map(str::to_string), v.to_string(), c);
        assert_eq!(settings(Some(B), &remote, &local), [s("A", Some("1"), "2", false), s("C", Some("9"), "2", true), s("E", None, "7", false)]);
        // A key new in the pack that the profile still has at its default is the pack's.
        let base_without_e = B;
        let local_e_default = format!("{B}# Default value: 5\r\nE = 5\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_default), [s("E", Some("5"), "7", false)]);
        let local_e_mine = format!("{B}# Default value: 5\r\nE = 6\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_mine), [s("E", Some("6"), "7", true)]);
        // First contact: every value the pack sets differently.
        assert_eq!(settings(None, &remote, &local), [s("A", Some("1"), "2", false), s("B", Some("9"), "1", false), s("C", Some("9"), "2", false), s("E", None, "7", false)]);
    }

    #[test]
    fn values_and_files_compare_by_meaning() {
        assert!(same_value("12.50", "12.5"));
        assert!(same_value(" True", "true"));
        assert!(same_value("Fatal,Error", "Fatal, Error"));
        assert!(!same_value("a", "b"));
        let reordered = "## Settings file was created by plugin X v1.2.4\n[B]\nb = 2\n[General]\nD = 1\nC = 1\nB = 1\nA = 1.0\n";
        let original = format!("## Settings file was created by plugin X v1.2.3\r\n{B}[B]\r\nb = 2\r\n");
        assert!(same_file("BepInEx/config/x.cfg", &original, reordered));
        assert!(!same_file("BepInEx/config/x.cfg", &original, &reordered.replace("b = 2", "b = 3")));
        assert!(same_file("BepInEx/config/x.json", "{\"a\": 1, \"b\": [1,2]}", "\u{feff}{\"b\":[1,2],\"a\":1}"));
        assert!(same_file("BepInEx/config/x.yml", "a: 1\nb: x\n", "b: x\r\na: 1"));
        assert!(same_file("BepInEx/config/x.txt", "a\r\nb\r\n", "a\nb"));
        assert!(!same_file("BepInEx/config/x.txt", "a\nb", "a\nc"));
    }

    #[test]
    fn files_are_created_merged_or_replaced() {
        let sha = |s: &str| sha256_hex(s.as_bytes());
        let cref = |p: &str, t: &str| ConfigRef { path: p.into(), sha256: sha(t), size: t.len() as u64 };
        let (tb, tr) = ("a\n", "b\n");
        let blobs: HashMap<String, String> = [B, &B.replace("A = 1", "A = 2"), tb, tr].iter().map(|t| (sha(t), t.to_string())).collect();
        let base = Definition { config: vec![cref("BepInEx/config/x.cfg", B), cref("BepInEx/config/t.txt", tb), cref("BepInEx/config/u.txt", tb)], ..def(&[]) };
        let remote = Definition {
            config: vec![cref("BepInEx/config/x.cfg", &B.replace("A = 1", "A = 2")), cref("BepInEx/config/t.txt", tr), cref("BepInEx/config/u.txt", tr), cref("BepInEx/config/new.txt", tr)],
            ..def(&[])
        };
        let local: HashMap<String, String> = [("BepInEx/config/x.cfg", B), ("BepInEx/config/t.txt", "a\r\n"), ("BepInEx/config/u.txt", "mine\n")].iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
        let p = plan(&base, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local }, false);
        let got: Vec<(&str, FileAction, bool, usize)> = p.files.iter().map(|f| (f.path.as_str(), f.action, f.conflict, f.settings.len())).collect();
        assert_eq!(
            got,
            [
                ("BepInEx/config/x.cfg", FileAction::Settings, false, 1),
                ("BepInEx/config/t.txt", FileAction::Replace, false, 0),
                ("BepInEx/config/u.txt", FileAction::Replace, true, 0),
                ("BepInEx/config/new.txt", FileAction::Create, false, 0),
            ]
        );
        assert!(p.has_conflicts());
        assert_eq!(p.defaults().len(), 4);
        let unchanged = plan(&remote, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local }, false);
        assert_eq!(unchanged.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/new.txt"], "only the file the profile lacks");
    }

    #[test]
    fn failed_entries_keep_their_old_base() {
        let base = def(&[r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)]);
        let remote = def(&[r("O-A", "2.0.0", true), r("O-C", "1.0.0", true)]);
        let next = next_base(&base, &remote, &HashSet::from(["o-a".to_string(), "o-b".to_string(), "o-c".to_string()]), &HashSet::new());
        let mut got: Vec<(String, String)> = next.mods.iter().map(|m| (m.name.clone(), m.version.clone())).collect();
        got.sort();
        assert_eq!(got, [("O-A".to_string(), "1.0.0".to_string()), ("O-B".to_string(), "1.0.0".to_string())]);
        assert_eq!(next_base(&base, &remote, &HashSet::new(), &HashSet::new()), remote);
    }

    #[test]
    fn definitions_are_checked() {
        let mut d = def(&[r("O-A", "1.0.0", true)]);
        assert!(check(&d, "valheim").is_ok());
        assert!(check(&d, "rimworld").is_err());
        d.config.push(ConfigRef { path: "BepInEx/config/../../x.cfg".into(), sha256: "a".repeat(64), size: 1 });
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/plugins/x.dll".into();
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/config/sub/x.cfg".into();
        assert!(check(&d, "valheim").is_ok());
        d.mods[0].source = "elsewhere".into();
        assert!(check(&d, "valheim").is_err());
        d.sources.push(PackSource { id: "elsewhere".into(), name: "E".into(), listing_url: "https://e.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://e.example".into() });
        assert!(check(&d, "valheim").is_ok());
        let mine = SourceConfig { id: "my-e".into(), name: "E".into(), listing_url: "https://E.example/c/valheim/api/v1/package-listing-index".into(), api_base: String::new() };
        assert_eq!(local_source(&d, "elsewhere", &[mine]).as_deref(), Some("my-e"));
        assert_eq!(local_source(&d, "elsewhere", &[]), None);
        assert_eq!(local_source(&d, "thunderstore", &[]).as_deref(), Some("thunderstore"));
    }

    #[test]
    fn a_package_stands_for_its_dependencies_and_config() {
        let dir = std::env::temp_dir().join(format!("strata-pack-pkg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config/sub")).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Pack","version_number":"1.2.0","dependencies":["denikson-BepInExPack_Valheim-5.4.2202","O-A-1.0.0","O-A-1.0.0"]}"#).unwrap();
        fs::write(dir.join("config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("config/sub/b.yml"), "y: 2\n").unwrap();
        fs::write(dir.join("config/skip.dll"), "no").unwrap();
        fs::write(dir.join("icon.png"), "png").unwrap();
        let ts = crate::sources::builtin("valheim").remove(0);
        let (d, blobs) = from_package(&dir, "valheim", &ts, "Me-Pack", "1.2.0").unwrap();
        let mods: Vec<(&str, &str)> = d.mods.iter().map(|m| (m.name.as_str(), m.version.as_str())).collect();
        assert_eq!(mods, [("denikson-BepInExPack_Valheim", "5.4.2202"), ("O-A", "1.0.0"), ("Me-Pack", "1.2.0")]);
        assert_eq!(d.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.yml"]);
        assert_eq!(blobs.len(), 2);
        assert!(check(&d, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(CONFIG_DIR)).unwrap();
        dir
    }

    #[test]
    fn a_snapshot_leaves_out_what_cannot_or_should_not_travel() {
        let dir = temp("snap");
        fs::create_dir_all(dir.join("BepInEx/config/sub")).unwrap();
        fs::write(dir.join("BepInEx/config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("BepInEx/config/sub/b.json"), "{}").unwrap();
        fs::write(dir.join("BepInEx/config/private.cfg"), "[G]\nwebhook = https://secret\n").unwrap();
        fs::write(dir.join("BepInEx/config/skip.dll"), "no").unwrap();
        let ours = SourceConfig { id: "ours".into(), name: "Ours".into(), listing_url: "https://o.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://o.example".into() };
        let mut nexus = have("BetterUI", "2.1", true);
        nexus.source = NEXUS.into();
        nexus.nexus = Some(super::super::profile::NexusRef { mod_id: 189, file_id: 4511 });
        let mut custom = have("Team-Thing", "1.0.0", false);
        custom.source = "ours".into();
        let mut local = have("Me-Build", "0.1.0", true);
        local.source = "local".into();
        let mut linked = have("Me-Linked", "0.1.0", true);
        linked.linked_path = Some("C:/src/Linked".into());
        let mut gone = have("X-Gone", "1.0.0", true);
        gone.source = "removed-source".into();
        let mods = [have("O-A", "1.0.0", true), custom, nexus, local, linked, gone, have("O-Excluded", "1.0.0", true)];
        let s = snapshot(&dir, "valheim", &mods, &[ours], &["o-excluded".into()], &["BepInEx/config/private.cfg".into()], &[]).unwrap();
        let names: Vec<(&str, &str, bool)> = s.definition.mods.iter().map(|m| (m.source.as_str(), m.name.as_str(), m.enabled)).collect();
        assert_eq!(names, [("nexus", "BetterUI", true), ("thunderstore", "O-A", true), ("ours", "Team-Thing", false)]);
        assert_eq!((s.definition.mods[0].mod_id, s.definition.mods[0].file_id), (Some(189), Some(4511)));
        assert_eq!(s.definition.sources.iter().map(|x| x.listing_url.as_str()).collect::<Vec<_>>(), ["https://o.example/c/valheim/api/v1/package-listing-index/"]);
        assert_eq!(s.definition.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.json"]);
        assert_eq!(s.unshareable, ["Me-Build", "Me-Linked", "X-Gone"]);
        assert!(check(&s.definition, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn publishing_ignores_what_bepinex_rewrites() {
        let dir = temp("publish");
        let cfg_path = "BepInEx/config/x.cfg";
        let published = "## Settings file was created by plugin X v1.0.0\r\n\r\n[A]\r\n\r\n# Setting type: Single\r\n# Default value: 1\r\nRange = 12.50\r\n\r\n[B]\r\n\r\n# Default value: true\r\nOn = true\r\n";
        let rewritten = "## Settings file was created by plugin X v1.2.0\n\n[B]\n\n# Default value: true\nOn = True\n\n[A]\n\n# Default value: 1\nRange = 12.5\n\n# Setting type: Int32\n# Default value: 4\nNew = 4\n";
        let base_blobs: HashMap<String, String> = [(sha256_hex(published.as_bytes()), published.to_string()), (sha256_hex(b"{\"a\": 1}"), "{\"a\": 1}".to_string())].into_iter().collect();
        let base = Definition {
            mods: vec![r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)],
            config: vec![
                ConfigRef { path: cfg_path.into(), sha256: sha256_hex(published.as_bytes()), size: published.len() as u64 },
                ConfigRef { path: "BepInEx/config/gone.json".into(), sha256: sha256_hex(b"{\"a\": 1}"), size: 8 },
            ],
            ..def(&[])
        };
        let read = |sha: &str| base_blobs.get(sha).cloned();
        let mods = [have("O-A", "1.0.0", true), have("O-B", "1.0.0", true), have("O-C", "1.0.0", true)];
        fs::write(dir.join(cfg_path), rewritten).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 5\n").unwrap();
        let snap = snapshot(&dir, "valheim", &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read);
        assert_eq!(edits.mods, []);
        assert_eq!(edits.files, [FileEdit { path: "BepInEx/config/gone.json".into(), action: FileEditAction::Remove, settings: vec![] }]);
        assert_eq!(d.config, base.config[..1], "the rewrite keeps the published copy; the all-default file stays out");

        fs::write(dir.join(cfg_path), rewritten.replace("Range = 12.5", "Range = 20")).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 6\n").unwrap();
        let mods = [have("O-A", "1.1.0", true), have("O-B", "1.0.0", false), have("O-New", "2.0.0", true)];
        let snap = snapshot(&dir, "valheim", &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read);
        let setting = |s: &str, k: &str, from: Option<&str>, to: &str| SettingEdit { section: s.into(), key: k.into(), from: from.map(str::to_string), to: Some(to.into()) };
        assert_eq!(edits.files.iter().map(|f| (f.path.as_str(), f.action, f.settings.clone())).collect::<Vec<_>>(), [
            ("BepInEx/config/defaults.cfg", FileEditAction::Add, vec![setting("G", "Speed", None, "6")]),
            ("BepInEx/config/gone.json", FileEditAction::Remove, vec![]),
            ("BepInEx/config/x.cfg", FileEditAction::Change, vec![setting("A", "Range", Some("12.50"), "20")]),
        ]);
        assert_eq!(edits.new_files(), ["BepInEx/config/defaults.cfg"]);
        assert_eq!(d.config.len(), 2);
        assert_eq!(
            changelog(&edits),
            "- Updates O-A to 1.1.0\n- Turns O-B off\n- Removes O-C\n- Adds O-New 2.0.0\n- Adds the settings file defaults.cfg\n- Stops sharing gone.json\n- Changes settings in x.cfg"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn excluded_settings_stay_private() {
        let dir = temp("settings");
        let path = "BepInEx/config/x.cfg";
        let text = |hook: &str| format!("[A]\n\n# Default value: 1\nRange = 5\n\n## Where to post.\n# Default value: \nWebhook = {hook}\n");
        let hook = [SettingRef { path: path.into(), section: "A".into(), key: "Webhook".into() }];
        let blob_text = |s: &Snapshot, sha: &str| s.blobs.get(sha).map(|b| String::from_utf8_lossy(b).into_owned());
        fs::write(dir.join(path), text("https://secret/1")).unwrap();
        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &hook).unwrap();
        let (base, edits) = to_publish(&def(&[]), &snap, |_| None);
        let published = blob_text(&snap, &base.config[0].sha256).unwrap();
        assert_eq!(published, "[A]\n\n# Default value: 1\nRange = 5\n\n");
        assert_eq!(edits.files[0].settings.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["Range"]);

        fs::write(dir.join(path), text("https://secret/2")).unwrap();
        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &hook).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()));
        assert!(edits.is_empty(), "a change to a private setting is not published: {edits:?}");

        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &[]).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()));
        assert_eq!(edits.files[0].settings, [SettingEdit { section: "A".into(), key: "Webhook".into(), from: None, to: Some("https://secret/2".into()) }]);

        let local = text("https://mine");
        assert!(merge_cfg(path, Some(&published), &published.replace("Range = 5", "Range = 6"), &local).iter().all(|c| c.key != "Webhook"), "a follower keeps their own value");
        fs::remove_dir_all(&dir).unwrap();
    }
}
