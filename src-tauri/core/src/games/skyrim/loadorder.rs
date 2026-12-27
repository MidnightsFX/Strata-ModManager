//! The plugin load order: a profile's list, the game's plugins.txt (and the original game's
//! loadorder.txt), the problems a list has, and sorting masters ahead of the plugins that need them.

use super::plugin::{is_plugin, Header};
use super::Edition;
use crate::common::mods::{Issue, IssueKind};
use crate::common::order::SortResult;
use crate::common::Severity;
use crate::formats::cp1252;
use crate::modpack::arrange;
use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// A plugin in a profile's load order. The list keeps plugins whose mod is off, so they come back
/// where they were.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub active: bool,
}

impl Entry {
    pub fn new(name: &str, active: bool) -> Self {
        Entry { name: name.to_string(), active }
    }
}

/// A plugin the profile can load, and where it is.
#[derive(Debug, Clone)]
pub struct Plugin {
    pub name: String,
    pub path: PathBuf,
    pub header: Result<Header, String>,
    /// The mod it comes from; None for a plugin in the game's Data folder.
    pub owner: Option<String>,
}

impl Plugin {
    fn is_master(&self, e: Edition) -> bool {
        self.header.as_ref().is_ok_and(|h| h.is_master(&self.name, e))
    }
    fn is_light(&self, e: Edition) -> bool {
        self.header.as_ref().is_ok_and(|h| h.is_light(&self.name, e))
    }
    fn masters(&self) -> &[String] {
        self.header.as_ref().map(|h| h.masters.as_slice()).unwrap_or_default()
    }
}

pub type Plugins = HashMap<String, Plugin>;

pub fn key(name: &str) -> String {
    name.to_lowercase()
}

/// The official masters the game always loads first, in their order.
const SE_HARDCODED: [&str; 5] = ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm"];
const LE_HARDCODED: [&str; 2] = ["Skyrim.esm", "Update.esm"];

/// The plugins the game loads first and always, as named on disk: the official masters, and in
/// Special Edition the Creation Club plugins its Skyrim.ccc lists.
pub fn implicit(edition: Edition, game_dir: Option<&Path>, available: &Plugins) -> Vec<String> {
    let mut names: Vec<String> = match edition {
        Edition::Le => LE_HARDCODED.iter().map(|s| s.to_string()).collect(),
        Edition::Se => SE_HARDCODED.iter().map(|s| s.to_string()).collect(),
    };
    if edition == Edition::Se {
        if let Some(text) = game_dir.and_then(|d| fs::read(d.join("Skyrim.ccc")).ok()) {
            names.extend(cp1252::decode(&text).lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string));
        }
    }
    let mut seen = HashSet::new();
    names.into_iter().filter_map(|n| available.get(&key(&n)).map(|p| p.name.clone())).filter(|n| seen.insert(key(n))).collect()
}

/// The original game loads its DLC and texture packs only once plugins.txt names them, which its
/// launcher writes the first time it runs.
const LE_OFFICIAL: [&str; 8] = ["Skyrim.esm", "Update.esm", "Dawnguard.esm", "HearthFires.esm", "Dragonborn.esm", "HighResTexturePack01.esp", "HighResTexturePack02.esp", "HighResTexturePack03.esp"];

/// A profile's start when the game has no plugins.txt yet: the official plugins on, as the game's
/// first run leaves them.
pub fn first_run(edition: Edition, available: &Plugins) -> Vec<Entry> {
    let official: &[&str] = match edition {
        Edition::Le => &LE_OFFICIAL,
        Edition::Se => &SE_HARDCODED,
    };
    official.iter().filter_map(|n| available.get(&key(n))).map(|p| Entry::new(&p.name, true)).collect()
}

/// Tidies a profile's list against the plugins it can load: no plugin twice, names cased as on
/// disk, the implicit plugins first and on, and plugins new to the list added at the end, off.
pub fn normalize(list: &[Entry], available: &Plugins, implicit: &[String]) -> Vec<Entry> {
    let fixed: HashSet<String> = implicit.iter().map(|n| key(n)).collect();
    let mut seen: HashSet<String> = fixed.clone();
    let mut out: Vec<Entry> = implicit.iter().map(|n| Entry::new(n, true)).collect();
    for e in list {
        let k = key(&e.name);
        if seen.insert(k.clone()) {
            let name = available.get(&k).map_or(e.name.clone(), |p| p.name.clone());
            out.push(Entry { name, active: e.active });
        }
    }
    let mut new: Vec<&Plugin> = available.values().filter(|p| !seen.contains(&key(&p.name))).collect();
    new.sort_by_key(|p| key(&p.name));
    out.extend(new.into_iter().map(|p| Entry::new(&p.name, false)));
    out
}

