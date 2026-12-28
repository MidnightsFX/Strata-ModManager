//! Settings files of `[Section]` and `key = value` lines: BepInEx `.cfg` files, parsed with the
//! descriptions, types, defaults and allowed values BepInEx writes above each setting, and plain
//! `.ini` files such as Unreal Engine's, whose `;` comments above a setting describe it. Writing
//! changes only the value of a line, keeping its spacing, its comments and the line endings.
//!
//! Unreal Engine repeats a key within a section to make a list. Each repeat is its own setting,
//! told apart by its place: the second `Key` of a section is `Key#2`.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// BepInEx: `#` comments, `##` descriptions, settings written as `key = value`.
    Cfg,
    /// `;` or `#` comments, settings written as `key=value`.
    Ini,
}

impl Dialect {
    /// The dialect of a file, by its extension; none for other files.
    pub fn of(path: &str) -> Option<Dialect> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".cfg") {
            Some(Dialect::Cfg)
        } else if lower.ends_with(".ini") {
            Some(Dialect::Ini)
        } else {
            None
        }
    }

    fn is_comment(self, t: &str) -> bool {
        t.starts_with('#') || (self == Dialect::Ini && t.starts_with(';'))
    }

    fn separator(self) -> &'static str {
        match self {
            Dialect::Cfg => " = ",
            Dialect::Ini => "=",
        }
    }
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SettingEntry")]
pub struct Entry {
    pub key: String,
    pub value: String,
    pub description: String,
    /// BepInEx's "Setting type", e.g. Boolean, Int32, Single, String, KeyboardShortcut, or an enum's name.
    pub kind: String,
    pub default: Option<String>,
    /// For enums: the values allowed.
    pub options: Vec<String>,
    /// For flag enums: several values may be set, separated by ", ".
    pub flags: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SettingSection")]
pub struct Section {
    pub name: String,
    pub entries: Vec<Entry>,
}

/// A (section, key, value) to write.
pub type Change = (String, String, String);

enum Kind<'a> {
    Section(&'a str),
    /// `key` is numbered when it repeats; `eq` is where the value's `=` is in the line.
    Setting { section: String, key: String, eq: usize, value: &'a str },
    Comment(&'a str),
    Blank,
    /// A line that is none of these, which nothing reads.
    Other,
}

struct Line<'a> {
    /// The line with its ending.
    raw: &'a str,
    /// Without the ending; the file's BOM stays on the first line.
    body: &'a str,
    kind: Kind<'a>,
}

fn walk(d: Dialect, text: &str) -> Vec<Line<'_>> {
    let mut section = String::new();
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut out = Vec::new();
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        let body = raw.trim_end_matches(['\n', '\r']);
        let clean = if i == 0 { body.trim_start_matches('\u{feff}') } else { body };
        let t = clean.trim();
        let kind = if t.is_empty() {
            Kind::Blank
        } else if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
            section = t[1..t.len() - 1].to_string();
            Kind::Section(&t[1..t.len() - 1])
        } else if d.is_comment(t) {
            Kind::Comment(t)
        } else if let Some(at) = body.find('=') {
            let key = body[..at].trim().trim_start_matches('\u{feff}');
            let n = seen.entry((section.clone(), key.to_string())).or_insert(0);
            *n += 1;
            let key = if *n == 1 { key.to_string() } else { format!("{key}#{n}") };
            Kind::Setting { section: section.clone(), key, eq: at, value: body[at + 1..].trim() }
        } else {
            Kind::Other
        };
        out.push(Line { raw, body, kind });
    }
    out
}

/// What a comment line above a setting says about it.
fn describe(d: Dialect, e: &mut Entry, comment: &str) {
    let add = |e: &mut Entry, s: &str| {
        if !e.description.is_empty() {
            e.description.push('\n');
        }
        e.description.push_str(s.trim());
    };
    if d == Dialect::Ini {
        add(e, comment.trim_start_matches([';', '#']));
        return;
    }
    if let Some(s) = comment.strip_prefix("##") {
        add(e, s);
        return;
    }
    let c = comment.trim_start_matches('#').trim();
    if let Some(v) = c.strip_prefix("Setting type:") {
        e.kind = v.trim().to_string();
    } else if let Some(v) = c.strip_prefix("Default value:") {
        e.default = Some(v.trim().to_string());
    } else if let Some(v) = c.strip_prefix("Acceptable values:") {
        e.options = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    } else if let Some(v) = c.strip_prefix("Acceptable value range: From") {
        if let Some((a, b)) = v.split_once(" to ") {
            e.min = a.trim().parse().ok();
            e.max = b.trim().parse().ok();
        }
    } else if c.starts_with("Multiple values can be set at the same time") {
        e.flags = true;
    }
}

