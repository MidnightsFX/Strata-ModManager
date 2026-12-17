//! CurseForge, through its API for apps, with each user's own key from the CurseForge for
//! Studios console. A mod's id is its project id and a version is a file id. Files whose authors
//! turned off downloads by other apps are downloaded by the user on the site.

use super::pending::Pending;
use super::search::Sort;
use super::{markdown, Acquire, ModSource, SearchPage, SearchQuery, SourceMod, SourceUpdate, SourceVersion};
use crate::common::mods::{Dependency, ModRef};
use crate::util::Res;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use ts_rs::TS;

pub const CURSEFORGE: &str = "curseforge";
const API: &str = "https://api.curseforge.com";
const PAGE: usize = 50;

pub fn load_key(data: &Path) -> Option<String> {
    crate::secrets::load(data, "curseforge-api-key", "curseforge-key")
}

pub fn save_key(data: &Path, key: Option<&str>) -> Res<()> {
    crate::secrets::save(data, "curseforge-api-key", "curseforge-key", key)
}

/// None when CurseForge has no such thing.
fn send(key: &str, path: &str, body: Option<Value>) -> Res<Option<ureq::Response>> {
    let req = crate::net::agent().request(if body.is_some() { "POST" } else { "GET" }, &format!("{API}{path}")).set("x-api-key", key).set("Accept", "application/json");
    let resp = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    match resp {
        Ok(r) => Ok(Some(r)),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(401 | 403, _)) => Err("CurseForge did not accept the API key. Check it in Settings.".into()),
        Err(ureq::Error::Status(429, _)) => Err("CurseForge's request limit is used up for now. Try again in a while.".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("CurseForge answered {code} for {path}")),
        Err(ureq::Error::Transport(t)) => Err(format!("Could not reach CurseForge: {t}")),
    }
}

fn read<T: DeserializeOwned>(r: ureq::Response) -> Res<T> {
    r.into_json().map_err(|e| format!("Unexpected answer from CurseForge: {e}"))
}

#[derive(Deserialize)]
struct Data<T> {
    data: T,
}

fn get_opt<T: DeserializeOwned>(key: &str, path: &str) -> Res<Option<T>> {
    send(key, path, None)?.map(|r| read::<Data<T>>(r).map(|d| d.data)).transpose()
}

fn get<T: DeserializeOwned>(key: &str, path: &str) -> Res<T> {
    get_opt(key, path)?.ok_or_else(|| "CurseForge has no such mod or file.".into())
}

fn post<T: DeserializeOwned>(key: &str, path: &str, body: Value) -> Res<T> {
    let r = send(key, path, Some(body))?.ok_or_else(|| format!("CurseForge answered 404 for {path}"))?;
    Ok(read::<Data<T>>(r)?.data)
}

/// Counts are sometimes sent as floating-point numbers.
fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map_or(0, |n| n.max(0.0) as u64))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Links {
    pub(crate) website_url: Option<String>,
    wiki_url: Option<String>,
    source_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Named {
    #[serde(default, deserialize_with = "super::or_default")]
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Logo {
    thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Mod {
    pub(crate) id: u64,
    game_id: u32,
    /// The kind of content: mods, resource packs and so on.
    pub(crate) class_id: Option<u32>,
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) name: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) links: Links,
    #[serde(default, deserialize_with = "super::or_default")]
    summary: String,
    #[serde(default, deserialize_with = "count")]
    download_count: u64,
    #[serde(default, deserialize_with = "super::or_default")]
    categories: Vec<Named>,
    #[serde(default, deserialize_with = "super::or_default")]
    authors: Vec<Named>,
    logo: Option<Logo>,
    main_file_id: Option<u64>,
    #[serde(default, deserialize_with = "super::or_default")]
    latest_files: Vec<File>,
    date_created: Option<String>,
    date_released: Option<String>,
    /// False when the author lets only CurseForge's own app download the files.
    allow_mod_distribution: Option<bool>,
    #[serde(default, deserialize_with = "count")]
    thumbs_up_count: u64,
    is_available: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    pub(crate) id: u64,
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) display_name: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) file_name: String,
    /// 1 release, 2 beta, 3 alpha.
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) release_type: u8,
    file_date: Option<String>,
    #[serde(default, deserialize_with = "count")]
    pub(crate) file_length: u64,
    #[serde(default, deserialize_with = "count")]
    download_count: u64,
    /// None when the author turned off downloads by other apps.
    download_url: Option<String>,
    #[serde(default, deserialize_with = "super::or_default")]
    dependencies: Vec<FileDependency>,
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) file_fingerprint: u64,
    /// Game versions, and for Minecraft also loaders and sides (`1.21.4`, `Fabric`, `Client`).
    #[serde(default, deserialize_with = "super::or_default")]
    pub(crate) game_versions: Vec<String>,
}

