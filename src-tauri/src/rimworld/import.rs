//! Reads mod lists from files other tools and the game write:
//! ModsConfig.xml, RimSort/RimPy XML exports, and save games (`.rws`).

use crate::profiles::ProfileEntry;
use crate::util::{Ctx, Res};
use roxmltree::{Document, Node};
use std::fs::File;
use std::io::Read;
use std::path::Path;

fn find<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.descendants().find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(name))
}

fn li_texts(list: Option<Node>) -> Vec<String> {
    list.map(|l| {
        l.children()
            .filter(|n| n.is_element())
            .map(|n| n.text().unwrap_or("").trim().to_string())
            .collect()
    })
    .unwrap_or_default()
}

/// Any XML holding a mod list: `<activeMods>` (ModsConfig, RimSort) or `<modIds>` (saves, RimPy).
pub fn entries_from_xml(xml: &str) -> Res<Vec<ProfileEntry>> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ctx(|| "Not a valid XML mod list".into())?;
    let root = doc.root_element();
    let ids = {
        let active = li_texts(find(root, "activeMods"));
        if active.is_empty() {
            li_texts(find(root, "modIds"))
        } else {
            active
        }
    };
    if ids.is_empty() {
        return Err("No mod list found in this file.".into());
    }
    let steam_ids = li_texts(find(root, "modSteamIds"));
    let names = li_texts(find(root, "modNames"));
    Ok(ids
        .into_iter()
        .enumerate()
        .filter(|(_, id)| !id.is_empty())
        .map(|(i, id)| ProfileEntry {
            id: id.to_lowercase(),
            workshop_id: steam_ids.get(i).filter(|s| !s.is_empty() && *s != "0").cloned(),
            name: names.get(i).filter(|s| !s.is_empty()).cloned(),
        })
        .collect())
}

/// A save's mod list sits in `<meta>` at the top; saves can be hundreds of MB, so only
/// the start of the file is read.
pub fn entries_from_save(path: &Path) -> Res<Vec<ProfileEntry>> {
    let mut buf = Vec::new();
    File::open(path)
        .ctx(|| format!("Could not open {}", path.display()))?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let start = text.find("<meta>").ok_or("This save has no <meta> section.")?;
    let end = text[start..].find("</meta>").ok_or("This save's <meta> section is cut off.")? + start + "</meta>".len();
    entries_from_xml(&text[start..end])
}

pub fn entries_from_file(path: &Path) -> Res<Vec<ProfileEntry>> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "rws" {
        return entries_from_save(path);
    }
    let text = std::fs::read_to_string(path).ctx(|| format!("Could not read {}", path.display()))?;
    entries_from_xml(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_save_meta() {
        let xml = "<meta><gameVersion>1.7</gameVersion>
            <modIds><li>brrainz.harmony</li><li>Ludeon.RimWorld</li></modIds>
            <modSteamIds><li>2009463077</li><li>0</li></modSteamIds>
            <modNames><li>Harmony</li><li>Core</li></modNames></meta>";
        let e = entries_from_xml(xml).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].workshop_id.as_deref(), Some("2009463077"));
        assert_eq!(e[1].id, "ludeon.rimworld");
        assert_eq!(e[1].workshop_id, None);
        assert_eq!(e[1].name.as_deref(), Some("Core"));
    }

    #[test]
    fn reads_modsconfig() {
        let e = entries_from_xml("<ModsConfigData><activeMods><li>a.b</li></activeMods></ModsConfigData>").unwrap();
        assert_eq!(e[0].id, "a.b");
        assert!(entries_from_xml("<x/>").is_err());
    }
}
