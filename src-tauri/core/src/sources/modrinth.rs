//! Modrinth, through its open API. A mod's id is its project id and a version is a version id.

use super::search::Sort;
use super::{markdown, Acquire, Like, ModSource, SearchPage, SearchQuery, SourceMod, SourceUpdate, SourceVersion};
use crate::common::mods::{Dependency, ModRef};
use crate::util::Res;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use ts_rs::TS;

pub const MODRINTH: &str = "modrinth";
const API: &str = "https://api.modrinth.com/v2";
const PAGE: usize = 50;

/// None when Modrinth has no such thing.
fn send(path: &str, body: Option<Value>) -> Res<Option<ureq::Response>> {
    let req = crate::net::agent().request(if body.is_some() { "POST" } else { "GET" }, &format!("{API}{path}"));
    let resp = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    match resp {
        Ok(r) => Ok(Some(r)),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(429, _)) => Err("Modrinth's request limit is used up for now. Try again in a minute.".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("Modrinth answered {code} for {path}")),
        Err(ureq::Error::Transport(t)) => Err(format!("Could not reach Modrinth: {t}")),
    }
}

fn read<T: DeserializeOwned>(r: ureq::Response) -> Res<T> {
    r.into_json().map_err(|e| format!("Unexpected answer from Modrinth: {e}"))
}

fn get_opt<T: DeserializeOwned>(path: &str) -> Res<Option<T>> {
    send(path, None)?.map(read).transpose()
}

fn get<T: DeserializeOwned>(path: &str) -> Res<T> {
    get_opt(path)?.ok_or_else(|| "Modrinth has no such project or version.".into())
}

fn post<T: DeserializeOwned>(path: &str, body: Value) -> Res<T> {
    read(send(path, Some(body))?.ok_or_else(|| format!("Modrinth answered 404 for {path}"))?)
}

/// A list for a query parameter, as Modrinth takes it: `["a","b"]`, URL-encoded.
fn list(items: &[&str]) -> String {
    let json = serde_json::to_string(items).unwrap_or_default();
    url::Url::parse("http://x/").map(|mut u| u.query_pairs_mut().append_pair("x", &json).finish().query().unwrap_or("").trim_start_matches("x=").to_string()).unwrap_or_default()
}

#[derive(Debug, Clone, Deserialize)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub description: String,
    #[serde(default, deserialize_with = "super::or_default")]
    body: String,
    /// mod, resourcepack, shader, modpack, datapack or plugin.
    pub project_type: String,
    #[serde(default, deserialize_with = "super::or_default")]
    categories: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    followers: u64,
    icon_url: Option<String>,
    source_url: Option<String>,
    wiki_url: Option<String>,
    published: Option<String>,
    updated: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionDependency {
    pub version_id: Option<String>,
    pub project_id: Option<String>,
    /// required, optional, incompatible or embedded.
    pub dependency_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionFile {
    pub hashes: HashMap<String, String>,
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub name: String,
    pub version_number: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub dependencies: Vec<VersionDependency>,
    #[serde(default, deserialize_with = "super::or_default")]
    pub game_versions: Vec<String>,
    /// release, beta or alpha.
    pub version_type: String,
    #[serde(default, deserialize_with = "super::or_default")]
    pub loaders: Vec<String>,
    pub date_published: Option<String>,
    #[serde(default)]
    downloads: u64,
    pub files: Vec<VersionFile>,
}

impl Version {
    /// The file to install: the one marked primary, or the first.
    pub fn file(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }

    pub fn date(&self) -> i64 {
        time(&self.date_published).unwrap_or(0)
    }
}

fn time(t: &Option<String>) -> Option<i64> {
    t.as_deref().map(super::index::parse_time).filter(|t| *t > 0)
}

fn mod_ref(project: &str, version: Option<&str>) -> ModRef {
    ModRef::new(MODRINTH, project, version.map(str::to_string))
}

pub fn projects(ids: &[String]) -> Res<HashMap<String, Project>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let found: Vec<Project> = get(&format!("/projects?ids={}", list(&ids)))?;
    Ok(found.into_iter().map(|p| (p.id.clone(), p)).collect())
}

pub fn project(id: &str) -> Res<Option<Project>> {
    get_opt(&format!("/project/{id}"))
}

pub fn version(id: &str) -> Res<Version> {
    get(&format!("/version/{id}"))
}