impl File {
    /// The projects it needs.
    pub(crate) fn needs(&self) -> impl Iterator<Item = u64> + '_ {
        self.dependencies.iter().filter(|d| d.relation_type == REQUIRED).map(|d| d.mod_id)
    }

    pub(crate) fn date(&self) -> i64 {
        time(&self.file_date).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDependency {
    mod_id: u64,
    relation_type: u8,
}

const REQUIRED: u8 = 3;
const OPTIONAL: u8 = 2;
const INCOMPATIBLE: u8 = 5;

fn time(t: &Option<String>) -> Option<i64> {
    t.as_deref().map(super::index::parse_time).filter(|t| *t > 0)
}

pub(crate) fn project(key: &str, id: u64) -> Res<Option<Mod>> {
    get_opt(key, &format!("/v1/mods/{id}"))
}

pub(crate) fn file(key: &str, mod_id: u64, file_id: u64) -> Res<File> {
    get(key, &format!("/v1/mods/{mod_id}/files/{file_id}"))
}

/// The project's files for a game version and, when given, a loader (`modLoaderType`), newest
/// first.
pub(crate) fn files_for(key: &str, mod_id: u64, game_version: &str, loader: Option<u8>) -> Res<Vec<File>> {
    let mut path = format!("/v1/mods/{mod_id}/files?pageSize={PAGE}&gameVersion={game_version}");
    if let Some(l) = loader {
        path.push_str(&format!("&modLoaderType={l}"));
    }
    let mut files: Vec<File> = get_opt(key, &path)?.unwrap_or_default();
    files.sort_by_key(|f| std::cmp::Reverse(f.date()));
    Ok(files)
}

/// Where to download a file from, or what the user must download on the site.
pub(crate) fn acquire_file(key: &str, m: &Mod, f: &File) -> Res<Acquire> {
    if let Some(url) = &f.download_url {
        return Ok(Acquire::Download { url: url.clone() });
    }
    if m.allow_mod_distribution != Some(false) {
        if let Some(url) = get_opt::<String>(key, &format!("/v1/mods/{}/files/{}/download-url", m.id, f.id))? {
            return Ok(Acquire::Download { url });
        }
    }
    let page = m.links.website_url.as_ref().map_or_else(|| format!("https://www.curseforge.com/projects/{}", m.id), |u| format!("{}/download/{}", u.trim_end_matches('/'), f.id));
    Ok(Acquire::Pending(Pending { mod_ref: mod_ref(m.id, Some(f.id)), name: m.name.clone(), page_url: page, file_name: Some(f.file_name.clone()), hash: Some(format!("murmur2:{}", f.file_fingerprint)) }))
}

pub(crate) fn mod_ref(id: u64, file: Option<u64>) -> ModRef {
    ModRef::new(CURSEFORGE, &id.to_string(), file.map(|f| f.to_string()))
}

fn source_mod(m: Mod) -> SourceMod {
    let main = m.latest_files.iter().find(|f| Some(f.id) == m.main_file_id);
    SourceMod {
        fetch: mod_ref(m.id, None),
        version: main.map(|f| f.display_name.clone()),
        size: main.map(|f| f.file_length),
        name: m.name,
        authors: m.authors.into_iter().map(|a| a.name).collect(),
        summary: m.summary,
        icon: m.logo.and_then(|l| l.thumbnail_url),
        website: m.links.source_url.or(m.links.wiki_url),
        page: m.links.website_url,
        categories: m.categories.into_iter().map(|c| c.name).collect(),
        created: time(&m.date_created),
        updated: time(&m.date_released),
        downloads: Some(m.download_count),
        rating: Some(m.thumbs_up_count as i64),
        deprecated: m.is_available == Some(false),
        ..Default::default()
    }
}

/// What Browse asks CurseForge for.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "CurseForgeQuery")]
pub struct Query {
    pub text: String,
    /// popularity, downloads, updated, released, name or rating.
    pub sort: String,
    /// The kind of content, such as mods or resource packs (a class from `classes`).
    pub class_id: Option<u32>,
    pub game_version: Option<String>,
    /// 1 Forge, 4 Fabric, 5 Quilt, 6 NeoForge; CurseForge only takes it with a game version.
    pub mod_loader: Option<u8>,
    pub offset: usize,
}

#[derive(Debug, Serialize, TS)]
#[ts(export, rename = "CurseForgePage")]
pub struct Page {
    pub total: usize,
    pub mods: Vec<SourceMod>,
}

pub fn search(key: &str, game: u32, q: &Query) -> Res<Page> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pagination {
        total_count: usize,
    }
    #[derive(Deserialize)]
    struct Answer {
        data: Vec<Mod>,
        pagination: Pagination,
    }
    // CurseForge serves the first 10,000 results only.
    let offset = q.offset.min(10_000 - PAGE);
    let (field, order) = match q.sort.as_str() {
        "downloads" => (6, "desc"),
        "updated" => (3, "desc"),
        "released" => (11, "desc"),
        "name" => (4, "asc"),
        "rating" => (12, "desc"),
        _ => (2, "desc"),
    };
    let mut url = url::Url::parse(&format!("{API}/v1/mods/search")).map_err(|e| e.to_string())?;
    {
        let mut p = url.query_pairs_mut();
        p.append_pair("gameId", &game.to_string()).append_pair("sortField", &field.to_string()).append_pair("sortOrder", order);
        p.append_pair("index", &offset.to_string()).append_pair("pageSize", &PAGE.to_string());
        if !q.text.trim().is_empty() {
            p.append_pair("searchFilter", q.text.trim());
        }
        if let Some(c) = q.class_id {
            p.append_pair("classId", &c.to_string());
        }
        if let Some(v) = q.game_version.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            p.append_pair("gameVersion", v);
            if let Some(l) = q.mod_loader {
                p.append_pair("modLoaderType", &l.to_string());
            }
        }
    }
    let path = format!("{}?{}", url.path(), url.query().unwrap_or(""));
    let a: Answer = read(send(key, &path, None)?.ok_or("CurseForge does not know this game.")?)?;
    Ok(Page { total: a.pagination.total_count.min(10_000), mods: a.data.into_iter().map(source_mod).collect() })
}

