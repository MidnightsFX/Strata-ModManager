//! Package indexes of Thunderstore-style sources (Thunderstore, Hexium, custom servers).
//!
//! The listing is fetched as raw chunks, kept on disk as they came, and turned into a compact
//! index in memory: Thunderstore's Valheim listing is ~190 MB of JSON, the index ~20 MB.

use super::SourceConfig;
use crate::net;
use crate::util::{now, read_json, write_json, Ctx, Res};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

/// Orders `Major.Minor.Patch` versions; anything after `-` or `+` is ignored.
pub fn version_key(v: &str) -> u64 {
    let core = v.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0).min((1 << 21) - 1));
    let (a, b, c) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    (a << 42) | (b << 21) | c
}

pub fn key_text(k: u64) -> String {
    format!("{}.{}.{}", k >> 42, (k >> 21) & ((1 << 21) - 1), k & ((1 << 21) - 1))
}

/// Splits `Owner-Name-1.2.3` into ("Owner-Name", "1.2.3").
pub fn split_dependency(dep: &str) -> Option<(&str, &str)> {
    let (name, ver) = dep.trim().rsplit_once('-')?;
    (name.contains('-') && ver.chars().next().is_some_and(|c| c.is_ascii_digit())).then_some((name, ver))
}

/// Seconds since 1970 from an ISO 8601 time such as `2024-03-15T12:34:56.123456Z`.
pub fn parse_time(s: &str) -> i64 {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d)) = (num(0..4), num(5..7), num(8..10)) else { return 0 };
    let (h, mi, se) = if b.len() >= 19 { (num(11..13).unwrap_or(0), num(14..16).unwrap_or(0), num(17..19).unwrap_or(0)) } else { (0, 0, 0) };
    // Days from civil (Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + h * 3600 + mi * 60 + se
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct RawPkg {
    name: String,
    owner: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    date_created: Option<String>,
    #[serde(default)]
    date_updated: Option<String>,
    #[serde(default)]
    has_nsfw_content: bool,
    #[serde(default)]
    is_deprecated: bool,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    rating_score: Option<i64>,
    #[serde(default)]
    package_url: Option<String>,
    #[serde(default)]
    versions: Vec<RawVer>,
}

#[derive(Deserialize)]
struct RawVer {
    version_number: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    downloads: Option<u64>,
    #[serde(default)]
    date_created: Option<String>,
    #[serde(default = "yes")]
    is_active: bool,
    #[serde(default)]
    file_size: Option<u64>,
}

pub struct Version {
    pub number: Box<str>,
    pub key: u64,
    pub date: i64,
    pub downloads: u64,
    pub size: u64,
    /// (package name id, minimum version key).
    pub deps: Box<[(u32, u64)]>,
    /// Only when it is not the usual `<api>/package/download/<owner>/<name>/<version>/`.
    url: Option<Box<str>>,
}

pub struct Package {
    pub name_id: u32,
    pub owner: Box<str>,
    pub name: Box<str>,
    pub description: Box<str>,
    pub icon: Box<str>,
    pub website: Box<str>,
    pub page: Box<str>,
    pub categories: Box<[u16]>,
    pub created: i64,
    pub updated: i64,
    pub rating: i64,
    pub downloads: u64,
    pub deprecated: bool,
    pub nsfw: bool,
    pub pinned: bool,
    /// Newest first.
    pub versions: Vec<Version>,
    /// Lowercase text searched by queries.
    pub search: Box<str>,
}

pub struct Index {
    pub source: SourceConfig,
    names: Vec<Box<str>>,
    name_ids: HashMap<Box<str>, u32>,
    pub packages: Vec<Package>,
    by_name: HashMap<u32, usize>,
    pub categories: Vec<String>,
    /// When the listing was last checked with its server.
    fetched: AtomicI64,
}

impl Index {
    fn new(source: SourceConfig) -> Self {
        Index { source, names: vec![], name_ids: HashMap::new(), packages: vec![], by_name: HashMap::new(), categories: vec![], fetched: AtomicI64::new(0) }
    }

