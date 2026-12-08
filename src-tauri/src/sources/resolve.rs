//! Works out what installing a package brings with it: its dependencies, and updates of
//! installed mods that are older than a dependency needs.

use super::index::{version_key, Index};
use super::pending::Pending;
use super::search::Have;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "PlanReason")]
pub enum Reason {
    Requested,
    Dependency,
    Update,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanItem {
    pub full_name: String,
    /// What to call it, for a source whose `full_name` is an id.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    pub version: String,
    pub source: String,
    pub url: String,
    pub size: u64,
    pub reason: Reason,
    /// The version installed now, when this replaces it.
    pub replaces: Option<String>,
}

#[derive(Debug, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Plan {
    pub items: Vec<PlanItem>,
    /// Dependencies no source has.
    pub missing: Vec<String>,
    /// Files only the user can download, on their source's site.
    pub pending: Vec<Pending>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "InstallRequest")]
pub struct Request {
    pub source: String,
    pub full_name: String,
    /// None for the newest.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub version: Option<String>,
}

/// The game's mod loader. Packages name it as a dependency, but a profile has one copy of it,
/// installed apart from the mods.
#[derive(Debug, Clone, Copy)]
pub struct Loader<'a> {
    /// The packages that are the loader; the first is the one to install.
    pub names: &'a [&'a str],
    pub present: bool,
}

impl Loader<'_> {
    pub fn is(&self, full_name: &str) -> bool {
        self.names.iter().any(|n| n.eq_ignore_ascii_case(full_name))
    }
}

/// `indexes` in priority order; `installed` by lowercase full name.
pub fn plan(indexes: &[Arc<Index>], installed: &HashMap<String, Have>, loader: Loader, requests: &[Request]) -> Plan {
    let mut out = Plan::default();
    let mut queue: VecDeque<(Request, Reason)> = requests.iter().map(|r| (r.clone(), Reason::Requested)).collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    while let Some((req, reason)) = queue.pop_front() {
        let key = req.full_name.to_ascii_lowercase();
        if seen.contains_key(&key) {
            continue;
        }
        let Some(idx) = indexes.iter().find(|i| i.source.id == req.source) else {
            out.missing.push(req.full_name.clone());
            continue;
        };
        let Some(pkg) = idx.get(&req.full_name) else {
            out.missing.push(req.full_name.clone());
            continue;
        };
        let version = match &req.version {
            Some(v) => pkg.versions.iter().find(|x| &*x.number == v),
            None => pkg.versions.first(),
        };
        let Some(version) = version else {
            out.missing.push(format!("{}-{}", req.full_name, req.version.unwrap_or_default()));
            continue;
        };
        let have = installed.get(&key);
        if reason == Reason::Requested && have.is_some_and(|h| h.version == *version.number && h.source == req.source) {
            continue;
        }
        seen.insert(key, out.items.len());
        out.items.push(PlanItem {
            full_name: idx.full_name(pkg).to_string(),
            name: None,
            version: version.number.to_string(),
            source: req.source.clone(),
            url: idx.download_url(pkg, version),
            size: version.size,
            reason: if have.is_some() && reason == Reason::Dependency { Reason::Update } else { reason },
            replaces: have.map(|h| h.version.clone()),
        });

        for (dep_id, min) in version.deps.iter() {
            let dep = idx.name(*dep_id);
            let dkey = dep.to_ascii_lowercase();
            if seen.contains_key(&dkey) {
                continue;
            }
            if loader.is(dep) {
                if !loader.present && !installed.contains_key(&dkey) {
                    if let Some(name) = loader.names.first() {
                        queue.push_back((pick_source(indexes, &req.source, name), Reason::Dependency));
                    }
                }
                continue;
            }
            match installed.get(&dkey) {
                Some(h) if version_key(&h.version) >= *min => {}
                Some(h) => queue.push_back((Request { source: h.source.clone(), full_name: dep.to_string(), version: None }, Reason::Update)),
                None => {
                    let r = pick_source(indexes, &req.source, dep);
                    queue.push_back((r, Reason::Dependency));
                }
            }
        }
    }
    out
}