/// A kind of content a game has on CurseForge: mods, resource packs, worlds and so on.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, rename = "CurseForgeClass")]
pub struct Class {
    pub id: u32,
    pub name: String,
}

pub fn classes(key: &str, game: u32) -> Res<Vec<Class>> {
    get(key, &format!("/v1/categories?gameId={game}&classesOnly=true"))
}

/// Checks a key by asking for the games it can see.
pub fn validate(key: &str) -> Res<()> {
    get::<Vec<Value>>(key, "/v1/games?pageSize=1").map(|_| ())
}

/// CurseForge's fingerprint of a file: MurmurHash2 with seed 1 over its bytes, leaving out
/// tabs, line breaks and spaces.
pub fn fingerprint(bytes: &[u8]) -> u32 {
    let data: Vec<u8> = bytes.iter().copied().filter(|b| !matches!(b, 9 | 10 | 13 | 32)).collect();
    murmur2(&data, 1)
}

fn murmur2(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let mut h = seed ^ data.len() as u32;
    let (chunks, tail) = data.as_chunks::<4>();
    for &c in chunks {
        let mut k = u32::from_le_bytes(c);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M) ^ k;
    }
    if !tail.is_empty() {
        for (i, b) in tail.iter().enumerate() {
            h ^= (*b as u32) << (8 * i);
        }
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

pub struct CurseForgeSource {
    game: u32,
    key: Option<String>,
}

impl CurseForgeSource {
    pub fn new(game: u32, key: Option<String>) -> Self {
        CurseForgeSource { game, key }
    }

    fn key(&self) -> Res<&str> {
        self.key.as_deref().ok_or_else(|| "Add your CurseForge API key in Settings first.".into())
    }

    fn ids(r: &ModRef) -> Res<(u64, Option<u64>)> {
        let bad = || format!("Not a CurseForge file: {}", r.id);
        let file = r.version.as_deref().map(|f| f.parse().map_err(|_| bad())).transpose()?;
        Ok((r.id.parse().map_err(|_| bad())?, file))
    }

    fn mods(&self, ids: &[u64]) -> Res<HashMap<u64, Mod>> {
        mods(self.key()?, ids)
    }
}

fn mods(key: &str, ids: &[u64]) -> Res<HashMap<u64, Mod>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mods: Vec<Mod> = post(key, "/v1/mods", json!({ "modIds": ids }))?;
    Ok(mods.into_iter().map(|m| (m.id, m)).collect())
}

