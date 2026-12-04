//! A Thunderstore-style package index as a mod source. Everything but READMEs comes from the
//! index already in memory.

use super::index::{key_text, version_key, Index};
use super::{markdown, packages, Acquire, Doc, ModSource, SourceMod, SourceUpdate, SourceVersion};
use crate::common::mods::{Dependency, ModRef};
use crate::util::Res;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

pub struct IndexSource {
    index: Arc<Index>,
    /// Every index of the game, to say which others have a package.
    all: Vec<Arc<Index>>,
    /// The game's data folder, which holds the package cache.
    data: PathBuf,
}

impl IndexSource {
    pub fn new(index: Arc<Index>, all: Vec<Arc<Index>>, data: PathBuf) -> Self {
        IndexSource { index, all, data }
    }
}

impl ModSource for IndexSource {
    fn id(&self) -> &str {
        &self.index.source.id
    }

    fn details(&self, full_name: &str) -> Res<Option<SourceMod>> {
        let idx = &self.index;
        let Some(p) = idx.get(full_name) else { return Ok(None) };
        let full = idx.full_name(p);
        let text = |s: &str| (!s.is_empty()).then(|| s.to_string());
        Ok(Some(SourceMod {
            fetch: ModRef::new(self.id(), full, None),
            name: p.name.replace('_', " "),
            authors: vec![p.owner.to_string()],
            summary: p.description.to_string(),
            description: None,
            icon: text(&p.icon),
            website: text(&p.website),
            page: text(&p.page),
            categories: idx.category_names(p),
            version: p.versions.first().map(|v| v.number.to_string()),
            created: Some(p.created),
            updated: Some(p.updated),
            downloads: Some(p.downloads),
            rating: Some(p.rating),
            size: p.versions.first().map(|v| v.size),
            deprecated: p.deprecated,
            nsfw: p.nsfw,
            also_in: self.all.iter().filter(|i| i.source.id != idx.source.id && i.get(full).is_some()).map(|i| i.source.id.clone()).collect(),
            versions: p
                .versions
                .iter()
                .map(|v| SourceVersion {
                    id: v.number.to_string(),
                    version: v.number.to_string(),
                    date: v.date,
                    size: Some(v.size),
                    downloads: Some(v.downloads),
                    dependencies: v
                        .deps
                        .iter()
                        .map(|(id, k)| {
                            let (name, min) = (idx.name(*id), key_text(*k));
                            Dependency {
                                key: name.to_string(),
                                fetch: Some(ModRef::new(self.id(), name, Some(min.clone()))),
                                version: Some(min),
                                ..Default::default()
                            }
                        })
                        .collect(),
                    ..Default::default()
                })
                .collect(),
        }))
    }

    /// From the package cache when the version was downloaded, otherwise from the site.
    fn document(&self, r: &ModRef, doc: Doc) -> Res<Option<String>> {
        let version = r.version.as_deref().ok_or("No version given")?;
        let file = match doc {
            Doc::Readme => "README.md",
            Doc::Changelog => "CHANGELOG.md",
        };
        if let Ok(text) = fs::read_to_string(packages::dir(&self.data, self.id(), &r.id, version).join(file)) {
            return Ok(Some(markdown::to_html(&text)));
        }
        let (owner, name) = r.id.rsplit_once('-').ok_or("Bad package name")?;
        #[derive(Deserialize)]
        struct Md {
            markdown: Option<String>,
        }
        let kind = match doc {
            Doc::Readme => "readme",
            Doc::Changelog => "changelog",
        };
        let url = format!("{}/api/experimental/package/{owner}/{name}/{version}/{kind}/", self.index.source.api_base.trim_end_matches('/'));
        match crate::net::get_json::<Md>(&url) {
            Ok(md) => Ok(md.markdown.filter(|m| !m.trim().is_empty()).map(|m| markdown::to_html(&m))),
            Err(e) if e.contains("answered 404") => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn acquire(&self, r: &ModRef) -> Res<Acquire> {
        let p = self.index.get(&r.id).ok_or_else(|| format!("{} is not in {}", r.id, self.index.source.name))?;
        let v = match r.version.as_deref() {
            Some(want) => p.versions.iter().find(|v| *v.number == *want).ok_or_else(|| format!("{} {want} is not offered", r.id))?,
            None => &p.versions[0],
        };
        Ok(Acquire::Download { url: self.index.download_url(p, v) })
    }

    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>> {
        Ok(installed
            .iter()
            .filter(|r| r.source == self.id())
            .filter_map(|r| {
                let latest = &self.index.get(&r.id)?.versions[0];
                (latest.key > version_key(r.version.as_deref()?)).then(|| SourceUpdate {
                    current: r.clone(),
                    latest: ModRef { version: Some(latest.number.to_string()), ..r.clone() },
                    version: latest.number.to_string(),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::index::tests::{fixture, LISTING};
    use super::*;

    #[test]
    fn details_acquire_and_updates() {
        let idx = Arc::new(fixture(super::super::builtin("valheim").remove(0), LISTING));
        let src = IndexSource::new(idx.clone(), vec![idx], std::env::temp_dir());
        let d = src.details("valheimmodding-jotunn").unwrap().unwrap();
        assert_eq!((d.fetch.id.as_str(), d.versions.len()), ("ValheimModding-Jotunn", 2));
        assert_eq!(d.versions[0].dependencies[0].key, "denikson-BepInExPack_Valheim");
        assert_eq!(d.versions[0].dependencies[0].version.as_deref(), Some("5.4.2202"));
        assert!(src.details("Nobody-Nothing").unwrap().is_none());

        let old = ModRef::new("thunderstore", "ValheimModding-Jotunn", Some("2.9.0".into()));
        assert_eq!(src.acquire(&old).unwrap(), Acquire::Download { url: "https://thunderstore.io/package/download/ValheimModding/Jotunn/2.9.0/".into() });
        let ups = src.updates(&[old, ModRef::new("nexus", "1", Some("2".into()))]).unwrap();
        assert_eq!(ups.len(), 1);
        assert_eq!(ups[0].latest.version.as_deref(), Some("2.20.0"));
    }
}