/// The active plugins the profile can load now, in order: what the Plugins page edits.
pub fn active(list: &[Entry], available: &Plugins) -> Vec<String> {
    list.iter().filter(|e| e.active).filter_map(|e| available.get(&key(&e.name))).map(|p| p.name.clone()).collect()
}

/// The list with the plugins it can load now in the order and state the Plugins page saved. A
/// plugin it cannot load now keeps its state and follows the plugin it followed before.
pub fn merge(list: &[Entry], new_active: &[String], available: &Plugins) -> Vec<Entry> {
    let on: HashSet<String> = new_active.iter().map(|n| key(n)).collect();
    let mut out: Vec<Entry> = Vec::new();
    // Plugins that are not loadable now, by the loadable plugin before them (None: the start).
    let mut after: HashMap<Option<String>, Vec<Entry>> = HashMap::new();
    let mut last: Option<String> = None;
    for e in list {
        let k = key(&e.name);
        if available.contains_key(&k) {
            last = Some(k);
        } else {
            after.entry(last.clone()).or_default().push(e.clone());
        }
    }
    let mut place = |out: &mut Vec<Entry>, anchor: Option<String>| {
        if let Some(rest) = after.remove(&anchor) {
            out.extend(rest);
        }
    };
    place(&mut out, None);
    let inactive: Vec<&Entry> = list.iter().filter(|e| available.contains_key(&key(&e.name)) && !on.contains(&key(&e.name))).collect();
    let mut seen = HashSet::new();
    for name in new_active.iter().filter(|n| available.contains_key(&key(n))) {
        if seen.insert(key(name)) {
            out.push(Entry::new(&available[&key(name)].name, true));
            place(&mut out, Some(key(name)));
        }
    }
    for e in inactive {
        if seen.insert(key(&e.name)) {
            out.push(Entry::new(&e.name, false));
            place(&mut out, Some(key(&e.name)));
        }
    }
    for (_, rest) in after {
        out.extend(rest);
    }
    out
}

/// Adds a mod's plugins to the list, on, unless the list already knows them.
pub fn add_new(list: &mut Vec<Entry>, names: &[String]) {
    for n in names {
        if !list.iter().any(|e| key(&e.name) == key(n)) {
            list.push(Entry::new(n, true));
        }
    }
}

/// A load order as a modpack carries it: a plugin a line, with a `*` before the active ones.
pub fn to_text(list: &[Entry]) -> String {
    list.iter().map(|e| format!("{}{}\n", if e.active { "*" } else { "" }, e.name)).collect()
}

pub fn from_text(text: &str) -> Vec<Entry> {
    let mut seen = HashSet::new();
    text.lines()
        .map(|l| l.trim())
        .map(|l| l.strip_prefix('*').map_or(Entry::new(l, false), |n| Entry::new(n, true)))
        .filter(|e| is_plugin(&e.name) && !e.name.contains(['/', '\\']) && seen.insert(key(&e.name)))
        .collect()
}

/// Whether `list` has the plugins of `theirs` in the same order and state: those it has, or with
/// `all`, every one of them.
pub fn holds(list: &[Entry], theirs: &[Entry], all: bool) -> bool {
    let shared = |of: &[Entry], with: &[Entry]| -> Vec<(String, bool)> {
        let names: HashSet<String> = with.iter().map(|e| key(&e.name)).collect();
        of.iter().map(|e| (key(&e.name), e.active)).filter(|(k, _)| names.contains(k)).collect()
    };
    let theirs_here = shared(theirs, list);
    (!all || theirs_here.len() == theirs.len()) && shared(list, theirs) == theirs_here
}

