//! BepInEx `.cfg` files. Parsed with the descriptions, types, defaults and allowed values
//! BepInEx writes above each setting; written back by changing only the value lines.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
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
}
