//! Parses a mod's `About/About.xml`.
//!
//! Lists that have a `...ByVersion` variant (`loadAfterByVersion`, `modDependenciesByVersion`,
//! `descriptionsByVersion`, ...) use the entry for the running game version when there is one,
//! and the plain list otherwise. That is what the game itself does.

use crate::common::mods::{Dependency, ModRef};
use crate::util::workshop_id_from;
use roxmltree::{Document, Node, ParsingOptions};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct About {
    pub package_id: String,
    pub name: String,
    pub authors: Vec<String>,
    pub description: String,
    pub url: Option<String>,
    pub mod_version: Option<String>,
    pub supported_versions: Vec<String>,
    pub dependencies: Vec<Dependency>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible_with: Vec<String>,
    pub mod_icon_path: Option<String>,
}

pub fn parse(xml: &str, game_version: &str) -> Result<About, String> {
    let xml = xml.trim_start_matches('\u{feff}');
    let opts = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    let doc = match Document::parse_with_options(xml, opts) {
        Ok(doc) => doc,
        Err(first_err) => {
            // The game's own XML reader is no more forgiving, but a stray `&` is the most
            // common mistake and costs nothing to repair.
            let fixed = escape_bare_ampersands(xml);
            return match Document::parse_with_options(&fixed, opts) {
                Ok(doc) => Ok(read(&doc, game_version)),
                Err(_) => Err(format!("About.xml is not valid XML: {first_err}")),
            };
        }
    };
    Ok(read(&doc, game_version))
}