/// Where to get a dependency: the dependent's own source if it has it, else the first that does.
fn pick_source(indexes: &[Arc<Index>], preferred: &str, full_name: &str) -> Request {
    let source = indexes
        .iter()
        .find(|i| i.source.id == preferred && i.get(full_name).is_some())
        .or_else(|| indexes.iter().find(|i| i.get(full_name).is_some()))
        .map(|i| i.source.id.clone())
        .unwrap_or_else(|| preferred.to_string());
    Request { source, full_name: full_name.to_string(), version: None }
}

#[cfg(test)]
mod tests {
    use super::super::index::tests::{fixture, LISTING};
    use super::super::SourceConfig;
    use super::*;

    const HEXIUM_LISTING: &str = r#"[
      {"name":"BepInExPack_Valheim","owner":"denikson","versions":[{"version_number":"5.4.2360","download_url":"https://cdn.hexium.gg/upload/1/5.4.2360.zip","is_active":true}]},
      {"name":"OnlyHere","owner":"Hex","versions":[{"version_number":"1.0.0","dependencies":["RandyKnapp-EpicLoot-0.10.0"],"download_url":"https://cdn.hexium.gg/upload/2/1.0.0.zip","is_active":true}]}
    ]"#;

    fn ix() -> Vec<Arc<Index>> {
        let mut b = super::super::builtin("valheim");
        let hex: SourceConfig = b.remove(1);
        vec![Arc::new(fixture(b.remove(0), LISTING)), Arc::new(fixture(hex, HEXIUM_LISTING))]
    }

    fn loader(present: bool) -> Loader<'static> {
        Loader { names: &["denikson-BepInExPack_Valheim"], present }
    }

    fn req(source: &str, name: &str) -> Request {
        Request { source: source.into(), full_name: name.into(), version: None }
    }

    #[test]
    fn dependencies_come_along_from_the_best_source() {
        let p = plan(&ix(), &HashMap::new(), loader(false), &[req("hexium", "Hex-OnlyHere")]);
        let got: Vec<(&str, &str, Reason)> = p.items.iter().map(|i| (i.full_name.as_str(), i.source.as_str(), i.reason)).collect();
        assert_eq!(
            got,
            [
                ("Hex-OnlyHere", "hexium", Reason::Requested),
                ("RandyKnapp-EpicLoot", "thunderstore", Reason::Dependency),
                ("ValheimModding-Jotunn", "thunderstore", Reason::Dependency),
                // Thunderstore does not list the loader in this fixture; Hexium does.
                ("denikson-BepInExPack_Valheim", "hexium", Reason::Dependency),
            ]
        );
        assert!(p.missing.is_empty());
    }

    #[test]
    fn installed_versions_are_kept_or_updated() {
        let mut have = HashMap::new();
        have.insert("valheimmodding-jotunn".to_string(), Have { version: "2.9.0".into(), source: "thunderstore".into() });
        let p = plan(&ix(), &have, loader(true), &[req("thunderstore", "RandyKnapp-EpicLoot")]);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[1].full_name, "ValheimModding-Jotunn");
        assert_eq!(p.items[1].reason, Reason::Update);
        assert_eq!(p.items[1].replaces.as_deref(), Some("2.9.0"));

        have.insert("valheimmodding-jotunn".to_string(), Have { version: "2.20.0".into(), source: "thunderstore".into() });
        let p = plan(&ix(), &have, loader(true), &[req("thunderstore", "RandyKnapp-EpicLoot")]);
        assert_eq!(p.items.len(), 1);

        let p = plan(&ix(), &HashMap::new(), loader(true), &[req("thunderstore", "Nobody-Nothing")]);
        assert_eq!(p.missing, ["Nobody-Nothing"]);
    }
}
