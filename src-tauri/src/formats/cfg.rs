//! BepInEx `.cfg` files. Parsed with the descriptions, types, defaults and allowed values
//! BepInEx writes above each setting; written back by changing only the value lines.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Default, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "CfgEntry")]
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
#[ts(export, rename = "CfgSection")]
pub struct Section {
    pub name: String,
    pub entries: Vec<Entry>,
}

fn section_name(line: &str) -> Option<&str> {
    let t = line.trim();
    (t.starts_with('[') && t.ends_with(']') && t.len() > 2).then(|| &t[1..t.len() - 1])
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.trim()))
}

pub fn parse(text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut pending = Entry::default();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim();
        if let Some(name) = section_name(line) {
            out.push(Section { name: name.to_string(), entries: vec![] });
            pending = Entry::default();
        } else if let Some(d) = line.strip_prefix("##") {
            if !pending.description.is_empty() {
                pending.description.push('\n');
            }
            pending.description.push_str(d.trim());
        } else if let Some(c) = line.strip_prefix('#') {
            let c = c.trim();
            if let Some(v) = c.strip_prefix("Setting type:") {
                pending.kind = v.trim().to_string();
            } else if let Some(v) = c.strip_prefix("Default value:") {
                pending.default = Some(v.trim().to_string());
            } else if let Some(v) = c.strip_prefix("Acceptable values:") {
                pending.options = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            } else if let Some(v) = c.strip_prefix("Acceptable value range: From") {
                if let Some((a, b)) = v.split_once(" to ") {
                    pending.min = a.trim().parse().ok();
                    pending.max = b.trim().parse().ok();
                }
            } else if c.starts_with("Multiple values can be set at the same time") {
                pending.flags = true;
            }
        } else if let Some((k, v)) = key_value(line) {
            if out.is_empty() {
                out.push(Section::default());
            }
            let mut e = std::mem::take(&mut pending);
            e.key = k.to_string();
            e.value = v.to_string();
            out.last_mut().unwrap().entries.push(e);
        }
    }
    out
}

pub fn get(text: &str, section: &str, key: &str) -> Option<String> {
    parse(text).into_iter().find(|s| s.name == section)?.entries.into_iter().find(|e| e.key == key).map(|e| e.value)
}

/// The text with each (section, key) given a new value. Lines, comments and line endings are
/// kept; a setting that is not in the file is left out (BepInEx adds it on the next start).
pub fn set(text: &str, changes: &[(String, String, String)]) -> String {
    let mut section = String::new();
    let mut out = String::with_capacity(text.len() + 64);
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        let body = raw.trim_end_matches(['\n', '\r']);
        let ending = &raw[body.len()..];
        let clean = if i == 0 { body.trim_start_matches('\u{feff}') } else { body };
        if let Some(name) = section_name(clean) {
            section = name.to_string();
        } else if let Some((k, _)) = key_value(clean) {
            if let Some((_, _, v)) = changes.iter().find(|(s, key, _)| *s == section && key == k) {
                let bom = if i == 0 && body.starts_with('\u{feff}') { "\u{feff}" } else { "" };
                out.push_str(&format!("{bom}{k} = {}{ending}", v.replace(['\r', '\n'], " ")));
                continue;
            }
        }
        out.push_str(raw);
    }
    out
}

/// Every setting by (section, key).
pub fn entries(text: &str) -> std::collections::HashMap<(String, String), Entry> {
    parse(text).into_iter().flat_map(|s| s.entries.into_iter().map(move |e| ((s.name.clone(), e.key.clone()), e))).collect()
}