fn read(doc: &Document, game_version: &str) -> About {
    let root = doc.root_element();
    let v_tag = format!("v{game_version}");

    let mut about = About {
        package_id: text_of(root, "packageId").unwrap_or_default(),
        name: text_of(root, "name").unwrap_or_default(),
        url: text_of(root, "url").filter(|s| !s.is_empty()),
        mod_version: text_of(root, "modVersion").filter(|s| !s.is_empty()),
        mod_icon_path: text_of(root, "modIconPath").filter(|s| !s.is_empty()),
        ..Default::default()
    };

    about.authors = match child(root, "authors") {
        Some(list) => li_texts(list),
        None => text_of(root, "author")
            .map(|a| a.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default(),
    };

    about.supported_versions = child(root, "supportedVersions").map(li_texts).unwrap_or_default();
    about.supported_versions.retain(|v| !v.is_empty());

    about.description = child(root, "descriptionsByVersion")
        .and_then(|d| child(d, &v_tag))
        .map(all_text)
        .or_else(|| child(root, "description").map(all_text))
        .unwrap_or_default()
        .trim()
        .to_string();

    let versioned = |base: &str| -> Option<Node> {
        child(root, &format!("{base}ByVersion"))
            .and_then(|by| child(by, &v_tag))
            .or_else(|| child(root, base))
    };

    let ids = |base: &str| -> Vec<String> {
        versioned(base).map(li_texts).unwrap_or_default().into_iter().map(|s| s.to_lowercase()).collect()
    };

    about.load_after = ids("loadAfter");
    about.load_after.extend(ids("forceLoadAfter"));
    about.load_before = ids("loadBefore");
    about.load_before.extend(ids("forceLoadBefore"));
    about.incompatible_with = ids("incompatibleWith");
    for list in [&mut about.load_after, &mut about.load_before, &mut about.incompatible_with] {
        list.retain(|s| !s.is_empty());
        dedup(list);
    }

    if let Some(deps) = versioned("modDependencies") {
        for li in elements(deps).filter(|n| is(*n, "li")) {
            let Some(id) = text_of(li, "packageId").map(|s| s.to_lowercase()).filter(|s| !s.is_empty()) else {
                continue;
            };
            if about.dependencies.iter().any(|d| d.key == id) {
                continue;
            }
            let steam_url = text_of(li, "steamWorkshopUrl");
            about.dependencies.push(Dependency {
                key: id,
                name: text_of(li, "displayName").filter(|s| !s.is_empty()),
                version: None,
                fetch: steam_url.as_deref().and_then(workshop_id_from).map(|w| ModRef::workshop(&w)),
                url: text_of(li, "downloadUrl").filter(|s| !s.is_empty()),
                alternatives: child(li, "alternativePackageIds")
                    .map(li_texts)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|s| s.to_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect(),
            });
        }
    }
    about
}

fn dedup(list: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    list.retain(|s| seen.insert(s.clone()));
}

fn is(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name().eq_ignore_ascii_case(name)
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(|n| n.is_element())
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    elements(node).find(|n| is(*n, name))
}

/// All text inside a node, comments excluded, so `<description>` with comments or CDATA reads whole.
fn all_text(node: Node) -> String {
    node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect()
}

fn text_of(node: Node, name: &str) -> Option<String> {
    child(node, name).map(|n| all_text(n).trim().to_string())
}

fn li_texts(list: Node) -> Vec<String> {
    elements(list).filter(|n| is(*n, "li")).map(|n| all_text(n).trim().to_string()).collect()
}

fn escape_bare_ampersands(xml: &str) -> String {
    let bytes = xml.as_bytes();
    let mut out = String::with_capacity(xml.len() + 16);
    let mut i = 0;
    while i < xml.len() {
        let c = xml[i..].chars().next().unwrap();
        if c == '&' {
            let rest = &bytes[i + 1..];
            let entity_len = rest.iter().take(12).position(|b| *b == b';');
            let is_entity = entity_len.is_some_and(|n| {
                n > 0 && rest[..n].iter().all(|b| b.is_ascii_alphanumeric() || *b == b'#')
            });
            out.push_str(if is_entity { "&" } else { "&amp;" });
        } else {
            out.push(c);
        }
        i += c.len_utf8();
    }
    out
}

/// Whether a mod that lists `supported` runs on `game_version` ("1.7").
pub fn supports(supported: &[String], game_version: &str) -> bool {
    supported.iter().any(|v| {
        let v = v.trim();
        v == game_version || v.strip_prefix(game_version).is_some_and(|rest| rest.starts_with('.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EBF: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>
<ModMetaData>
	<packageId>V1024.EBFramework</packageId>
	<name>Elite Bionics Framework</name>
	<author>Vectorial1024, Someone Else</author>
	<supportedVersions><li>1.7</li><li>1.6</li></supportedVersions>
	<modVersion IgnoreIfNoMatchingField=\"True\">6.0.11</modVersion>
	<description>Base &lt;desc&gt;</description>
	<descriptionsByVersion><v1.6>Old desc</v1.6></descriptionsByVersion>
	<modDependencies>
		<!-- a comment -->
		<li>
			<packageId>brrainz.harmony</packageId>
			<displayName>Harmony</displayName>
			<steamWorkshopUrl>steam://url/CommunityFilePage/2009463077</steamWorkshopUrl>
		</li>
	</modDependencies>
	<modDependenciesByVersion>
		<v1.0>
			<li><packageId>UnlimitedHugs.HugsLib</packageId></li>
		</v1.0>
	</modDependenciesByVersion>
	<loadAfter><li>Ludeon.RimWorld</li></loadAfter>
	<loadAfterByVersion><v1.7><li>Ludeon.RimWorld.Biotech</li></v1.7></loadAfterByVersion>
	<forceLoadAfter><li>brrainz.harmony</li></forceLoadAfter>
	<loadBefore><li>Some.Mod</li></loadBefore>
	<incompatibleWith><li>Bad.Mod</li><li>bad.mod</li></incompatibleWith>
</ModMetaData>";

    #[test]
    fn parses_fields_for_current_version() {
        let a = parse(EBF, "1.7").unwrap();
        assert_eq!(a.package_id, "V1024.EBFramework");
        assert_eq!(a.name, "Elite Bionics Framework");
        assert_eq!(a.authors, vec!["Vectorial1024", "Someone Else"]);
        assert_eq!(a.mod_version.as_deref(), Some("6.0.11"));
        assert_eq!(a.description, "Base <desc>");
        assert_eq!(a.dependencies.len(), 1);
        assert_eq!(a.dependencies[0].key, "brrainz.harmony");
        assert_eq!(a.dependencies[0].fetch.as_ref().and_then(ModRef::workshop_id), Some("2009463077"));
        // The 1.7 entry replaces the plain list; forceLoadAfter is added.
        assert_eq!(a.load_after, vec!["ludeon.rimworld.biotech", "brrainz.harmony"]);
        assert_eq!(a.load_before, vec!["some.mod"]);
        assert_eq!(a.incompatible_with, vec!["bad.mod"]);
        assert!(supports(&a.supported_versions, "1.7"));
    }

    #[test]
    fn uses_versioned_entries_for_old_version() {
        let a = parse(EBF, "1.0").unwrap();
        assert_eq!(a.dependencies[0].key, "unlimitedhugs.hugslib");
        assert_eq!(a.load_after, vec!["ludeon.rimworld", "brrainz.harmony"]);
        let a = parse(EBF, "1.6").unwrap();
        assert_eq!(a.description, "Old desc");
    }

    #[test]
    fn repairs_bare_ampersand() {
        let a = parse("<ModMetaData><name>Guns & Roses &amp; more</name><packageId>a.b</packageId></ModMetaData>", "1.7").unwrap();
        assert_eq!(a.name, "Guns & Roses & more");
    }

    #[test]
    fn version_matching() {
        let v = vec!["1.6".to_string(), "1.7.4000".to_string()];
        assert!(supports(&v, "1.7"));
        assert!(supports(&v, "1.6"));
        assert!(!supports(&v, "1.5"));
        assert!(!supports(&["1.10".to_string()], "1.1"));
    }
}