/// `list` with the plugins of `theirs` in their order and state. A plugin whose mod is not there
/// yet joins it too, and so has its place when the mod comes.
pub fn take(list: &[Entry], theirs: &[Entry]) -> Vec<Entry> {
    let keys = |l: &[Entry]| l.iter().map(|e| key(&e.name)).collect::<Vec<_>>();
    let (r, l) = (keys(theirs), keys(list));
    let all: HashSet<String> = r.iter().chain(&l).cloned().collect();
    let order = arrange(&r, &l, true, &all, |k| LE_OFFICIAL.iter().any(|o| key(o) == k));
    order.iter().filter_map(|k| theirs.iter().chain(list).find(|e| key(&e.name) == *k)).cloned().collect()
}

fn write_lines(path: &Path, preamble: &str, lines: &[String], ansi: bool) -> Res<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    let mut bytes = preamble.as_bytes().to_vec();
    for l in lines {
        if ansi {
            bytes.extend(cp1252::encode(l).ok_or_else(|| format!("{l} has a character the game cannot read in plugins.txt. Rename the plugin."))?);
        } else {
            bytes.extend_from_slice(l.as_bytes());
        }
        bytes.extend_from_slice(b"\r\n");
    }
    crate::util::write_atomic(path, &bytes)
}

const SE_PREAMBLE: &str = "# This file is used by Skyrim to keep track of your downloaded content.\r\n# Please do not modify this file.\r\n";

/// Writes the list for the game: Special Edition's plugins.txt names every plugin it loads after
/// the implicit ones, `*` marking the active; the original game's names the active plugins in
/// order, and its loadorder.txt (which LOOT and other tools read) every plugin.
pub fn write(edition: Edition, local_dir: &Path, list: &[Entry], available: &Plugins, implicit: &[String]) -> Res<PathBuf> {
    let loadable: Vec<&Entry> = list.iter().filter(|e| available.contains_key(&key(&e.name))).collect();
    let plugins_txt = local_dir.join("plugins.txt");
    match edition {
        Edition::Se => {
            let fixed: HashSet<String> = implicit.iter().map(|n| key(n)).collect();
            let lines: Vec<String> = loadable.iter().filter(|e| !fixed.contains(&key(&e.name))).map(|e| format!("{}{}", if e.active { "*" } else { "" }, e.name)).collect();
            write_lines(&plugins_txt, SE_PREAMBLE, &lines, true)?;
        }
        Edition::Le => {
            write_lines(&plugins_txt, "", &loadable.iter().filter(|e| e.active).map(|e| e.name.clone()).collect::<Vec<_>>(), true)?;
            write_lines(&local_dir.join("loadorder.txt"), "", &loadable.iter().map(|e| e.name.clone()).collect::<Vec<_>>(), false)?;
        }
    }
    Ok(plugins_txt)
}

fn read_lines(path: &Path) -> Option<Vec<String>> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8(bytes.clone()).unwrap_or_else(|_| cp1252::decode(&bytes));
    Some(text.lines().map(|l| l.trim().trim_start_matches('\u{feff}').to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect())
}

/// The game's own list, as plugins.txt (and loadorder.txt) have it now.
pub fn read(edition: Edition, local_dir: &Path) -> Option<Vec<Entry>> {
    let plugins = read_lines(&local_dir.join("plugins.txt"));
    match edition {
        Edition::Se => Some(plugins?.iter().map(|l| match l.strip_prefix('*') {
            Some(n) => Entry::new(n, true),
            None => Entry::new(l, false),
        }).collect()),
        Edition::Le => {
            let on: HashSet<String> = plugins.iter().flatten().map(|n| key(n)).collect();
            match read_lines(&local_dir.join("loadorder.txt")) {
                Some(all) => Some(all.iter().map(|n| Entry::new(n, on.contains(&key(n)))).collect()),
                None => Some(plugins?.iter().map(|n| Entry::new(n, true)).collect()),
            }
        }
    }
}

/// Where the game really loads each active plugin: masters first, whatever the list says.
fn effective(edition: Edition, available: &Plugins, active: &[String]) -> Vec<String> {
    let master = |n: &String| available.get(&key(n)).is_some_and(|p| p.is_master(edition));
    active.iter().filter(|n| master(n)).chain(active.iter().filter(|n| !master(n))).cloned().collect()
}

fn issue(severity: Severity, kind: IssueKind, key: &str, message: String) -> Issue {
    Issue::new(severity, kind, Some(key), message)
}