/// The project's versions, newest first, only those for one of `loaders` and `game_versions`
/// when they are given.
pub fn versions(project: &str, loaders: &[&str], game_versions: &[&str]) -> Res<Vec<Version>> {
    let mut path = format!("/project/{project}/version?include_changelog=false");
    if !loaders.is_empty() {
        path.push_str(&format!("&loaders={}", list(loaders)));
    }
    if !game_versions.is_empty() {
        path.push_str(&format!("&game_versions={}", list(game_versions)));
    }
    Ok(get_opt(&path)?.unwrap_or_default())
}

/// For each file, by its SHA-512, the newest version of its project for `loaders` and
/// `game_versions`.
pub fn latest_by_hashes(sha512: &[String], loaders: &[&str], game_versions: &[&str]) -> Res<HashMap<String, Version>> {
    if sha512.is_empty() {
        return Ok(HashMap::new());
    }
    post("/version_files/update", json!({ "hashes": sha512, "algorithm": "sha512", "loaders": loaders, "game_versions": game_versions }))
}

fn dependency(p: &str, named: &HashMap<String, Project>) -> Dependency {
    Dependency {
        key: named.get(p).map_or_else(|| p.to_string(), |x| x.slug.clone()),
        name: named.get(p).map(|x| x.title.clone()),
        fetch: Some(mod_ref(p, None)),
        url: Some(format!("https://modrinth.com/project/{p}")),
        ..Default::default()
    }
}

/// The versions as a `SourceMod` lists them, with what each needs named.
pub fn source_versions(list: &[Version]) -> Res<Vec<SourceVersion>> {
    let mut others: Vec<String> = list.iter().flat_map(|v| v.dependencies.iter().filter_map(|d| d.project_id.clone())).collect();
    others.sort_unstable();
    others.dedup();
    let named = projects(&others)?;
    let of_kind = |v: &Version, kind: &str| v.dependencies.iter().filter(|d| d.dependency_type == kind).filter_map(|d| d.project_id.as_deref()).map(|p| dependency(p, &named)).collect();
    Ok(list
        .iter()
        .map(|v| SourceVersion {
            id: v.id.clone(),
            version: v.version_number.clone(),
            name: Some(format!("{} · {} · {}", v.name, v.loaders.join(", "), v.game_versions.join(", "))),
            kind: Some(v.version_type.to_uppercase()),
            date: time(&v.date_published).unwrap_or(0),
            size: v.file().map(|f| f.size),
            downloads: Some(v.downloads),
            dependencies: of_kind(v, "required"),
            optional: of_kind(v, "optional"),
            incompatible: of_kind(v, "incompatible"),
        })
        .collect())
}

/// A project without its versions.
pub fn source_mod(p: Project) -> SourceMod {
    SourceMod {
        fetch: mod_ref(&p.id, None),
        name: p.title,
        summary: p.description,
        description: (!p.body.is_empty()).then(|| markdown::to_html(&p.body)),
        icon: p.icon_url,
        website: p.source_url.or(p.wiki_url),
        page: Some(format!("https://modrinth.com/project/{}", p.slug)),
        categories: p.categories,
        created: time(&p.published),
        updated: time(&p.updated),
        downloads: Some(p.downloads),
        rating: Some(p.followers as i64),
        ..Default::default()
    }
}

/// What Browse asks Modrinth for.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "ModrinthQuery")]
pub struct Query {
    pub text: String,
    /// relevance, downloads, follows, newest or updated.
    pub sort: String,
    /// mod, resourcepack, shader, ...
    pub project_type: Option<String>,
    pub game_version: Option<String>,
    /// Loaders the profile can use, any of which will do (`fabric`, `quilt`, ...). Only for mods.
    pub loaders: Vec<String>,
    /// Categories, any of which will do.
    pub categories: Vec<String>,
    pub offset: usize,
}

#[derive(Debug, Serialize, TS)]
#[ts(export, rename = "ModrinthPage")]
pub struct Page {
    pub total: usize,
    pub mods: Vec<SourceMod>,
}

