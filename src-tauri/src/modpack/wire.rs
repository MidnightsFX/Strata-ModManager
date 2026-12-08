//! Definitions as Strata Mod Host stores them: format 1 names Thunderstore-style packages and
//! Nexus mods, format 2 every kind of mod, a load order and the game's environment. Both are
//! documented in Mod Host's `docs/api.md`.

use super::{ConfigRef, Definition, Kind, PackMod, PackSource, NEXUS};
use crate::util::Res;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct V1 {
    #[serde(default)]
    format: u32,
    community: String,
    #[serde(default)]
    sources: Vec<PackSource>,
    #[serde(default)]
    mods: Vec<V1Mod>,
    #[serde(default)]
    config: Vec<ConfigRef>,
}

#[derive(Serialize, Deserialize)]
struct V1Mod {
    source: String,
    /// `Owner-Name`; for Nexus Mods, the folder the mod is installed in.
    name: String,
    version: String,
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mod_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file_id: Option<u64>,
}

/// Format 2, which is also how Strata stores a definition (with each Nexus mod's folder).
#[derive(Serialize, Deserialize)]
pub(super) struct V2 {
    format: u32,
    community: String,
    #[serde(default)]
    ordered: bool,
    #[serde(default)]
    environment: BTreeMap<String, String>,
    #[serde(default)]
    sources: Vec<PackSource>,
    #[serde(default)]
    mods: Vec<PackMod>,
    #[serde(default)]
    config: Vec<ConfigRef>,
}

/// Format 1 holds only the longest version Mod Host takes in it.
const V1_VERSION: usize = 32;

impl TryFrom<Value> for Definition {
    type Error = String;

    fn try_from(v: Value) -> Result<Self, String> {
        match v.get("format").map(Value::as_u64) {
            None | Some(Some(0 | 1)) => serde_json::from_value::<V1>(v).map(Definition::from).map_err(|e| e.to_string()),
            Some(Some(2)) => serde_json::from_value::<V2>(v).map(Definition::from).map_err(|e| e.to_string()),
            Some(Some(n)) => Err(format!("This modpack uses format {n}; update Strata to follow it.")),
            Some(None) => Err("The modpack's format is not a number.".into()),
        }
    }
}

impl From<V1> for Definition {
    fn from(d: V1) -> Self {
        let mods = d
            .mods
            .into_iter()
            .map(|m| {
                if m.source == NEXUS {
                    let id = m.mod_id.map(|i| i.to_string()).unwrap_or_default();
                    PackMod { source: m.source, id, version: m.version, enabled: m.enabled, file: m.file_id.map(|i| i.to_string()), name: m.display_name, folder: Some(m.name), ..Default::default() }
                } else {
                    PackMod { source: m.source, id: m.name, version: m.version, enabled: m.enabled, name: m.display_name, ..Default::default() }
                }
            })
            .collect();
        Definition { community: d.community, sources: d.sources, mods, config: d.config, ..Default::default() }
    }
}

impl From<V2> for Definition {
    fn from(d: V2) -> Self {
        Definition { community: d.community, ordered: d.ordered, environment: d.environment, sources: d.sources, mods: d.mods, config: d.config }
    }
}

impl From<Definition> for V2 {
    fn from(d: Definition) -> Self {
        V2 { format: 2, community: d.community, ordered: d.ordered, environment: d.environment, sources: d.sources, mods: d.mods, config: d.config }
    }
}

fn canonical_number(s: &str) -> Option<u64> {
    s.parse().ok().filter(|n: &u64| n.to_string() == s)
}

impl Definition {
    /// The definition in format 1, when that format can hold it.
    fn to_v1(&self) -> Option<V1> {
        if self.ordered || !self.environment.is_empty() {
            return None;
        }
        let mut mods = Vec::new();
        for m in &self.mods {
            if m.slot.is_some() || m.url.is_some() || m.version.len() > V1_VERSION {
                return None;
            }
            let (name, mod_id, file_id) = match m.source.as_str() {
                NEXUS => (m.folder.clone()?, Some(canonical_number(&m.id)?), Some(canonical_number(m.file.as_deref()?)?)),
                _ if m.kind() == Kind::Package && m.file.is_none() => (m.id.clone(), None, None),
                _ => return None,
            };
            mods.push(V1Mod { source: m.source.clone(), name, version: m.version.clone(), enabled: m.enabled, display_name: m.name.clone(), mod_id, file_id });
        }
        Some(V1 { format: 1, community: self.community.clone(), sources: self.sources.clone(), mods, config: self.config.clone() })
    }

    /// The oldest format that holds the definition, so older Strata builds can follow it.
    pub fn lowest_format(&self) -> u32 {
        if self.to_v1().is_some() {
            1
        } else {
            2
        }
    }

