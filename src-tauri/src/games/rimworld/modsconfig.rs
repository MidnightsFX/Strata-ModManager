//! Reads and writes the game's `Config/ModsConfig.xml`, the list of active mods in load order.

use crate::util::{write_atomic, xml_escape, Ctx, Res};
use roxmltree::Document;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ModsConfig {
    pub version: Option<String>,
    pub active: Vec<String>,
    pub known_expansions: Vec<String>,
}

pub fn path_in(save_data_dir: &Path) -> PathBuf {
    save_data_dir.join("Config").join("ModsConfig.xml")
}

pub fn parse(xml: &str) -> Res<ModsConfig> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ctx(|| "ModsConfig.xml is not valid XML".into())?;
    let root = doc.root_element();
    let list = |name: &str| -> Vec<String> {
        root.children()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(name))
            .map(|l| {
                l.children()
                    .filter(|n| n.is_element())
                    .filter_map(|n| n.text())
                    .map(|t| t.trim().to_lowercase())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    let version = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("version"))
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string());
    Ok(ModsConfig { version, active: list("activeMods"), known_expansions: list("knownExpansions") })
}

pub fn read(path: &Path) -> Res<ModsConfig> {
    let text = fs::read_to_string(path).ctx(|| format!("Could not read {}", path.display()))?;
    parse(&text)
}

pub fn render(cfg: &ModsConfig) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ModsConfigData>\n");
    if let Some(v) = &cfg.version {
        s.push_str(&format!("  <version>{}</version>\n", xml_escape(v)));
    }
    let mut list = |name: &str, items: &[String]| {
        if items.is_empty() {
            s.push_str(&format!("  <{name} />\n"));
            return;
        }
        s.push_str(&format!("  <{name}>\n"));
        for id in items {
            s.push_str(&format!("    <li>{}</li>\n", xml_escape(id)));
        }
        s.push_str(&format!("  </{name}>\n"));
    };
    list("activeMods", &cfg.active);
    list("knownExpansions", &cfg.known_expansions);
    s.push_str("</ModsConfigData>\n");
    s
}

/// Writes the file. The first time this app replaces a file it did not write, the original
/// is kept next to it as `ModsConfig.xml.strata-original`.
pub fn write(path: &Path, cfg: &ModsConfig) -> Res<Option<PathBuf>> {
    let mut backup = None;
    if path.exists() {
        let original = path.with_file_name("ModsConfig.xml.strata-original");
        if !original.exists() {
            fs::copy(path, &original).ctx(|| format!("Could not back up {}", path.display()))?;
            backup = Some(original);
        }
    }
    write_atomic(path, render(cfg).as_bytes())?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let xml = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>
<ModsConfigData>
  <version>1.7.5005 rev1082</version>
  <activeMods>
    <li>brrainz.harmony</li>
    <li>Ludeon.RimWorld</li>
  </activeMods>
  <knownExpansions>
    <li>ludeon.rimworld.royalty</li>
  </knownExpansions>
</ModsConfigData>";
        let cfg = parse(xml).unwrap();
        assert_eq!(cfg.version.as_deref(), Some("1.7.5005 rev1082"));
        assert_eq!(cfg.active, vec!["brrainz.harmony", "ludeon.rimworld"]);
        assert_eq!(cfg.known_expansions, vec!["ludeon.rimworld.royalty"]);
        assert_eq!(parse(&render(&cfg)).unwrap(), cfg);
    }

    #[test]
    fn empty_lists() {
        let cfg = ModsConfig { version: None, active: vec![], known_expansions: vec![] };
        let back = parse(&render(&cfg)).unwrap();
        assert!(back.active.is_empty());
    }
}