/// The problems of an order of active plugins.
pub fn check(edition: Edition, available: &Plugins, implicit: &[String], active: &[String]) -> Vec<Issue> {
    let mut out = Vec::new();
    let pos: HashMap<String, usize> = effective(edition, available, active).iter().enumerate().map(|(i, n)| (key(n), i)).collect();
    let name = |n: &str| available.get(&key(n)).map_or(n.to_string(), |p| p.name.clone());

    for (i, n) in implicit.iter().enumerate() {
        if active.get(i).map(|a| key(a)) != Some(key(n)) {
            out.push(issue(Severity::Warning, IssueKind::LoadOrder, n, format!("The game always loads this {}; Strata puts it back there when it saves.", if i == 0 { "first" } else { "among the first plugins" })));
        }
    }
    let mut seen_plain = false;
    for n in active {
        let Some(p) = available.get(&key(n)) else {
            out.push(issue(Severity::Warning, IssueKind::NotInstalled, n, "Not in the game's Data folder or an active mod.".into()));
            continue;
        };
        if let Err(e) = &p.header {
            out.push(issue(Severity::Error, IssueKind::Unusable, n, format!("Could not be read: {e}.")));
            continue;
        }
        if p.is_master(edition) && seen_plain {
            out.push(issue(Severity::Info, IssueKind::LoadOrder, n, "A master, so the game loads it before every plugin that is not, whatever its place in this list.".into()));
        }
        seen_plain |= !p.is_master(edition);
        if edition == Edition::Le && n.to_lowercase().ends_with(".esl") {
            out.push(issue(Severity::Error, IssueKind::Unusable, n, "The original Skyrim cannot load .esl plugins; this one is made for Special Edition.".into()));
        }
        if edition == Edition::Se && p.header.as_ref().is_ok_and(|h| h.form_version < 44) {
            out.push(issue(Severity::Info, IssueKind::WrongVersion, n, "Saved by the original Skyrim's Creation Kit. If it causes trouble, it needs saving again in the Special Edition Creation Kit.".into()));
        }
        let at = pos[&key(n)];
        for m in p.masters() {
            match (available.get(&key(m)), pos.get(&key(m))) {
                (None, _) => out.push(issue(Severity::Error, IssueKind::MissingDependency, n, format!("Needs {m}, which is not installed. The game crashes at start-up without it.")).other(m)),
                (Some(_), None) => out.push(issue(Severity::Error, IssueKind::DependencyDisabled, n, format!("Needs {}, which is not active. The game crashes at start-up without it.", name(m))).other(&name(m))),
                (Some(_), Some(&mp)) if mp > at => out.push(issue(Severity::Error, IssueKind::LoadOrder, n, format!("Loads before its master {}. Move it below.", name(m))).other(&name(m))),
                _ => {}
            }
        }
    }

    let loaded: Vec<&Plugin> = active.iter().filter_map(|n| available.get(&key(n))).collect();
    let mut limit = |count: usize, max: usize, what: &str| {
        if count > max {
            out.push(Issue::new(Severity::Error, IssueKind::Unusable, None, format!("{count} {what} are active, but the game can load at most {max}. Turn some off or merge them.")));
        }
    };
    match edition {
        Edition::Le => limit(loaded.len(), 255, "plugins"),
        Edition::Se => {
            let light = loaded.iter().filter(|p| p.is_light(edition)).count();
            limit(loaded.len() - light, 254, "full plugins (not light ones)");
            limit(light, 4096, "light plugins");
        }
    }
    out
}