    /// The definition as a server stores it, in `format`.
    pub fn to_wire(&self, format: u32) -> Res<Value> {
        let v = match format {
            1 => serde_json::to_value(self.to_v1().ok_or("This modpack needs a newer format than 1.")?),
            2 => {
                let mut d = V2::from(self.clone());
                d.mods.iter_mut().for_each(|m| m.folder = None);
                serde_json::to_value(d)
            }
            n => return Err(format!("Strata cannot write format {n}.")),
        };
        v.map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1_PACK: &str = r#"{"format":1,"community":"valheim","sources":[{"id":"ours","name":"Ours","listing_url":"https://o.example/c/valheim/api/v1/package-listing-index/","api_base":"https://o.example"}],"mods":[{"source":"thunderstore","name":"denikson-BepInExPack_Valheim","version":"5.4.2360","enabled":true},{"source":"ours","name":"Team-Thing","version":"1.0.0","enabled":false,"display_name":"Team Thing"},{"source":"nexus","name":"BetterUI","version":"2.1","enabled":true,"display_name":"Better UI","mod_id":189,"file_id":4511}],"config":[{"path":"BepInEx/config/BepInEx.cfg","sha256":"3d460196bb8f993fc71048efc6d1bbc21b5364eefac778df61955138c83cc677","size":5592}]}"#;

    fn read(json: &str) -> Res<Definition> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    #[test]
    fn format_1_reads_and_writes_back_unchanged() {
        let d = read(V1_PACK).unwrap();
        assert_eq!(d.mods.iter().map(PackMod::key).collect::<Vec<_>>(), ["denikson-bepinexpack_valheim", "team-thing", "nexus:189"]);
        assert_eq!((d.mods[2].id.as_str(), d.mods[2].file.as_deref(), d.mods[2].folder.as_deref(), d.mods[2].label()), ("189", Some("4511"), Some("BetterUI"), "Better UI"));
        assert_eq!(d.lowest_format(), 1);
        assert_eq!(d.to_wire(1).unwrap(), serde_json::from_str::<Value>(V1_PACK).unwrap());
    }

    #[test]
    fn what_strata_stores_reads_back_the_same() {
        let d = read(V1_PACK).unwrap();
        let stored = serde_json::to_string(&d).unwrap();
        assert!(stored.starts_with(r#"{"format":2,"#) && stored.contains(r#""folder":"BetterUI""#));
        assert_eq!(read(&stored).unwrap(), d);
        // An empty base, as a link that never applied a revision stores it.
        assert_eq!(read(r#"{"format":0,"community":"","sources":[],"mods":[],"config":[]}"#).unwrap(), Definition::default());
    }

    #[test]
    fn format_2_carries_what_format_1_cannot() {
        let d = read(V1_PACK).unwrap();
        let wire = d.to_wire(2).unwrap();
        assert!(wire["mods"].as_array().unwrap().iter().all(|m| m.get("folder").is_none()));
        let back = read(&wire.to_string()).unwrap();
        assert_eq!(back.mods.iter().map(PackMod::key).collect::<Vec<_>>(), d.mods.iter().map(PackMod::key).collect::<Vec<_>>());
        // Without the Nexus folder, format 1 cannot name the mod.
        assert_eq!(back.lowest_format(), 2);

        let conan = read(r#"{"format":2,"community":"conan-exiles","ordered":true,"environment":{"edition":"enhanced"},"mods":[{"source":"workshop","id":"3720915336","version":"1733500000","enabled":true,"name":"Stacksize Plus"}],"config":[]}"#).unwrap();
        assert_eq!((conan.ordered, conan.mods[0].key(), conan.mods[0].kind()), (true, "workshop:3720915336".to_string(), Kind::Workshop));
        assert_eq!(conan.lowest_format(), 2);
        assert!(conan.to_wire(1).is_err());

        let mut long = read(V1_PACK).unwrap();
        long.mods[0].version = "x".repeat(40);
        assert_eq!(long.lowest_format(), 2);
    }

    #[test]
    fn keys_follow_the_kind() {
        let m = |source: &str, id: &str| PackMod { source: source.into(), id: id.into(), ..Default::default() };
        let keys: Vec<String> = [m("thunderstore", "O-A"), m("ours", "Team-Thing"), m("nexus", "92"), m("workshop", "818773962"), m("curseforge", "238222"), m("modrinth", "AANobbMI"), m("official", "Ludeon.RimWorld.Royalty")].iter().map(PackMod::key).collect();
        assert_eq!(keys, ["o-a", "team-thing", "nexus:92", "workshop:818773962", "curseforge:238222", "modrinth:AANobbMI", "official:ludeon.rimworld.royalty"]);
    }

    #[test]
    fn newer_formats_ask_for_an_update() {
        assert_eq!(read(r#"{"format":3,"community":"valheim"}"#).unwrap_err().split(" at line").next(), Some("This modpack uses format 3; update Strata to follow it."));
    }
}