pub fn parse(d: Dialect, text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut pending = Entry::default();
    for line in walk(d, text) {
        match line.kind {
            Kind::Section(name) => {
                out.push(Section { name: name.to_string(), entries: vec![] });
                pending = Entry::default();
            }
            Kind::Comment(c) => describe(d, &mut pending, c),
            // A blank line parts an .ini comment from the setting below it; BepInEx leaves none.
            Kind::Blank if d == Dialect::Ini => pending = Entry::default(),
            Kind::Blank | Kind::Other => {}
            Kind::Setting { key, value, .. } => {
                if out.is_empty() {
                    out.push(Section::default());
                }
                let mut e = std::mem::take(&mut pending);
                e.key = key;
                e.value = value.to_string();
                out.last_mut().unwrap().entries.push(e);
            }
        }
    }
    out
}

pub fn get(d: Dialect, text: &str, section: &str, key: &str) -> Option<String> {
    parse(d, text).into_iter().find(|s| s.name == section)?.entries.into_iter().find(|e| e.key == key).map(|e| e.value)
}

/// Every setting by (section, key).
pub fn entries(d: Dialect, text: &str) -> HashMap<(String, String), Entry> {
    parse(d, text).into_iter().flat_map(|s| s.entries.into_iter().map(move |e| ((s.name.clone(), e.key.clone()), e))).collect()
}