/// The files as a `SourceMod` lists them, with what each needs named.
pub(crate) fn source_versions(key: &str, files: &[File]) -> Res<Vec<SourceVersion>> {
    let mut others: Vec<u64> = files.iter().flat_map(|f| f.dependencies.iter().map(|d| d.mod_id)).collect();
    others.sort_unstable();
    others.dedup();
    let named = mods(key, &others)?;
    let dependency = |id: u64| Dependency {
        key: id.to_string(),
        name: named.get(&id).map(|m| m.name.clone()),
        fetch: Some(mod_ref(id, None)),
        url: named.get(&id).and_then(|m| m.links.website_url.clone()),
        ..Default::default()
    };
    let of_kind = |f: &File, kind: u8| f.dependencies.iter().filter(|d| d.relation_type == kind).map(|d| dependency(d.mod_id)).collect();
    Ok(files
        .iter()
        .map(|f| SourceVersion {
            id: f.id.to_string(),
            version: f.display_name.clone(),
            name: Some(f.file_name.clone()),
            kind: Some(match f.release_type {
                2 => "BETA".into(),
                3 => "ALPHA".into(),
                _ => "RELEASE".into(),
            }),
            date: f.date(),
            size: Some(f.file_length),
            downloads: Some(f.download_count),
            dependencies: of_kind(f, REQUIRED),
            optional: of_kind(f, OPTIONAL),
            incompatible: of_kind(f, INCOMPATIBLE),
        })
        .collect())
}

impl ModSource for CurseForgeSource {
    fn id(&self) -> &str {
        CURSEFORGE
    }

    /// Lists the newest 50 files, whatever game version or loader they are for. `id` is a
    /// project id, or the slug from its page's address.
    fn details(&self, id: &str) -> Res<Option<SourceMod>> {
        let key = self.key()?;
        let mod_id: u64 = match id.parse() {
            Ok(n) => n,
            Err(_) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => {
                match get::<Vec<Mod>>(key, &format!("/v1/mods/search?gameId={}&slug={id}", self.game))?.first() {
                    Some(m) => m.id,
                    None => return Ok(None),
                }
            }
            Err(_) => return Err(format!("Not a CurseForge project id: {id}")),
        };
        let Some(m) = get_opt::<Mod>(key, &format!("/v1/mods/{mod_id}"))?.filter(|m| m.game_id == self.game) else { return Ok(None) };
        let description: String = get(key, &format!("/v1/mods/{mod_id}/description"))?;
        let mut files: Vec<File> = get(key, &format!("/v1/mods/{mod_id}/files?pageSize={PAGE}"))?;
        files.sort_by_key(|f| std::cmp::Reverse(f.date()));
        Ok(Some(SourceMod { description: Some(markdown::sanitize(&description)), versions: source_versions(key, &files)?, ..source_mod(m) }))
    }