pub fn search(q: &Query) -> Res<Page> {
    #[derive(Deserialize)]
    struct Hit {
        project_id: String,
        title: String,
        #[serde(default, deserialize_with = "super::or_default")]
        description: String,
        #[serde(default, deserialize_with = "super::or_default")]
        author: String,
        #[serde(default, deserialize_with = "super::or_default")]
        display_categories: Vec<String>,
        #[serde(default)]
        downloads: u64,
        #[serde(default)]
        follows: u64,
        icon_url: Option<String>,
        slug: String,
        date_modified: Option<String>,
    }
    #[derive(Deserialize)]
    struct Answer {
        hits: Vec<Hit>,
        total_hits: usize,
    }
    let mut facets: Vec<Vec<String>> = Vec::new();
    if let Some(t) = q.project_type.as_deref().filter(|t| !t.is_empty()) {
        facets.push(vec![format!("project_type:{t}")]);
    }
    if let Some(v) = q.game_version.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        facets.push(vec![format!("versions:{v}")]);
    }
    if !q.loaders.is_empty() {
        facets.push(q.loaders.iter().map(|l| format!("categories:{l}")).collect());
    }
    if !q.categories.is_empty() {
        facets.push(q.categories.iter().map(|c| format!("categories:{c}")).collect());
    }
    let index = match q.sort.as_str() {
        s @ ("downloads" | "follows" | "newest" | "updated") => s,
        _ => "relevance",
    };
    let mut url = url::Url::parse(&format!("{API}/search")).map_err(|e| e.to_string())?;
    {
        let mut p = url.query_pairs_mut();
        p.append_pair("index", index).append_pair("offset", &q.offset.to_string()).append_pair("limit", &PAGE.to_string());
        if !q.text.trim().is_empty() {
            p.append_pair("query", q.text.trim());
        }
        if !facets.is_empty() {
            p.append_pair("facets", &serde_json::to_string(&facets).unwrap_or_default());
        }
    }
    let path = format!("/search?{}", url.query().unwrap_or(""));
    let a: Answer = get(&path)?;
    let mods = a
        .hits
        .into_iter()
        .map(|h| SourceMod {
            fetch: mod_ref(&h.project_id, None),
            name: h.title,
            authors: vec![h.author],
            summary: h.description,
            icon: h.icon_url,
            page: Some(format!("https://modrinth.com/project/{}", h.slug)),
            categories: h.display_categories,
            updated: time(&h.date_modified),
            downloads: Some(h.downloads),
            rating: Some(h.follows as i64),
            ..Default::default()
        })
        .collect();
    Ok(Page { total: a.total_hits, mods })
}

pub fn load_token(data: &Path) -> Option<String> {
    crate::secrets::load(data, "modrinth-token", "modrinth-token")
}

pub fn save_token(data: &Path, token: Option<&str>) -> Res<()> {
    *FOLLOWS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::secrets::save(data, "modrinth-token", "modrinth-token", token)
}

/// A call with the user's personal access token, which Modrinth takes without a `Bearer` prefix.
/// An error carries Modrinth's own explanation.
fn authed(method: &str, path: &str, token: &str) -> Res<ureq::Response> {
    #[derive(Deserialize)]
    struct Refusal {
        #[serde(default)]
        description: String,
    }
    match crate::net::agent().request(method, &format!("{API}{path}")).set("Authorization", token).call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(401, _)) => Err("Modrinth did not accept the token, or it lacks the scope this needs. Check it in Settings.".into()),
        Err(ureq::Error::Status(429, _)) => Err("Modrinth's request limit is used up for now. Try again in a minute.".into()),
        Err(ureq::Error::Status(code, r)) => match r.into_json::<Refusal>().map(|r| r.description).unwrap_or_default() {
            d if d.is_empty() => Err(format!("Modrinth answered {code} for {path}")),
            d => Err(format!("Modrinth: {d}")),
        },
        Err(ureq::Error::Transport(t)) => Err(format!("Could not reach Modrinth: {t}")),
    }
}

#[derive(Deserialize)]
struct User {
    id: String,
    username: String,
}

/// The token's account name.
pub fn validate(token: &str) -> Res<String> {
    Ok(read::<User>(authed("GET", "/user", token)?)?.username)
}

/// The projects the token's account follows, by id and slug, and when they were read.
static FOLLOWS: Mutex<Option<(Instant, HashSet<String>)>> = Mutex::new(None);

/// Reading them needs the token's "Read user data" scope.
fn follows(token: &str, project: &str) -> Res<bool> {
    #[derive(Deserialize)]
    struct Followed {
        id: String,
        slug: String,
    }
    let mut cache = FOLLOWS.lock().unwrap_or_else(|e| e.into_inner());
    if !cache.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(600)) {
        let user: User = read(authed("GET", "/user", token)?)?;
        let list: Vec<Followed> = read(authed("GET", &format!("/user/{}/follows", user.id), token)?)?;
        *cache = Some((Instant::now(), list.into_iter().flat_map(|p| [p.id, p.slug]).collect()));
    }
    Ok(cache.as_ref().is_some_and(|(_, set)| set.contains(project)))
}