/// A key as the file writes it, without the number of its repeat.
fn bare(key: &str) -> &str {
    match key.rsplit_once('#') {
        Some((k, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => k,
        _ => key,
    }
}

fn one_line(v: &str) -> String {
    v.replace(['\r', '\n'], " ")
}

/// The text with each (section, key) given a new value. A setting that is not in the file is
/// left out (BepInEx adds it on the next start).
pub fn set(d: Dialect, text: &str, changes: &[Change]) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    for line in walk(d, text) {
        if let Kind::Setting { section, key, eq, .. } = &line.kind {
            if let Some((_, _, v)) = changes.iter().find(|(s, k, _)| s == section && k == key) {
                let gap = if line.body[eq + 1..].starts_with(' ') { " " } else { "" };
                out.push_str(&format!("{}{gap}{}{}", &line.body[..=*eq], one_line(v), &line.raw[line.body.len()..]));
                continue;
            }
        }
        out.push_str(line.raw);
    }
    out
}

/// Like `set`, but a setting missing from the file is added after the last setting of its
/// section, and a missing section at the end of the file.
pub fn upsert(d: Dialect, text: &str, changes: &[Change]) -> String {
    let have = entries(d, text);
    let missing: Vec<&Change> = changes.iter().filter(|(s, k, _)| !s.is_empty() && !have.contains_key(&(s.clone(), k.clone()))).collect();
    let updated = set(d, text, changes);
    if missing.is_empty() {
        return updated;
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let line = |k: &str, v: &str| format!("{}{}{}{nl}", bare(k), d.separator(), one_line(v));
    let mut lines: Vec<String> = updated.split_inclusive('\n').map(str::to_string).collect();
    if let Some(last) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
        last.push_str(nl);
    }
    // Where each section's settings end, as a line index.
    let mut ends: Vec<(String, usize)> = Vec::new();
    for (i, l) in walk(d, &updated).iter().enumerate() {
        match &l.kind {
            Kind::Section(name) => ends.push((name.to_string(), i + 1)),
            Kind::Setting { .. } => {
                if let Some(end) = ends.last_mut() {
                    end.1 = i + 1;
                }
            }
            _ => {}
        }
    }
    let mut inserts: Vec<(usize, String)> = Vec::new();
    let mut appended: Vec<(String, String)> = Vec::new();
    for (s, k, v) in missing {
        match ends.iter().find(|(name, _)| name == s) {
            Some((_, at)) => inserts.push((*at, line(k, v))),
            None => match appended.iter_mut().find(|(name, _)| name == s) {
                Some((_, body)) => body.push_str(&line(k, v)),
                None => appended.push((s.clone(), line(k, v))),
            },
        }
    }
    inserts.sort_by_key(|(at, _)| *at);
    for (at, text) in inserts.into_iter().rev() {
        lines.insert(at, text);
    }
    let mut out = lines.concat();
    for (name, body) in appended {
        if !out.is_empty() {
            out.push_str(nl);
        }
        out.push_str(&format!("[{name}]{nl}{body}"));
    }
    out
}

/// The text without the given (section, key) settings: each one's line goes with the comment
/// lines right above it (its description) and the blank line after it.
pub fn remove(d: Dialect, text: &str, keys: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut held = String::new();
    let mut dropped = false;
    for line in walk(d, text) {
        match &line.kind {
            Kind::Comment(_) => {
                held.push_str(line.raw);
                continue;
            }
            Kind::Setting { section, key, .. } if keys.iter().any(|(s, k)| s == section && k == key) => {
                held.clear();
                dropped = true;
                continue;
            }
            Kind::Blank if dropped && held.is_empty() => {
                dropped = false;
                continue;
            }
            _ => {}
        }
        dropped = false;
        out.push_str(&held);
        held.clear();
        out.push_str(line.raw);
    }
    out + &held
}

/// Only the given (section, key) settings, under their section headings, without comments and
/// spacing; None when the text holds a line that is neither a setting in a section nor a comment, which
/// this would lose.
pub fn pick(d: Dialect, text: &str, keys: &HashSet<(String, String)>) -> Option<String> {
    let mut out = String::new();
    let mut heading = None;
    for line in walk(d, text) {
        match line.kind {
            Kind::Section(name) => heading = Some(name),
            Kind::Setting { section, .. } if section.is_empty() => return None,
            Kind::Setting { section, key, eq, value } if keys.contains(&(section.clone(), key.clone())) => {
                if let Some(name) = heading.take() {
                    out.push_str(&format!("[{name}]\n"));
                }
                out.push_str(&format!("{}={value}\n", line.body[..eq].trim()));
            }
            Kind::Other => return None,
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Dialect::{Cfg, Ini};

    const SAMPLE: &str = "## Settings file was created by plugin X v1.0\r\n## Plugin GUID: x\r\n\r\n[General]\r\n\r\n## Turns it on.\r\n## Second line.\r\n# Setting type: Boolean\r\n# Default value: true\r\nEnabled = true\r\n\r\n## How far.\r\n# Setting type: Single\r\n# Default value: 10\r\n# Acceptable value range: From 1 to 50\r\nRange = 12.5\r\n\r\n[Logging.Console]\r\n\r\n# Setting type: LogLevel\r\n# Default value: Fatal, Error, Warning, Message, Info\r\n# Acceptable values: None, Fatal, Error, Warning, Message, Info, Debug, All\r\n# Multiple values can be set at the same time by separating them with , (e.g. Debug, Warning)\r\nLogLevels = Fatal, Error\r\n\r\nEnabled = false\r\nEmpty = \r\n";

    const UNREAL: &str = "[ServerSettings]\n; How many players.\nMaxPlayers=40\n\nPVPEnabled=False\n[/Script/ShooterGame.ShooterGameMode]\nPerLevelStatsMultiplier_Player[0]=1.5\nConfigOverrideItemMaxQuantity=(ItemClassString=\"A\",Quantity=(MaxItemQuantity=10))\nConfigOverrideItemMaxQuantity=(ItemClassString=\"B\",Quantity=(MaxItemQuantity=20))\n";

    #[test]
    fn parses_bepinex_metadata() {
        let s = parse(Cfg, SAMPLE);
        assert_eq!(s.len(), 2);
        let e = &s[0].entries[0];
        assert_eq!((e.key.as_str(), e.value.as_str(), e.kind.as_str()), ("Enabled", "true", "Boolean"));
        assert_eq!(e.description, "Turns it on.\nSecond line.");
        assert_eq!(e.default.as_deref(), Some("true"));
        let r = &s[0].entries[1];
        assert_eq!((r.min, r.max), (Some(1.0), Some(50.0)));
        let l = &s[1].entries[0];
        assert!(l.flags);
        assert_eq!(l.options.len(), 8);
        assert_eq!(s[1].entries[2].value, "");
        assert_eq!(get(Cfg, SAMPLE, "Logging.Console", "Enabled").as_deref(), Some("false"));
    }

    #[test]
    fn writes_only_the_values() {
        let changed = set(Cfg, SAMPLE, &[("Logging.Console".into(), "Enabled".into(), "true".into()), ("General".into(), "Range".into(), "20".into())]);
        assert_eq!(get(Cfg, &changed, "Logging.Console", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(Cfg, &changed, "General", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(Cfg, &changed, "General", "Range").as_deref(), Some("20"));
        assert_eq!(changed.len(), SAMPLE.len() - 3);
        assert!(changed.contains("Range = 20\r\n"));
        assert_eq!(set(Cfg, SAMPLE, &[]), SAMPLE);
    }

    #[test]
    fn upsert_adds_missing_settings_and_sections() {
        let c = |s: &str, k: &str, v: &str| (s.to_string(), k.to_string(), v.to_string());
        let out = upsert(Cfg, SAMPLE, &[c("General", "Range", "30"), c("General", "Speed", "2"), c("General", "Size", "3"), c("New", "On", "true"), c("Logging.Console", "Extra", "x")]);
        assert_eq!(get(Cfg, &out, "General", "Range").as_deref(), Some("30"));
        assert_eq!(get(Cfg, &out, "General", "Speed").as_deref(), Some("2"));
        assert_eq!(get(Cfg, &out, "New", "On").as_deref(), Some("true"));
        assert_eq!(get(Cfg, &out, "Logging.Console", "Extra").as_deref(), Some("x"));
        assert_eq!(get(Cfg, &out, "Logging.Console", "LogLevels").as_deref(), Some("Fatal, Error"));
        assert!(out.contains("Range = 30\r\nSpeed = 2\r\nSize = 3\r\n\r\n[Logging.Console]"), "{out}");
        assert!(out.ends_with("Empty = \r\nExtra = x\r\n\r\n[New]\r\nOn = true\r\n"), "{out}");
        assert_eq!(upsert(Cfg, SAMPLE, &[c("General", "Range", "12.5")]), SAMPLE);
        assert_eq!(upsert(Cfg, "[A]\nb = 1", &[c("A", "c", "2")]), "[A]\nb = 1\nc = 2\n");
        assert_eq!(get(Cfg, &upsert(Cfg, "", &[c("A", "b", "1")]), "A", "b").as_deref(), Some("1"));
    }

    #[test]
    fn remove_drops_a_setting_with_its_comments() {
        let k = |s: &str, k: &str| (s.to_string(), k.to_string());
        let out = remove(Cfg, SAMPLE, &[k("General", "Range"), k("Logging.Console", "Enabled"), k("General", "Missing")]);
        assert!(out.contains("Enabled = true\r\n\r\n[Logging.Console]"), "{out}");
        assert!(!out.contains("How far") && !out.contains("Range"), "{out}");
        assert!(out.ends_with("LogLevels = Fatal, Error\r\n\r\nEmpty = \r\n"), "{out}");
        assert_eq!(get(Cfg, &out, "General", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(Cfg, &out, "Logging.Console", "Enabled"), None);
        assert!(out.starts_with("## Settings file was created by plugin X v1.0\r\n## Plugin GUID: x\r\n\r\n[General]"), "{out}");
        assert_eq!(remove(Cfg, SAMPLE, &[]), SAMPLE);
        assert_eq!(remove(Cfg, "[A]\nb = 1\n# Default value: 2\nc = 3", &[k("A", "c")]), "[A]\nb = 1\n");
    }

    #[test]
    fn pick_keeps_only_the_settings_named() {
        let k = |l: &[(&str, &str)]| l.iter().map(|(s, k)| (s.to_string(), k.to_string())).collect::<HashSet<_>>();
        assert_eq!(pick(Cfg, SAMPLE, &k(&[("General", "Range"), ("Logging.Console", "Empty")])).as_deref(), Some("[General]\nRange=12.5\n[Logging.Console]\nEmpty=\n"));
        assert_eq!(pick(Cfg, SAMPLE, &k(&[("Logging.Console", "Enabled")])).as_deref(), Some("[Logging.Console]\nEnabled=false\n"));
        assert_eq!(pick(Cfg, "\u{feff}[A]\nItem #2 = x\n", &k(&[("A", "Item #2")])).as_deref(), Some("[A]\nItem #2=x\n"));
        assert_eq!(pick(Cfg, "[A]\nb = 1\nfree text\n", &k(&[])), None);
        assert_eq!(pick(Cfg, "b = 1\n[A]\nc = 2\n", &k(&[])), None);
    }

    #[test]
    fn unreal_ini_comments_repeats_and_spacing() {
        let s = parse(Ini, UNREAL);
        assert_eq!(s[0].entries[0].description, "How many players.");
        assert_eq!(s[0].entries[1].description, "");
        let game = &s[1].entries;
        assert_eq!(game.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["PerLevelStatsMultiplier_Player[0]", "ConfigOverrideItemMaxQuantity", "ConfigOverrideItemMaxQuantity#2"]);
        assert_eq!(game[1].value, "(ItemClassString=\"A\",Quantity=(MaxItemQuantity=10))");

        let mode = "/Script/ShooterGame.ShooterGameMode";
        let out = set(Ini, UNREAL, &[(mode.into(), "ConfigOverrideItemMaxQuantity#2".into(), "(x)".into()), ("ServerSettings".into(), "MaxPlayers".into(), "10".into())]);
        assert!(out.contains("MaxPlayers=10\n"), "{out}");
        assert!(out.contains("MaxItemQuantity=10))\nConfigOverrideItemMaxQuantity=(x)\n"), "{out}");

        let out = upsert(Ini, UNREAL, &[("ServerSettings".into(), "ServerName".into(), "Mine".into())]);
        assert!(out.contains("PVPEnabled=False\nServerName=Mine\n["), "{out}");
        let out = remove(Ini, UNREAL, &[("ServerSettings".into(), "MaxPlayers".into())]);
        assert!(out.starts_with("[ServerSettings]\nPVPEnabled=False\n"), "{out}");
        assert_eq!(Dialect::of("Saved/Config/WindowsServer/Game.INI"), Some(Ini));
        assert_eq!(Dialect::of("a.json"), None);
    }
}