    /// CurseForge serves 50 at a time, and categories only by their ids.
    fn search(&self, q: &SearchQuery) -> Res<SearchPage> {
        if !q.categories.is_empty() {
            return Err("CurseForge cannot be searched by category from Strata.".into());
        }
        let sort = match q.sort {
            Sort::Relevance => "popularity",
            Sort::Downloads => "downloads",
            Sort::Rating => "rating",
            Sort::Updated => "updated",
            Sort::Created => "released",
            Sort::Name => "name",
        };
        let class_id = q.kind.as_deref().map(|k| k.parse().map_err(|_| format!("Not a CurseForge class id: {k}"))).transpose()?;
        let mod_loader = q.loaders.iter().find_map(|l| match l.as_str() {
            "forge" => Some(1),
            "fabric" => Some(4),
            "quilt" => Some(5),
            "neoforge" => Some(6),
            _ => None,
        });
        let query = Query { text: q.text.clone(), sort: sort.into(), class_id, game_version: q.game_version.clone(), mod_loader, offset: q.offset };
        let page = search(self.key()?, self.game, &query)?;
        Ok(SearchPage { total: page.total, mods: page.mods.into_iter().take(if q.limit == 0 { PAGE } else { q.limit }).collect() })
    }

    fn acquire(&self, r: &ModRef) -> Res<Acquire> {
        let key = self.key()?;
        let (mod_id, file_id) = Self::ids(r)?;
        let f = file(key, mod_id, file_id.ok_or("No CurseForge file given")?)?;
        if let Some(url) = f.download_url {
            return Ok(Acquire::Download { url });
        }
        acquire_file(key, &get(key, &format!("/v1/mods/{mod_id}"))?, &f)
    }

