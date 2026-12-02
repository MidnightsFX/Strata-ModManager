//! Searching the package indexes, and the details of one package.

use super::index::{version_key, Index, Package};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    #[default]
    Relevance,
    Downloads,
    Rating,
    Updated,
    Created,
    Name,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    All,
    Installed,
    NotInstalled,
    Updates,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    /// A source id, or none for every source.
    pub source: Option<String>,
    pub text: String,
    pub sort: Sort,
    pub categories: Vec<String>,
    pub nsfw: bool,
    pub deprecated: bool,
    pub filter: Filter,
    pub offset: usize,
    pub limit: usize,
}

/// What the active profile has of a package.
#[derive(Debug, Clone)]
pub struct Have {
    pub version: String,
    pub source: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub version: String,
    pub downloads: u64,
    pub rating: i64,
    pub updated: i64,
    pub created: i64,
    pub deprecated: bool,
    pub nsfw: bool,
    pub categories: Vec<String>,
    /// The source shown and installed from.
    pub source: String,
    pub sources: Vec<String>,
    pub installed: Option<String>,
    /// A newer version in the source the installed copy came from.
    pub update: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: usize,
    pub hits: Vec<Hit>,
    pub categories: Vec<String>,
}

struct Cand<'a> {
    index: &'a Index,
    pkg: &'a Package,
    sources: Vec<String>,
    score: u32,
}

fn score(p: &Package, tokens: &[String], whole: &str) -> Option<u32> {
    let name = p.name.to_lowercase();
    let owner = p.owner.to_lowercase();
    let mut s = 0;
    for t in tokens {
        if !p.search.contains(t.as_str()) {
            return None;
        }
        s += if name == *t {
            100
        } else if name.starts_with(t.as_str()) {
            60
        } else if name.contains(t.as_str()) {
            40
        } else if owner.contains(t.as_str()) {
            20
        } else {
            5
        };
    }
    if name == whole || name == whole.replace([' ', '_'], "") {
        s += 200;
    }
    Some(s)
}

/// Newer version of `have` in its own source, if any.
pub fn update_for(indexes: &[Arc<Index>], full_name: &str, have: &Have) -> Option<String> {
    let idx = indexes.iter().find(|i| i.source.id == have.source)?;
    let latest = &idx.get(full_name)?.versions[0];
    (latest.key > version_key(&have.version)).then(|| latest.number.to_string())
}

pub fn search(indexes: &[Arc<Index>], installed: &HashMap<String, Have>, q: &Query) -> Page {
    let chosen: Vec<&Index> = indexes.iter().map(|i| i.as_ref()).filter(|i| q.source.as_ref().is_none_or(|s| *s == i.source.id)).collect();
    let mut categories: Vec<String> = chosen.iter().flat_map(|i| i.categories.iter().cloned()).collect();
    categories.sort_by_key(|c| c.to_lowercase());
    categories.dedup();

    let text = q.text.trim().to_lowercase();
    let tokens: Vec<String> = text.split_whitespace().map(String::from).collect();
    let mut by_name: HashMap<String, Cand> = HashMap::new();
    for idx in &chosen {
        for p in &idx.packages {
            let key = idx.full_name(p).to_ascii_lowercase();
            if let Some(c) = by_name.get_mut(&key) {
                c.sources.push(idx.source.id.clone());
                if p.versions[0].key > c.pkg.versions[0].key {
                    c.index = idx;
                    c.pkg = p;
                }
                continue;
            }
            let have = installed.get(&key);
            if (p.deprecated && !q.deprecated && have.is_none()) || (p.nsfw && !q.nsfw) {
                continue;
            }
            if !q.categories.is_empty() && !idx.category_names(p).iter().any(|c| q.categories.contains(c)) {
                continue;
            }
            match q.filter {
                Filter::Installed | Filter::Updates if have.is_none() => continue,
                Filter::NotInstalled if have.is_some() => continue,
                _ => {}
            }
            let Some(score) = (if tokens.is_empty() { Some(0) } else { score(p, &tokens, &text) }) else { continue };
            by_name.insert(key, Cand { index: idx, pkg: p, sources: vec![idx.source.id.clone()], score });
        }
    }

    let mut cands: Vec<(String, Cand)> = by_name.into_iter().collect();
    if q.filter == Filter::Updates {
        cands.retain(|(k, c)| installed.get(k).is_some_and(|h| update_for(indexes, c.index.full_name(c.pkg), h).is_some()));
    }
    let sort = if q.sort == Sort::Relevance && tokens.is_empty() { Sort::Downloads } else { q.sort };
    cands.sort_by(|(_, a), (_, b)| {
        let (pa, pb) = (a.pkg, b.pkg);
        let primary = match sort {
            Sort::Relevance => b.score.cmp(&a.score),
            Sort::Downloads => pb.pinned.cmp(&pa.pinned).then(pb.downloads.cmp(&pa.downloads)),
            Sort::Rating => pb.rating.cmp(&pa.rating),
            Sort::Updated => pb.updated.cmp(&pa.updated),
            Sort::Created => pb.created.cmp(&pa.created),
            Sort::Name => pa.name.to_lowercase().cmp(&pb.name.to_lowercase()),
        };
        primary.then(pb.downloads.cmp(&pa.downloads))
    });

    let total = cands.len();
    let limit = if q.limit == 0 { 50 } else { q.limit.min(500) };
    let hits = cands
        .into_iter()
        .skip(q.offset)
        .take(limit)
        .map(|(key, c)| {
            let p = c.pkg;
            let have = installed.get(&key);
            Hit {
                full_name: c.index.full_name(p).to_string(),
                owner: p.owner.to_string(),
                name: p.name.to_string(),
                description: p.description.to_string(),
                icon: p.icon.to_string(),
                version: p.versions[0].number.to_string(),
                downloads: p.downloads,
                rating: p.rating,
                updated: p.updated,
                created: p.created,
                deprecated: p.deprecated,
                nsfw: p.nsfw,
                categories: c.index.category_names(p),
                source: have.map(|h| h.source.clone()).filter(|s| c.sources.contains(s)).unwrap_or_else(|| c.index.source.id.clone()),
                installed: have.map(|h| h.version.clone()),
                update: have.and_then(|h| update_for(indexes, c.index.full_name(p), h)),
                sources: c.sources,
            }
        })
        .collect();
    Page { total, hits, categories }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub version: String,
    pub date: i64,
    pub downloads: u64,
    pub size: u64,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub website: String,
    pub page: String,
    pub categories: Vec<String>,
    pub created: i64,
    pub updated: i64,
    pub rating: i64,
    pub downloads: u64,
    pub deprecated: bool,
    pub nsfw: bool,
    pub source: String,
    /// Every source that has a package of this name.
    pub sources: Vec<String>,
    pub versions: Vec<VersionInfo>,
}