    fn intern(&mut self, name: &str) -> u32 {
        let lower = name.to_ascii_lowercase();
        if let Some(&id) = self.name_ids.get(lower.as_str()) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.into());
        self.name_ids.insert(lower.into(), id);
        id
    }

    pub fn fetched(&self) -> i64 {
        self.fetched.load(Ordering::Relaxed)
    }

    /// Records that the server said the listing is unchanged.
    pub fn touch(&self) {
        self.fetched.store(now(), Ordering::Relaxed);
    }

    pub fn name(&self, id: u32) -> &str {
        &self.names[id as usize]
    }

    /// A package by "Owner-Name", ignoring case.
    pub fn get(&self, full_name: &str) -> Option<&Package> {
        let id = self.name_ids.get(full_name.to_ascii_lowercase().as_str())?;
        self.by_name.get(id).map(|&i| &self.packages[i])
    }

    pub fn full_name(&self, p: &Package) -> &str {
        self.name(p.name_id)
    }

    pub fn download_url(&self, p: &Package, v: &Version) -> String {
        match &v.url {
            Some(u) => u.to_string(),
            None => derived_url(&self.source.api_base, &p.owner, &p.name, &v.number),
        }
    }

    pub fn dep_strings(&self, v: &Version) -> Vec<String> {
        v.deps.iter().map(|(id, k)| format!("{}-{}", self.name(*id), key_text(*k))).collect()
    }

    pub fn category_names(&self, p: &Package) -> Vec<String> {
        p.categories.iter().map(|&c| self.categories[c as usize].clone()).collect()
    }

    fn add(&mut self, raw: Vec<RawPkg>) {
        for r in raw {
            let full = format!("{}-{}", r.owner, r.name);
            let name_id = self.intern(&full);
            let mut versions: Vec<Version> = Vec::with_capacity(r.versions.len());
            let mut latest_text = None;
            let mut downloads = 0;
            for v in r.versions {
                downloads += v.downloads.unwrap_or(0);
                if !v.is_active {
                    continue;
                }
                let deps = v
                    .dependencies
                    .iter()
                    .filter_map(|d| split_dependency(d))
                    .map(|(n, ver)| (self.intern(n), version_key(ver)))
                    .collect::<Vec<_>>()
                    .into_boxed_slice();
                let url = v.download_url.filter(|u| *u != derived_url(&self.source.api_base, &r.owner, &r.name, &v.version_number));
                if latest_text.is_none() {
                    latest_text = Some((v.description.unwrap_or_default(), v.icon.unwrap_or_default(), v.website_url.unwrap_or_default()));
                }
                versions.push(Version {
                    key: version_key(&v.version_number),
                    number: v.version_number.into(),
                    date: v.date_created.as_deref().map(parse_time).unwrap_or(0),
                    downloads: v.downloads.unwrap_or(0),
                    size: v.file_size.unwrap_or(0),
                    deps,
                    url: url.map(Into::into),
                });
            }
            if versions.is_empty() {
                continue;
            }
            versions.sort_by(|a, b| b.key.cmp(&a.key).then(b.date.cmp(&a.date)));
            let (description, icon, website) = latest_text.unwrap_or_default();
            let categories: Vec<u16> = r
                .categories
                .iter()
                .map(|c| match self.categories.iter().position(|x| x == c) {
                    Some(i) => i as u16,
                    None => {
                        self.categories.push(c.clone());
                        (self.categories.len() - 1) as u16
                    }
                })
                .collect();
            let search = format!("{} {} {} {} {}", r.name, split_camel(&r.name), r.owner, description, r.categories.join(" ")).to_lowercase();
            let pkg = Package {
                name_id,
                owner: r.owner.into(),
                name: r.name.into(),
                description: description.into(),
                icon: icon.into(),
                website: website.into(),
                page: r.package_url.unwrap_or_default().into(),
                categories: categories.into(),
                created: r.date_created.as_deref().map(parse_time).unwrap_or(0),
                updated: r.date_updated.as_deref().map(parse_time).unwrap_or(0),
                rating: r.rating_score.unwrap_or(0),
                downloads,
                deprecated: r.is_deprecated,
                nsfw: r.has_nsfw_content,
                pinned: r.is_pinned,
                versions,
                search: search.into(),
            };
            match self.by_name.get(&name_id) {
                Some(&i) => self.packages[i] = pkg,
                None => {
                    self.by_name.insert(name_id, self.packages.len());
                    self.packages.push(pkg);
                }
            }
        }
    }
}

fn derived_url(api: &str, owner: &str, name: &str, version: &str) -> String {
    format!("{}/package/download/{owner}/{name}/{version}/", api.trim_end_matches('/'))
}