    /// The author's main file, when it is newer than the installed one. Games that pick files
    /// by game version or loader need their own check.
    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>> {
        let mine: Vec<(u64, u64, &ModRef)> = installed.iter().filter(|r| r.source == CURSEFORGE).filter_map(|r| Self::ids(r).ok().and_then(|(m, f)| Some((m, f?, r)))).collect();
        if mine.is_empty() {
            return Ok(Vec::new());
        }
        let mods = self.mods(&mine.iter().map(|(m, ..)| *m).collect::<Vec<_>>())?;
        let files: Vec<File> = post(self.key()?, "/v1/mods/files", json!({ "fileIds": mine.iter().map(|(_, f, _)| *f).collect::<Vec<_>>() }))?;
        let date = |id: u64| files.iter().find(|f| f.id == id).and_then(|f| time(&f.file_date));
        let mut out = Vec::new();
        for (mod_id, file_id, r) in mine {
            let Some(m) = mods.get(&mod_id) else { continue };
            let Some(main) = m.latest_files.iter().find(|f| Some(f.id) == m.main_file_id) else { continue };
            if main.id != file_id && time(&main.file_date) > date(file_id) {
                out.push(SourceUpdate { current: r.clone(), latest: mod_ref(mod_id, Some(main.id)), version: main.display_name.clone() });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn murmur2_matches_the_reference() {
        // SMHasher's verification: hash keys 0..i with seed 256 - i, then hash those hashes.
        let key: Vec<u8> = (0..=255u8).collect();
        let hashes: Vec<u8> = (0..256).flat_map(|i| murmur2(&key[..i], 256 - i as u32).to_le_bytes()).collect();
        assert_eq!(murmur2(&hashes, 0), 0x2786_4C1E);
        assert_eq!(fingerprint(b"a b\tc\r\nd"), murmur2(b"abcd", 1), "whitespace is left out");
    }

    #[test]
    fn files_read_with_nulls() {
        let f: File = serde_json::from_str(r#"{"id":5,"modId":7,"displayName":null,"fileName":"x.jar","releaseType":2,"fileDate":"2024-03-15T12:00:00Z","fileLength":1.2E3,"downloadCount":null,"downloadUrl":null,"dependencies":[{"modId":9,"relationType":3}],"fileFingerprint":4294967295}"#).unwrap();
        assert_eq!((f.file_length, f.download_count, f.download_url, f.file_fingerprint), (1200, 0, None, u32::MAX as u64));
    }
}

/// Run with `cargo test --release -- --ignored --nocapture`, with a CurseForge key in
/// `CURSEFORGE_API_KEY`, in the repo's git-ignored `.env`, or in Strata's keyring entry (set it in
/// Settings).
#[cfg(test)]
pub(crate) mod live {
    use super::*;

    pub(crate) fn test_key() -> Option<String> {
        if let Ok(key) = std::env::var("CURSEFORGE_API_KEY") {
            return Some(key);
        }
        let env = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env")).ok()?;
        let line = env.lines().find_map(|l| l.trim().strip_prefix("CURSEFORGE_API_KEY="))?;
        Some(line.trim().trim_matches(['\'', '"']).to_string()).filter(|k| !k.is_empty())
    }

    const MINECRAFT: u32 = 432;
    const ASA: u32 = 83374;

    #[test]
    #[ignore]
    fn curseforge() {
        let Some(key) = test_key().or_else(|| load_key(Path::new("."))) else {
            println!("SKIPPED: no CurseForge key");
            return;
        };
        validate(&key).unwrap();
        assert!(validate("not-a-key").is_err());

        let page = search(&key, MINECRAFT, &Query { text: "jei".into(), ..Default::default() }).unwrap();
        println!("{} results for jei; first {}", page.total, page.mods[0].name);
        assert!(page.mods.iter().any(|m| m.name.contains("Just Enough Items")));
        assert!(classes(&key, MINECRAFT).unwrap().iter().any(|c| c.name == "Mods"));
        let asa = search(&key, ASA, &Query::default()).unwrap();
        println!("ASA: {} mods, first {}", asa.total, asa.mods[0].name);

        let src = CurseForgeSource::new(MINECRAFT, Some(key.clone()));
        let jei = src.details("238222").unwrap().unwrap();
        assert!(jei.description.as_deref().is_some_and(|d| !d.is_empty() && !d.contains("<script")));
        println!("JEI: {} files listed", jei.versions.len());
        assert!(CurseForgeSource::new(ASA, Some(key.clone())).details("238222").unwrap().is_none(), "a mod of another game");

        let v = jei.versions.iter().min_by_key(|v| v.size.unwrap_or(u64::MAX)).unwrap();
        let file_ref = ModRef::new(CURSEFORGE, "238222", Some(v.id.clone()));
        let Acquire::Download { url } = src.acquire(&file_ref).unwrap() else { panic!("JEI allows downloads") };
        let bytes = crate::net::get_bytes(&url).unwrap();
        let f: File = get(&key, &format!("/v1/mods/238222/files/{}", v.id)).unwrap();
        println!("{} ({} bytes): fingerprint {} here, {} on CurseForge", v.version, bytes.len(), fingerprint(&bytes), f.file_fingerprint);
        assert_eq!(fingerprint(&bytes) as u64, f.file_fingerprint);

        let with_deps = search(&key, MINECRAFT, &Query { text: "fabric".into(), class_id: Some(6), ..Default::default() })
            .unwrap()
            .mods
            .into_iter()
            .take(10)
            .filter_map(|m| src.details(&m.fetch.id).ok().flatten())
            .find(|m| m.versions.iter().any(|v| !v.dependencies.is_empty()))
            .expect("a Fabric mod that needs another");
        let v = with_deps.versions.iter().find(|v| !v.dependencies.is_empty()).unwrap();
        println!("{} {} needs {:?}", with_deps.name, v.version, v.dependencies.iter().map(|d| d.name.as_deref().unwrap_or(&d.key)).collect::<Vec<_>>());
        assert!(v.dependencies.iter().all(|d| d.name.is_some()));

        let mut pending = None;
        'pages: for offset in [0, 50, 100, 150] {
            for m in search(&key, MINECRAFT, &Query { class_id: Some(6), offset, ..Default::default() }).unwrap().mods {
                let Some(d) = src.details(&m.fetch.id).unwrap() else { continue };
                let Some(v) = d.versions.first() else { continue };
                if let Acquire::Pending(p) = src.acquire(&ModRef::new(CURSEFORGE, &m.fetch.id, Some(v.id.clone()))).unwrap() {
                    pending = Some(p);
                    break 'pages;
                }
            }
        }
        let p = pending.expect("a popular mod without third-party downloads");
        println!("pending: {p:?}");
        assert!(p.page_url.starts_with("https://www.curseforge.com/") && p.file_name.is_some() && p.hash.as_deref().is_some_and(|h| h.starts_with("murmur2:")));
    }
}