pub fn details(indexes: &[Arc<Index>], source: &str, full_name: &str) -> Option<Details> {
    let idx = indexes.iter().find(|i| i.source.id == source)?;
    let p = idx.get(full_name)?;
    Some(Details {
        full_name: idx.full_name(p).to_string(),
        owner: p.owner.to_string(),
        name: p.name.to_string(),
        description: p.description.to_string(),
        icon: p.icon.to_string(),
        website: p.website.to_string(),
        page: p.page.to_string(),
        categories: idx.category_names(p),
        created: p.created,
        updated: p.updated,
        rating: p.rating,
        downloads: p.downloads,
        deprecated: p.deprecated,
        nsfw: p.nsfw,
        source: source.to_string(),
        sources: indexes.iter().filter(|i| i.get(full_name).is_some()).map(|i| i.source.id.clone()).collect(),
        versions: p
            .versions
            .iter()
            .map(|v| VersionInfo { version: v.number.to_string(), date: v.date, downloads: v.downloads, size: v.size, dependencies: idx.dep_strings(v) })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::index::tests::{fixture, LISTING};
    use super::*;

    fn indexes() -> Vec<Arc<Index>> {
        vec![Arc::new(fixture(super::super::builtin("valheim").remove(0), LISTING))]
    }

    #[test]
    fn ranks_name_matches_first_and_hides_deprecated() {
        let ix = indexes();
        let q = |text: &str| Query { text: text.into(), ..Default::default() };
        let page = search(&ix, &HashMap::new(), &q("epic loot"));
        assert_eq!(page.hits[0].full_name, "RandyKnapp-EpicLoot");
        let page = search(&ix, &HashMap::new(), &q("valheim library"));
        assert_eq!(page.hits.len(), 1);
        assert_eq!(page.hits[0].name, "Jotunn");
        let all = search(&ix, &HashMap::new(), &Query::default());
        assert_eq!(all.total, 2, "the deprecated package is hidden");
        assert_eq!(all.hits[0].name, "Jotunn", "pinned first when sorting by downloads");
        let with_old = search(&ix, &HashMap::new(), &Query { deprecated: true, ..Default::default() });
        assert_eq!(with_old.total, 3);
        let items = search(&ix, &HashMap::new(), &Query { categories: vec!["Items".into()], ..Default::default() });
        assert_eq!(items.total, 1);
    }

    #[test]
    fn installed_and_updates() {
        let ix = indexes();
        let mut have = HashMap::new();
        have.insert("valheimmodding-jotunn".to_string(), Have { version: "2.9.0".into(), source: "thunderstore".into() });
        let page = search(&ix, &have, &Query { filter: Filter::Updates, ..Default::default() });
        assert_eq!(page.total, 1);
        assert_eq!(page.hits[0].update.as_deref(), Some("2.20.0"));
        assert_eq!(page.hits[0].installed.as_deref(), Some("2.9.0"));
        let page = search(&ix, &have, &Query { filter: Filter::NotInstalled, ..Default::default() });
        assert_eq!(page.total, 1);
        let d = details(&ix, "thunderstore", "ValheimModding-Jotunn").unwrap();
        assert_eq!(d.versions.len(), 2);
        assert_eq!(d.versions[0].dependencies, ["denikson-BepInExPack_Valheim-5.4.2202"]);
    }
}