/// Like `set`, but a setting missing from the file is added after the last setting of its
/// section, and a missing section at the end of the file.
pub fn upsert(text: &str, changes: &[(String, String, String)]) -> String {
    let have = entries(text);
    let missing: Vec<&(String, String, String)> = changes.iter().filter(|(s, k, _)| !s.is_empty() && !have.contains_key(&(s.clone(), k.clone()))).collect();
    let updated = set(text, changes);
    if missing.is_empty() {
        return updated;
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let line = |k: &str, v: &str| format!("{k} = {}{nl}", v.replace(['\r', '\n'], " "));
    let mut lines: Vec<String> = updated.split_inclusive('\n').map(str::to_string).collect();
    if let Some(last) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
        last.push_str(nl);
    }
    let mut ends: Vec<(String, usize)> = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let clean = raw.trim_end_matches(['\n', '\r']).trim_start_matches('\u{feff}');
        if let Some(name) = section_name(clean) {
            ends.push((name.to_string(), i + 1));
        } else if let (Some(_), Some(end)) = (key_value(clean), ends.last_mut()) {
            end.1 = i + 1;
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
/// lines right above it (its description, type and default) and the blank line after it.
pub fn remove(text: &str, keys: &[(String, String)]) -> String {
    let mut section = String::new();
    let mut out = String::with_capacity(text.len());
    let mut held = String::new();
    let mut dropped = false;
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        let body = raw.trim_end_matches(['\n', '\r']);
        let clean = if i == 0 { body.trim_start_matches('\u{feff}') } else { body };
        if clean.trim().starts_with('#') {
            held.push_str(raw);
            continue;
        }
        if let Some((k, _)) = key_value(clean) {
            if keys.iter().any(|(s, key)| *s == section && key == k) {
                held.clear();
                dropped = true;
                continue;
            }
        } else if let Some(name) = section_name(clean) {
            section = name.to_string();
        } else if dropped && held.is_empty() && clean.trim().is_empty() {
            dropped = false;
            continue;
        }
        dropped = false;
        out.push_str(&held);
        held.clear();
        out.push_str(raw);
    }
    out + &held
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "## Settings file was created by plugin X v1.0\r\n## Plugin GUID: x\r\n\r\n[General]\r\n\r\n## Turns it on.\r\n## Second line.\r\n# Setting type: Boolean\r\n# Default value: true\r\nEnabled = true\r\n\r\n## How far.\r\n# Setting type: Single\r\n# Default value: 10\r\n# Acceptable value range: From 1 to 50\r\nRange = 12.5\r\n\r\n[Logging.Console]\r\n\r\n# Setting type: LogLevel\r\n# Default value: Fatal, Error, Warning, Message, Info\r\n# Acceptable values: None, Fatal, Error, Warning, Message, Info, Debug, All\r\n# Multiple values can be set at the same time by separating them with , (e.g. Debug, Warning)\r\nLogLevels = Fatal, Error\r\n\r\nEnabled = false\r\nEmpty = \r\n";

    #[test]
    fn parses_bepinex_metadata() {
        let s = parse(SAMPLE);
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
        assert_eq!(get(SAMPLE, "Logging.Console", "Enabled").as_deref(), Some("false"));
    }

    #[test]
    fn writes_only_the_values() {
        let changed = set(SAMPLE, &[("Logging.Console".into(), "Enabled".into(), "true".into()), ("General".into(), "Range".into(), "20".into())]);
        assert_eq!(get(&changed, "Logging.Console", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(&changed, "General", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(&changed, "General", "Range").as_deref(), Some("20"));
        assert_eq!(changed.len(), SAMPLE.len() - 3);
        assert!(changed.contains("Range = 20\r\n"));
        assert_eq!(set(SAMPLE, &[]), SAMPLE);
    }

    #[test]
    fn upsert_adds_missing_settings_and_sections() {
        let c = |s: &str, k: &str, v: &str| (s.to_string(), k.to_string(), v.to_string());
        let out = upsert(SAMPLE, &[c("General", "Range", "30"), c("General", "Speed", "2"), c("General", "Size", "3"), c("New", "On", "true"), c("Logging.Console", "Extra", "x")]);
        assert_eq!(get(&out, "General", "Range").as_deref(), Some("30"));
        assert_eq!(get(&out, "General", "Speed").as_deref(), Some("2"));
        assert_eq!(get(&out, "New", "On").as_deref(), Some("true"));
        assert_eq!(get(&out, "Logging.Console", "Extra").as_deref(), Some("x"));
        assert_eq!(get(&out, "Logging.Console", "LogLevels").as_deref(), Some("Fatal, Error"));
        assert!(out.contains("Range = 30\r\nSpeed = 2\r\nSize = 3\r\n\r\n[Logging.Console]"), "{out}");
        assert!(out.ends_with("Empty = \r\nExtra = x\r\n\r\n[New]\r\nOn = true\r\n"), "{out}");
        assert_eq!(upsert(SAMPLE, &[c("General", "Range", "12.5")]), SAMPLE);
        assert_eq!(upsert("[A]\nb = 1", &[c("A", "c", "2")]), "[A]\nb = 1\nc = 2\n");
        assert_eq!(get(&upsert("", &[c("A", "b", "1")]), "A", "b").as_deref(), Some("1"));
    }

    #[test]
    fn remove_drops_a_setting_with_its_comments() {
        let k = |s: &str, k: &str| (s.to_string(), k.to_string());
        let out = remove(SAMPLE, &[k("General", "Range"), k("Logging.Console", "Enabled"), k("General", "Missing")]);
        assert!(out.contains("Enabled = true\r\n\r\n[Logging.Console]"), "{out}");
        assert!(!out.contains("How far") && !out.contains("Range"), "{out}");
        assert!(out.ends_with("LogLevels = Fatal, Error\r\n\r\nEmpty = \r\n"), "{out}");
        assert_eq!(get(&out, "General", "Enabled").as_deref(), Some("true"));
        assert_eq!(get(&out, "Logging.Console", "Enabled"), None);
        assert!(out.starts_with("## Settings file was created by plugin X v1.0\r\n## Plugin GUID: x\r\n\r\n[General]"), "{out}");
        assert_eq!(remove(SAMPLE, &[]), SAMPLE);
        assert_eq!(remove("[A]\nb = 1\n# Default value: 2\nc = 3", &[k("A", "c")]), "[A]\nb = 1\n");
    }
}