/// "EpicLoot" → "epic loot", so a search for "epic loot" finds it.
fn split_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev_lower = false;
    for c in s.chars() {
        if c == '_' {
            out.push(' ');
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        out.push(c);
    }
    out
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheMeta {
    listing_url: String,
    last_modified: Option<String>,
    fetched: i64,
    /// Chunk URL → file name in the cache folder, in listing order.
    chunks: Vec<(String, String)>,
}

pub fn cache_dir(data: &Path, source_id: &str) -> PathBuf {
    data.join("cache").join("index").join(source_id)
}

/// Builds an index from the chunks already on disk, if there are any for this listing.
pub fn load_cached(data: &Path, source: &SourceConfig) -> Option<Index> {
    let dir = cache_dir(data, &source.id);
    let meta: CacheMeta = read_json(&dir.join("meta.json")).ok()?;
    if meta.listing_url != source.listing_url || meta.chunks.is_empty() {
        return None;
    }
    let paths: Vec<PathBuf> = meta.chunks.iter().map(|(_, f)| dir.join(f)).collect();
    let index = build(source.clone(), &paths).ok()?;
    index.fetched.store(meta.fetched, Ordering::Relaxed);
    Some(index)
}

/// How long a fetched index counts as fresh.
pub const MAX_AGE: i64 = 3600;

/// Fetches the listing and builds the index. With `have_index` (one is in memory already) the
/// server may answer that nothing changed, and then None is returned.
pub fn refresh(data: &Path, source: &SourceConfig, have_index: bool) -> Res<Option<Index>> {
    let dir = cache_dir(data, &source.id);
    let mut meta: CacheMeta = read_json(&dir.join("meta.json")).unwrap_or_default();
    let same_listing = meta.listing_url == source.listing_url && have_index;
    let since = if same_listing { meta.last_modified.as_deref() } else { None };
    let Some((body, last_modified)) = net::get_if_modified(&source.listing_url, since)? else {
        meta.fetched = now();
        write_json(&dir.join("meta.json"), &meta)?;
        return Ok(None);
    };
    let body = net::gunzip_if_needed(body)?;
    fs::create_dir_all(&dir).ctx(|| format!("Could not create {}", dir.display()))?;

    // An index lists chunk URLs; a plain `/api/v1/package/` listing is itself the only chunk.
    let chunk_urls: Option<Vec<String>> = serde_json::from_slice(&body).ok();
    let mut chunks: Vec<(String, String)> = Vec::new();
    match chunk_urls {
        Some(urls) => {
            let old: HashMap<String, String> = meta.chunks.iter().cloned().collect();
            let fetched: Vec<Res<(String, String)>> = rayon::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()
                .map_err(|e| e.to_string())?
                .install(|| {
                    urls.par_iter()
                        .enumerate()
                        .map(|(i, url)| {
                            // Chunk URLs name their content, so an unchanged URL is an unchanged chunk.
                            if let Some(f) = old.get(url).filter(|f| dir.join(f).is_file()) {
                                return Ok((url.clone(), f.clone()));
                            }
                            let file = format!("chunk-{}-{i}.json.gz", now());
                            let bytes = net::get_bytes(url)?;
                            fs::write(dir.join(&file), bytes).ctx(|| format!("Could not save {file}"))?;
                            Ok((url.clone(), file))
                        })
                        .collect()
                });
            for r in fetched {
                chunks.push(r?);
            }
        }
        None => {
            let file = format!("list-{}.json", now());
            fs::write(dir.join(&file), &body).ctx(|| format!("Could not save {file}"))?;
            chunks.push((source.listing_url.clone(), file));
        }
    }
    let paths: Vec<PathBuf> = chunks.iter().map(|(_, f)| dir.join(f)).collect();
    let index = build(source.clone(), &paths)?;
    index.touch();
    let keep: Vec<&String> = chunks.iter().map(|(_, f)| f).collect();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != "meta.json" && !keep.contains(&&n) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let meta = CacheMeta { listing_url: source.listing_url.clone(), last_modified, fetched: index.fetched(), chunks };
    write_json(&dir.join("meta.json"), &meta)?;
    Ok(Some(index))
}

/// Counts the packages a listing URL serves (an index of chunks, or a plain list).
pub fn probe(url: &str) -> Res<usize> {
    let body = net::gunzip_if_needed(net::get_bytes(url)?)?;
    let count = |bytes: &[u8]| -> Res<usize> {
        serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(bytes).map(|v| v.len()).map_err(|_| "the answer is not a package list".to_string())
    };
    if let Ok(urls) = serde_json::from_slice::<Vec<String>>(&body) {
        let mut n = 0;
        for u in urls {
            n += count(&net::gunzip_if_needed(net::get_bytes(&u)?)?)?;
        }
        return Ok(n);
    }
    count(&body)
}

/// Parses chunk files, four at a time so only a few raw chunks are in memory at once.
fn build(source: SourceConfig, paths: &[PathBuf]) -> Res<Index> {
    let mut index = Index::new(source);
    for group in paths.chunks(4) {
        let parsed: Vec<Res<Vec<RawPkg>>> = group
            .par_iter()
            .map(|p| {
                let bytes = net::gunzip_if_needed(fs::read(p).ctx(|| format!("Could not read {}", p.display()))?)?;
                serde_json::from_slice::<Vec<RawPkg>>(&bytes).ctx(|| format!("Bad package listing in {}", p.display()))
            })
            .collect();
        for raw in parsed {
            index.add(raw?);
        }
    }
    Ok(index)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn fixture(source: SourceConfig, json: &str) -> Index {
        let mut i = Index::new(source);
        i.add(serde_json::from_str(json).unwrap());
        i
    }

    pub const LISTING: &str = r#"[
      {"name":"Jotunn","owner":"ValheimModding","categories":["Libraries"],"date_created":"2021-03-01T00:00:00Z","date_updated":"2024-05-02T10:00:00.5Z","is_pinned":true,"rating_score":900,
       "versions":[{"version_number":"2.20.0","description":"Jötunn, the Valheim Library.","icon":"https://x/icon.png","website_url":"https://jotunn","dependencies":["denikson-BepInExPack_Valheim-5.4.2202"],"download_url":"https://thunderstore.io/package/download/ValheimModding/Jotunn/2.20.0/","downloads":100,"date_created":"2024-05-02T10:00:00Z","is_active":true,"file_size":1000},
                   {"version_number":"2.9.0","dependencies":[],"download_url":"https://thunderstore.io/package/download/ValheimModding/Jotunn/2.9.0/","downloads":50,"date_created":"2023-01-01T00:00:00Z","is_active":true,"file_size":900}]},
      {"name":"EpicLoot","owner":"RandyKnapp","categories":["Items","Mods"],"date_created":"2021-03-01T00:00:00Z","date_updated":"2024-01-01T00:00:00Z","is_deprecated":false,"rating_score":500,
       "versions":[{"version_number":"0.10.1","description":"Loot drops","icon":"","website_url":"","dependencies":["ValheimModding-Jotunn-2.12.0","denikson-BepInExPack_Valheim-5.4.2105"],"download_url":"https://cdn.example/1/0.10.1.zip","downloads":5000,"date_created":"2024-01-01T00:00:00Z","is_active":true,"file_size":5000000}]},
      {"name":"Old","owner":"Someone","categories":[],"is_deprecated":true,"versions":[{"version_number":"1.0.0","download_url":"https://thunderstore.io/package/download/Someone/Old/1.0.0/","is_active":true}]},
      {"name":"Gone","owner":"Someone","versions":[{"version_number":"1.0.0","download_url":"u","is_active":false}]}
    ]"#;

    #[test]
    fn versions_and_times() {
        assert!(version_key("1.10.0") > version_key("1.9.9"));
        assert_eq!(version_key("2.0.0-beta.1"), version_key("2.0.0"));
        assert_eq!(key_text(version_key("5.4.2202")), "5.4.2202");
        assert_eq!(split_dependency("denikson-BepInExPack_Valheim-5.4.2202"), Some(("denikson-BepInExPack_Valheim", "5.4.2202")));
        assert_eq!(split_dependency("Owner-My-Mod-1.0.0"), Some(("Owner-My-Mod", "1.0.0")));
        assert_eq!(split_dependency("nonsense"), None);
        assert_eq!(parse_time("1970-01-02T00:00:00Z"), 86400);
        assert_eq!(parse_time("2024-03-15T12:34:56.123456Z"), 1710506096);
        assert_eq!(split_camel("EpicLoot_Extra"), "Epic Loot Extra");
    }

    #[test]
    fn compact_index_from_listing() {
        let src = super::super::builtin("valheim").remove(0);
        let i = fixture(src, LISTING);
        assert_eq!(i.packages.len(), 3, "a package without active versions is dropped");
        let j = i.get("valheimmodding-jotunn").unwrap();
        assert_eq!(&*j.versions[0].number, "2.20.0");
        assert_eq!(j.downloads, 150);
        assert!(j.versions[0].url.is_none(), "the usual download URL is derived, not stored");
        assert_eq!(i.download_url(j, &j.versions[0]), "https://thunderstore.io/package/download/ValheimModding/Jotunn/2.20.0/");
        assert_eq!(i.dep_strings(&j.versions[0]), ["denikson-BepInExPack_Valheim-5.4.2202"]);
        let e = i.get("RandyKnapp-EpicLoot").unwrap();
        assert_eq!(i.download_url(e, &e.versions[0]), "https://cdn.example/1/0.10.1.zip");
        assert_eq!(i.category_names(e), ["Items", "Mods"]);
        assert!(e.search.contains("epic loot"));
    }
}