/// Follows a project, or stops following it. Modrinth refuses one already in that state with a
/// 400, which counts as done.
fn follow(token: &str, project: &str, on: bool) -> Res<()> {
    match authed(if on { "POST" } else { "DELETE" }, &format!("/project/{project}/follow"), token) {
        Err(e) if e.contains("already following") || e.contains("not following") => {}
        r => {
            r?;
        }
    }
    if let Some((_, set)) = FOLLOWS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        if on {
            set.insert(project.to_string());
        } else {
            set.remove(project);
        }
    }
    Ok(())
}

pub struct ModrinthSource {
    token: Option<String>,
}

impl ModrinthSource {
    pub fn new(token: Option<String>) -> Self {
        ModrinthSource { token }
    }
}

impl ModSource for ModrinthSource {
    fn id(&self) -> &str {
        MODRINTH
    }

    fn page(&self, id: &str) -> Res<Option<String>> {
        Ok(Some(format!("https://modrinth.com/project/{id}")))
    }

    /// A token without the scope to read follows can still follow.
    fn like(&self, id: &str) -> Res<Like> {
        let Some(token) = &self.token else { return Ok(Like::on_site(Some("Add a Modrinth token in Settings to follow projects from Strata.".into()))) };
        Ok(Like::here(follows(token, id).ok(), true))
    }

    fn set_like(&self, id: &str, _version: Option<&str>, on: bool) -> Res<Like> {
        let token = self.token.as_deref().ok_or("Add a Modrinth token in Settings first.")?;
        follow(token, id, on)?;
        Ok(Like::here(Some(on), true))
    }

    /// Lists every version, whatever game version or loader it is for.
    fn details(&self, id: &str) -> Res<Option<SourceMod>> {
        let Some(p) = project(id)? else { return Ok(None) };
        let list = versions(&p.id, &[], &[])?;
        Ok(Some(SourceMod { version: list.first().map(|v| v.version_number.clone()), versions: source_versions(&list)?, ..source_mod(p) }))
    }

    /// Modrinth serves 50 at a time and has no order by name.
    fn search(&self, q: &SearchQuery) -> Res<SearchPage> {
        let sort = match q.sort {
            Sort::Relevance => "relevance",
            Sort::Downloads => "downloads",
            Sort::Rating => "follows",
            Sort::Updated => "updated",
            Sort::Created => "newest",
            Sort::Name => return Err("Modrinth cannot sort by name.".into()),
        };
        let query = Query {
            text: q.text.clone(),
            sort: sort.into(),
            project_type: q.kind.clone(),
            game_version: q.game_version.clone(),
            loaders: q.loaders.clone(),
            categories: q.categories.clone(),
            offset: q.offset,
        };
        let page = search(&query)?;
        Ok(SearchPage { total: page.total, mods: page.mods.into_iter().take(if q.limit == 0 { PAGE } else { q.limit }).collect() })
    }

    fn acquire(&self, r: &ModRef) -> Res<Acquire> {
        let id = r.version.as_deref().ok_or("No Modrinth version given")?;
        let v = version(id)?;
        Ok(Acquire::Download { url: v.file().ok_or("This Modrinth version has no files.")?.url.clone() })
    }

    /// The newest version of each, whatever it is for. Games that pick versions by game version
    /// or loader need their own check.
    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>> {
        let mut out = Vec::new();
        for r in installed.iter().filter(|r| r.source == MODRINTH) {
            let Some(newest) = versions(&r.id, &[], &[])?.into_iter().next() else { continue };
            if r.version.as_deref() != Some(newest.id.as_str()) {
                out.push(SourceUpdate { current: r.clone(), latest: mod_ref(&r.id, Some(&newest.id)), version: newest.version_number });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_encoded_for_the_query() {
        assert_eq!(list(&["fabric", "quilt"]), "%5B%22fabric%22%2C%22quilt%22%5D");
    }

    #[test]
    fn versions_read_with_nulls() {
        let v: Version = serde_json::from_value(json!({
            "id": "v1", "project_id": "p1", "name": null, "version_number": "1.0", "dependencies": null,
            "game_versions": ["1.21.4"], "version_type": "release", "loaders": ["fabric"], "date_published": null,
            "files": [{ "hashes": { "sha512": "ab" }, "url": "https://cdn/x.jar", "filename": "x.jar", "primary": false, "size": 3 }]
        }))
        .unwrap();
        assert_eq!(v.file().unwrap().filename, "x.jar");
    }
}
