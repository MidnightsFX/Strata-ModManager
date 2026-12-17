//! Load order rules beyond what mods declare in About.xml.
//!
//! Community rules come from RimSort's Community Rules Database (CC0), which this app ships a
//! copy of and can refresh from GitHub. User rules use the same file format, so a RimSort
//! `userRules.json` can be dropped in as is.

use crate::util::{now, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const COMMUNITY_URL: &str =
    "https://raw.githubusercontent.com/RimSort/Community-Rules-Database/main/communityRules.json";
const BUNDLED: &str = include_str!("../../../data/communityRules.json");

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RulesFile {
    #[serde(default)]
    pub timestamp: i64,
    #[serde(default)]
    pub rules: BTreeMap<String, RawRule>,
}

/// One mod's entry in a rules file. Targets map to notes (`name`, `comment`) we only keep.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RawRule {
    #[serde(rename = "loadAfter", skip_serializing_if = "BTreeMap::is_empty")]
    pub load_after: BTreeMap<String, Value>,
    #[serde(rename = "loadBefore", skip_serializing_if = "BTreeMap::is_empty")]
    pub load_before: BTreeMap<String, Value>,
    #[serde(rename = "incompatibleWith", skip_serializing_if = "BTreeMap::is_empty")]
    pub incompatible_with: BTreeMap<String, Value>,
    #[serde(rename = "loadTop", skip_serializing_if = "Option::is_none")]
    pub load_top: Option<Value>,
    #[serde(rename = "loadBottom", skip_serializing_if = "Option::is_none")]
    pub load_bottom: Option<Value>,
}

fn flag(v: &Option<Value>) -> bool {
    v.as_ref().and_then(|v| v.get("value")).and_then(Value::as_bool).unwrap_or(false)
}

/// A compiled rule: lowercase ids only.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible_with: Vec<String>,
    pub load_top: bool,
    pub load_bottom: bool,
}

impl Rule {
    pub fn is_empty(&self) -> bool {
        self.load_after.is_empty()
            && self.load_before.is_empty()
            && self.incompatible_with.is_empty()
            && !self.load_top
            && !self.load_bottom
    }
}

fn compile(file: &RulesFile) -> HashMap<String, Rule> {
    let lower = |m: &BTreeMap<String, Value>| m.keys().map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
    file.rules
        .iter()
        .map(|(id, r)| {
            (
                id.trim().to_lowercase(),
                Rule {
                    load_after: lower(&r.load_after),
                    load_before: lower(&r.load_before),
                    incompatible_with: lower(&r.incompatible_with),
                    load_top: flag(&r.load_top),
                    load_bottom: flag(&r.load_bottom),
                },
            )
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct Rules {
    pub community: HashMap<String, Rule>,
    pub user: HashMap<String, Rule>,
    pub community_timestamp: i64,
    pub community_from_download: bool,
    pub use_community: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesInfo {
    pub community_count: usize,
    pub community_timestamp: i64,
    pub community_from_download: bool,
    pub user_count: usize,
    pub use_community: bool,
}

impl Rules {
    pub fn info(&self) -> RulesInfo {
        RulesInfo {
            community_count: self.community.len(),
            community_timestamp: self.community_timestamp,
            community_from_download: self.community_from_download,
            user_count: self.user.len(),
            use_community: self.use_community,
        }
    }

    /// Community rules for a mod, or none when they are switched off.
    pub fn community(&self, id: &str) -> Option<&Rule> {
        if self.use_community {
            self.community.get(id)
        } else {
            None
        }
    }
}

fn community_cache(dir: &Path) -> PathBuf {
    dir.join("communityRules.json")
}

pub fn user_rules_path(dir: &Path) -> PathBuf {
    dir.join("userRules.json")
}

/// Loads the newer of the shipped and the downloaded community rules, plus the user's rules.
pub fn load(dir: &Path, use_community: bool) -> Rules {
    let bundled: RulesFile = serde_json::from_str(BUNDLED).unwrap_or_default();
    let downloaded: Option<RulesFile> = read_json(&community_cache(dir)).ok();
    let (community, from_download) = match downloaded {
        Some(d) if d.timestamp >= bundled.timestamp => (d, true),
        _ => (bundled, false),
    };
    let user: RulesFile = read_json(&user_rules_path(dir)).unwrap_or_default();
    Rules {
        community: compile(&community),
        user: compile(&user),
        community_timestamp: community.timestamp,
        community_from_download: from_download,
        use_community,
    }
}

/// Fetches the latest community rules and stores them next to the settings.
pub fn download_community(dir: &Path) -> Res<()> {
    let text = crate::steam::webapi::get_text(COMMUNITY_URL)?;
    let parsed: RulesFile = serde_json::from_str(&text).map_err(|e| format!("The downloaded rules are not valid: {e}"))?;
    if parsed.rules.is_empty() {
        return Err("The downloaded rules file is empty.".into());
    }
    crate::util::write_atomic(&community_cache(dir), text.as_bytes())
}

/// Replaces the user's rule for one mod; an empty rule removes it.
pub fn save_user_rule(dir: &Path, id: &str, rule: &Rule) -> Res<()> {
    let path = user_rules_path(dir);
    let mut file: RulesFile = read_json(&path).unwrap_or_default();
    let id = id.to_lowercase();
    file.rules.retain(|k, _| k.to_lowercase() != id);
    if !rule.is_empty() {
        let note = |_: &String| serde_json::json!({ "name": [] });
        let map = |ids: &Vec<String>| ids.iter().map(|i| (i.to_lowercase(), note(i))).collect::<BTreeMap<_, _>>();
        file.rules.insert(
            id,
            RawRule {
                load_after: map(&rule.load_after),
                load_before: map(&rule.load_before),
                incompatible_with: map(&rule.incompatible_with),
                load_top: rule.load_top.then(|| serde_json::json!({ "value": true })),
                load_bottom: rule.load_bottom.then(|| serde_json::json!({ "value": true })),
            },
        );
    }
    file.timestamp = now();
    write_json(&path, &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_rules_parse() {
        let file: RulesFile = serde_json::from_str(BUNDLED).unwrap();
        let rules = compile(&file);
        assert!(rules.len() > 500);
        // Keys are lowercased, e.g. "MOFSLBLECN209.rimfacehforhfacialhstuffh1v0".
        assert!(rules.keys().all(|k| *k == k.to_lowercase()));
        assert!(rules.values().any(|r| r.load_bottom));
    }
}