/// Sorts only what the game needs: the implicit plugins first, masters before other plugins, and
/// every plugin after its masters. Everything else keeps its place.
pub fn sort_masters(edition: Edition, available: &Plugins, implicit: &[String], active: &[String]) -> SortResult {
    let inlist: HashSet<String> = active.iter().map(|n| key(n)).collect();
    let mut placed: HashSet<String> = HashSet::new();
    let mut order: Vec<String> = Vec::new();
    fn visit(n: &str, available: &Plugins, inlist: &HashSet<String>, placed: &mut HashSet<String>, order: &mut Vec<String>, depth: usize) {
        let k = key(n);
        if placed.contains(&k) || !inlist.contains(&k) || depth > 64 {
            return;
        }
        placed.insert(k.clone());
        if let Some(p) = available.get(&k) {
            for m in p.masters() {
                visit(m, available, inlist, placed, order, depth + 1);
            }
        }
        // A master visited from the plain plugins' pass stays with the masters.
        order.push(available.get(&k).map_or(n.to_string(), |p| p.name.clone()));
    }
    for n in implicit.iter().filter(|n| inlist.contains(&key(n))) {
        placed.insert(key(n));
        order.push(n.clone());
    }
    let master = |n: &String| available.get(&key(n)).is_some_and(|p| p.is_master(edition));
    for n in active.iter().filter(|n| master(n)) {
        visit(n, available, &inlist, &mut placed, &mut order, 0);
    }
    for n in active.iter().filter(|n| !master(n)) {
        visit(n, available, &inlist, &mut placed, &mut order, 0);
    }
    let moved = order.iter().zip(active).filter(|(a, b)| key(a) != key(b)).count();
    SortResult { order, moved, ignored: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::skyrim::plugin::{self, tests::make};

    fn plugin(name: &str, flags: u32, masters: &[&str]) -> (String, Plugin) {
        (key(name), Plugin { name: name.into(), path: PathBuf::from(name), header: plugin::parse(&make(flags, 44, masters, "")), owner: None })
    }

    fn set(list: &[(&str, u32, &[&str])]) -> Plugins {
        list.iter().map(|(n, f, m)| plugin(n, *f, m)).collect()
    }

    fn names(e: &[Entry]) -> Vec<String> {
        e.iter().map(|e| format!("{}{}", if e.active { "*" } else { "" }, e.name)).collect()
    }

    #[test]
    fn merging_keeps_the_place_of_plugins_whose_mod_is_off() {
        let avail = set(&[("Skyrim.esm", 1, &[]), ("A.esp", 0, &[]), ("C.esp", 0, &[])]);
        let list = vec![Entry::new("Skyrim.esm", true), Entry::new("A.esp", true), Entry::new("B.esp", true), Entry::new("C.esp", true)];
        let merged = merge(&list, &["Skyrim.esm".into(), "C.esp".into(), "A.esp".into()], &avail);
        assert_eq!(names(&merged), ["*Skyrim.esm", "*C.esp", "*A.esp", "*B.esp"]);
        let merged = merge(&list, &["Skyrim.esm".into(), "a.ESP".into()], &avail);
        assert_eq!(names(&merged), ["*Skyrim.esm", "*A.esp", "*B.esp", "C.esp"]);
    }

    #[test]
    fn normalizing_puts_implicit_plugins_first_and_adds_new_ones_off() {
        let avail = set(&[("Skyrim.esm", 1, &[]), ("Update.esm", 1, &[]), ("Mod.esp", 0, &[]), ("New.esp", 0, &[])]);
        let imp = implicit(Edition::Le, None, &avail);
        assert_eq!(imp, ["Skyrim.esm", "Update.esm"]);
        let list = vec![Entry::new("mod.esp", true), Entry::new("Skyrim.esm", false), Entry::new("MOD.esp", false)];
        assert_eq!(names(&normalize(&list, &avail, &imp)), ["*Skyrim.esm", "*Update.esm", "*Mod.esp", "New.esp"]);
    }

    #[test]
    fn a_first_run_turns_the_official_plugins_on_in_their_order() {
        let avail = set(&[("Skyrim.esm", 1, &[]), ("Update.esm", 1, &[]), ("Dragonborn.esm", 1, &[]), ("Dawnguard.esm", 1, &[]), ("HighResTexturePack01.esp", 0, &[]), ("Mod.esp", 0, &[])]);
        let list = first_run(Edition::Le, &avail);
        assert_eq!(names(&list), ["*Skyrim.esm", "*Update.esm", "*Dawnguard.esm", "*Dragonborn.esm", "*HighResTexturePack01.esp"]);
        let imp = implicit(Edition::Le, None, &avail);
        assert_eq!(names(&normalize(&list, &avail, &imp)).last().unwrap(), "Mod.esp");
    }

    #[test]
    fn files_round_trip_for_both_games() {
        let dir = std::env::temp_dir().join(format!("strata-skyrim-lo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let avail = set(&[("Skyrim.esm", 1, &[]), ("Update.esm", 1, &[]), ("Dawnguard.esm", 1, &[]), ("HearthFires.esm", 1, &[]), ("Dragonborn.esm", 1, &[]), ("Café.esp", 0, &[]), ("Off.esp", 0, &[])]);
        let list = vec![Entry::new("Skyrim.esm", true), Entry::new("Update.esm", true), Entry::new("Café.esp", true), Entry::new("Off.esp", false), Entry::new("Gone.esp", true)];

        let imp = implicit(Edition::Se, None, &avail);
        write(Edition::Se, &dir, &normalize(&list, &avail, &imp), &avail, &imp).unwrap();
        let text = fs::read(dir.join("plugins.txt")).unwrap();
        assert!(text.starts_with(b"# This file"));
        assert!(text.windows(10).any(|w| w == b"*Caf\xe9.esp\r"), "Windows-1252");
        let back = read(Edition::Se, &dir).unwrap();
        assert_eq!(names(&back), ["*Café.esp", "Off.esp"]);

        let imp = implicit(Edition::Le, None, &avail);
        let le = normalize(&list, &avail, &imp);
        write(Edition::Le, &dir, &le, &avail, &imp).unwrap();
        assert_eq!(names(&read(Edition::Le, &dir).unwrap())[..4], ["*Skyrim.esm", "*Update.esm", "*Café.esp", "Off.esp"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn checks_find_missing_and_misplaced_masters_and_limits() {
        let avail = set(&[("Skyrim.esm", 1, &[]), ("Lib.esm", 1, &["Skyrim.esm"]), ("Off.esm", 1, &[]), ("Mod.esp", 0, &["Lib.esm", "Off.esm", "Gone.esm"]), ("Patch.esp", 0, &["Mod.esp"]), ("Small.esl", 0, &[])]);
        let imp = vec!["Skyrim.esm".to_string()];
        let active: Vec<String> = ["Skyrim.esm", "Patch.esp", "Mod.esp", "Lib.esm", "Small.esl"].map(String::from).to_vec();
        let found = check(Edition::Se, &avail, &imp, &active);
        let kinds: Vec<(IssueKind, &str, Option<&str>)> = found.iter().map(|i| (i.kind, i.key.as_deref().unwrap_or(""), i.other.as_deref())).collect();
        assert!(kinds.contains(&(IssueKind::LoadOrder, "Patch.esp", Some("Mod.esp"))), "{kinds:?}");
        assert!(kinds.contains(&(IssueKind::DependencyDisabled, "Mod.esp", Some("Off.esm"))));
        assert!(kinds.contains(&(IssueKind::MissingDependency, "Mod.esp", Some("Gone.esm"))));
        assert!(kinds.contains(&(IssueKind::LoadOrder, "Lib.esm", None)), "a master below plain plugins");
        assert!(!kinds.iter().any(|k| k.0 == IssueKind::LoadOrder && k.1 == "Mod.esp"), "the game hoists Lib.esm above Mod.esp");
        assert!(check(Edition::Le, &avail, &imp, &active).iter().any(|i| i.kind == IssueKind::Unusable && i.key.as_deref() == Some("Small.esl")));

        let many: Plugins = (0..300).map(|i| plugin(&format!("P{i}.esp"), 0, &[])).collect();
        let all: Vec<String> = (0..300).map(|i| format!("P{i}.esp")).collect();
        assert!(check(Edition::Se, &many, &[], &all).iter().any(|i| i.key.is_none() && i.message.starts_with("300 full plugins")));
        let light: Plugins = (0..300).map(|i| plugin(&format!("P{i}.esp"), 0x200, &[])).collect();
        assert!(check(Edition::Se, &light, &[], &all).iter().all(|i| i.key.is_some()));
    }

    #[test]
    fn the_masters_sort_moves_only_what_it_must() {
        let avail = set(&[("Skyrim.esm", 1, &[]), ("Lib.esm", 1, &["Skyrim.esm"]), ("Mod.esp", 0, &["Lib.esm"]), ("Patch.esp", 0, &["Mod.esp"]), ("Other.esp", 0, &[])]);
        let imp = vec!["Skyrim.esm".to_string()];
        let active: Vec<String> = ["Other.esp", "Patch.esp", "Skyrim.esm", "Mod.esp", "Lib.esm"].map(String::from).to_vec();
        let r = sort_masters(Edition::Se, &avail, &imp, &active);
        assert_eq!(r.order, ["Skyrim.esm", "Lib.esm", "Other.esp", "Mod.esp", "Patch.esp"]);
        assert!(check(Edition::Se, &avail, &imp, &r.order).iter().all(|i| i.severity == Severity::Info));
        assert_eq!(sort_masters(Edition::Se, &avail, &imp, &r.order).moved, 0);
    }
}
