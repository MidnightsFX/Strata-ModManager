//! Nexus Mods. Browsing uses the public GraphQL API (no key needed). Downloading needs the
//! user's personal API key: Premium accounts get links from the API, others through the nxm://
//! link the site's "Mod Manager Download" button sends to the app.

use super::pending::Pending;
use super::search::Sort;
use super::{or_default, Acquire, Like, ModSource, SearchPage, SearchQuery, SourceMod, SourceUpdate, SourceVersion};
use crate::common::mods::{ModRef, NEXUS};
use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use ts_rs::TS;

const API: &str = "https://api.nexusmods.com";
const GRAPHQL: &str = "https://api.nexusmods.com/v2/graphql";

/// Nexus asks every app to name itself on each request.
fn request(method: &str, url: &str, key: Option<&str>) -> ureq::Request {
    let mut r = crate::net::agent()
        .request(method, url)
        .set("Application-Name", "Strata")
        .set("Application-Version", env!("CARGO_PKG_VERSION"))
        .set("Accept", "application/json");
    if let Some(k) = key {
        r = r.set("apikey", k);
    }
    r
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "NexusRateLimit")]
pub struct RateLimit {
    pub daily_remaining: Option<u32>,
    pub hourly_remaining: Option<u32>,
}

static RATE: Mutex<RateLimit> = Mutex::new(RateLimit { daily_remaining: None, hourly_remaining: None });

pub fn rate_limit() -> RateLimit {
    RATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn call(req: ureq::Request, body: Option<serde_json::Value>) -> Res<String> {
    let url = req.url().to_string();
    let resp = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
        None => req.call(),
    };
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(401, _)) => return Err(BAD_KEY.into()),
        Err(ureq::Error::Status(403, _)) => return Err("Nexus Mods only gives direct downloads to Premium members. Use the Download on Nexus button instead.".into()),
        Err(ureq::Error::Status(410, _)) => return Err("That download link has expired. Click Mod Manager Download on the site again.".into()),
        Err(ureq::Error::Status(429, _)) => return Err(LIMIT.into()),
        Err(ureq::Error::Status(code, _)) => return Err(format!("Nexus Mods answered {code} for {url}")),
        Err(ureq::Error::Transport(t)) => return Err(format!("Could not reach Nexus Mods: {t}")),
    };
    read_answer(resp)
}

const BAD_KEY: &str = "Nexus Mods did not accept the API key. Check it in Settings.";
const LIMIT: &str = "Nexus Mods' request limit is used up for now. Try again in an hour.";

fn read_answer(resp: ureq::Response) -> Res<String> {
    {
        let mut rate = RATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = resp.header("X-RL-Daily-Remaining").and_then(|v| v.parse().ok()) {
            rate.daily_remaining = Some(v);
        }
        if let Some(v) = resp.header("X-RL-Hourly-Remaining").and_then(|v| v.parse().ok()) {
            rate.hourly_remaining = Some(v);
        }
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| format!("Could not read Nexus Mods' answer: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn graphql<T: for<'de> Deserialize<'de>>(query: &str, variables: serde_json::Value) -> Res<T> {
    #[derive(Deserialize)]
    struct Answer<T> {
        data: Option<T>,
        #[serde(default)]
        errors: Vec<serde_json::Value>,
    }
    let text = call(request("POST", GRAPHQL, None), Some(json!({ "query": query, "variables": variables })))?;
    let a: Answer<T> = serde_json::from_str(&text).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    match a.data {
        Some(d) if a.errors.is_empty() => Ok(d),
        _ => Err(format!("Nexus Mods could not answer: {}", a.errors.first().and_then(|e| e["message"].as_str()).unwrap_or("no data"))),
    }
}

pub fn load_key(data: &Path) -> Option<String> {
    crate::secrets::load(data, "nexusmods-api-key", "nexus-key")
}

pub fn save_key(data: &Path, key: Option<&str>) -> Res<()> {
    *ENDORSED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::secrets::save(data, "nexusmods-api-key", "nexus-key", key)
}

/// When the key's endorsements were read, and them as (game domain, mod id).
type Endorsements = (Instant, HashSet<(String, u64)>);
static ENDORSED: Mutex<Option<Endorsements>> = Mutex::new(None);

/// Whether the key's account endorses a mod. The account's endorsements are read once and kept
/// for a few minutes, so selecting mods costs one request.
pub fn endorsed(key: &str, game: &str, mod_id: u64) -> Res<bool> {
    #[derive(Deserialize)]
    struct Endorsement {
        mod_id: u64,
        domain_name: String,
        status: String,
    }
    let mut cache = ENDORSED.lock().unwrap_or_else(|e| e.into_inner());
    if !cache.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(600)) {
        let list: Vec<Endorsement> = serde_json::from_str(&call(request("GET", &format!("{API}/v1/user/endorsements.json"), Some(key)), None)?).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
        let set = list.into_iter().filter(|e| e.status == "Endorsed").map(|e| (e.domain_name.to_ascii_lowercase(), e.mod_id)).collect();
        *cache = Some((Instant::now(), set));
    }
    Ok(cache.as_ref().is_some_and(|(_, set)| set.contains(&(game.to_string(), mod_id))))
}

/// Endorses a mod, or withdraws the endorsement; returns whether it is endorsed now.
pub fn endorse(key: &str, game: &str, mod_id: u64, version: &str, on: bool) -> Res<bool> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        status: String,
        #[serde(default)]
        message: String,
    }
    let url = format!("{API}/v1/games/{game}/mods/{mod_id}/{}.json", if on { "endorse" } else { "abstain" });
    let text = match request("POST", &url, Some(key)).send_form(&[("Version", version)]) {
        Ok(r) => read_answer(r)?,
        Err(ureq::Error::Status(401, _)) => return Err(BAD_KEY.into()),
        Err(ureq::Error::Status(429, _)) => return Err(LIMIT.into()),
        Err(ureq::Error::Status(code, r)) => {
            let said = r.into_json::<Answer>().map(|a| a.message).unwrap_or_default();
            return Err(match said.as_str() {
                "NOT_DOWNLOADED_MOD" => "Nexus Mods only takes endorsements of mods downloaded with your account.".into(),
                "TOO_SOON_AFTER_DOWNLOAD" => "Nexus Mods takes an endorsement only a while after the download. Try again later.".into(),
                "IS_OWN_MOD" => "Nexus Mods does not let you endorse your own mod.".into(),
                "" => format!("Nexus Mods answered {code} for {url}"),
                other => format!("Nexus Mods: {other}"),
            });
        }
        Err(ureq::Error::Transport(t)) => return Err(format!("Could not reach Nexus Mods: {t}")),
    };
    let a: Answer = serde_json::from_str(&text).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    let now = a.status == "Endorsed";
    if let Some((_, set)) = ENDORSED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        if now {
            set.insert((game.to_string(), mod_id));
        } else {
            set.remove(&(game.to_string(), mod_id));
        }
    }
    Ok(now)
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "NexusAccount")]
pub struct Account {
    pub name: String,
    pub premium: bool,
}

pub fn validate(key: &str) -> Res<Account> {
    #[derive(Deserialize)]
    struct V {
        name: String,
        #[serde(default)]
        is_premium: bool,
    }
    let v: V = serde_json::from_str(&call(request("GET", &format!("{API}/v1/users/validate.json"), Some(key)), None)?).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    Ok(Account { name: v.name, premium: v.is_premium })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusMod {
    pub mod_id: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub summary: String,
    #[serde(default, deserialize_with = "or_default")]
    pub author: String,
    #[serde(default, deserialize_with = "or_default")]
    pub version: String,
    #[serde(default, deserialize_with = "or_default")]
    pub endorsements: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub downloads: u64,
    #[serde(default)]
    pub picture_url: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub adult_content: bool,
    #[serde(default)]
    pub mod_category: Option<Category>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusPage {
    pub total: usize,
    pub mods: Vec<NexusMod>,
}

const MOD_FIELDS: &str = "modId name summary author version endorsements downloads pictureUrl thumbnailUrl updatedAt createdAt adultContent modCategory { name }";

/// Valheim mods on Nexus: by name, newest, or most endorsed. `sort` is one of endorsements,
/// downloads, updatedAt, createdAt, name.
pub fn search(game: &str, text: &str, sort: &str, offset: usize, count: usize, adult: bool) -> Res<NexusPage> {
    #[derive(Deserialize)]
    struct D {
        mods: Mods,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Mods {
        total_count: usize,
        nodes: Vec<NexusMod>,
    }
    let sort = if ["endorsements", "downloads", "updatedAt", "createdAt", "name"].contains(&sort) { sort } else { "endorsements" };
    let direction = if sort == "name" { "ASC" } else { "DESC" };
    let mut filter = json!({ "gameDomainName": { "value": game, "op": "EQUALS" } });
    if !text.trim().is_empty() {
        filter["name"] = json!({ "value": text.trim(), "op": "WILDCARD" });
    }
    if !adult {
        filter["adultContent"] = json!({ "value": false, "op": "EQUALS" });
    }
    let query = format!("query Mods($filter: ModsFilter, $sort: [ModsSort!], $offset: Int, $count: Int) {{ mods(filter: $filter, sort: $sort, offset: $offset, count: $count) {{ totalCount nodes {{ {MOD_FIELDS} }} }} }}");
    let d: D = graphql(&query, json!({ "filter": filter, "sort": [{ sort: { "direction": direction } }], "offset": offset, "count": count.clamp(1, 100) }))?;
    Ok(NexusPage { total: d.mods.total_count, mods: d.mods.nodes })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusFile {
    pub file_id: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub version: String,
    /// MAIN, OPTIONAL, UPDATE, MISCELLANEOUS, OLD_VERSION, ARCHIVED, REMOVED.
    #[serde(default, deserialize_with = "or_default")]
    pub category: String,
    #[serde(default)]
    pub size_in_bytes: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub date: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub description: String,
    #[serde(default, deserialize_with = "or_default")]
    pub uri: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusDetails {
    #[serde(flatten)]
    pub info: NexusMod,
    /// The description as safe HTML.
    pub description: String,
    pub files: Vec<NexusFile>,
    pub page: String,
}

pub fn details(game: &str, game_id: u64, mod_id: u64) -> Res<NexusDetails> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Full {
        #[serde(flatten)]
        info: NexusMod,
        #[serde(default, deserialize_with = "or_default")]
        description: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct D {
        #[serde(rename = "mod")]
        m: Full,
        mod_files: Vec<NexusFile>,
    }
    let query = format!("query Mod($modId: ID!, $gameId: ID!) {{ mod(modId: $modId, gameId: $gameId) {{ {MOD_FIELDS} description }} modFiles(modId: $modId, gameId: $gameId) {{ fileId name version category sizeInBytes date description uri }} }}");
    let d: D = graphql(&query, json!({ "modId": mod_id.to_string(), "gameId": game_id.to_string() }))?;
    let mut files: Vec<NexusFile> = d.mod_files.into_iter().filter(|f| !["REMOVED", "ARCHIVED"].contains(&f.category.as_str())).collect();
    let rank = |c: &str| match c {
        "MAIN" => 0,
        "UPDATE" => 1,
        "OPTIONAL" => 2,
        "MISCELLANEOUS" => 3,
        _ => 4,
    };
    files.sort_by(|a, b| rank(&a.category).cmp(&rank(&b.category)).then(b.date.cmp(&a.date)));
    let mut info = d.m.info;
    info.name = fix_mojibake(&info.name);
    info.summary = fix_mojibake(&info.summary);
    Ok(NexusDetails {
        description: super::markdown::bbcode_to_html(&fix_mojibake(&d.m.description)),
        page: mod_page(game, mod_id),
        info,
        files,
    })
}

/// A mod without its description and files.
fn source_mod(game: &str, i: NexusMod) -> SourceMod {
    let time = |t: &Option<String>| t.as_deref().map(super::index::parse_time).filter(|t| *t > 0);
    SourceMod {
        fetch: ModRef::new(NEXUS, &i.mod_id.to_string(), None),
        page: Some(mod_page(game, i.mod_id)),
        authors: (!i.author.is_empty()).then_some(i.author).into_iter().collect(),
        summary: i.summary,
        icon: i.picture_url,
        categories: i.mod_category.map(|c| c.name).into_iter().collect(),
        version: (!i.version.is_empty()).then_some(i.version),
        created: time(&i.created_at),
        updated: time(&i.updated_at),
        downloads: Some(i.downloads),
        rating: Some(i.endorsements as i64),
        nsfw: i.adult_content,
        name: i.name,
        ..Default::default()
    }
}

pub fn mod_page(game: &str, mod_id: u64) -> String {
    format!("https://www.nexusmods.com/{game}/mods/{mod_id}")
}

/// The page that offers a file's "Mod Manager Download" button (it sends an nxm:// link).
pub fn manager_download_page(game: &str, mod_id: u64, file_id: u64) -> String {
    format!("https://www.nexusmods.com/{game}/mods/{mod_id}?tab=files&file_id={file_id}&nmm=1")
}

/// A "Mod Manager Download" link: `nxm://valheim/mods/<mod>/files/<file>?key=…&expires=…&user_id=…`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NxmLink {
    pub game: String,
    pub mod_id: u64,
    pub file_id: u64,
    pub key: Option<String>,
    pub expires: Option<u64>,
}

pub fn parse_nxm(link: &str) -> Res<NxmLink> {
    let bad = || format!("Not a Nexus Mods download link: {link}");
    let rest = link.trim().strip_prefix("nxm://").or_else(|| link.trim().strip_prefix("NXM://")).ok_or_else(bad)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let [game, "mods", mod_id, "files", file_id] = parts.as_slice() else { return Err(bad()) };
    let mut out = NxmLink {
        game: game.to_ascii_lowercase(),
        mod_id: mod_id.parse().map_err(|_| bad())?,
        file_id: file_id.parse().map_err(|_| bad())?,
        key: None,
        expires: None,
    };
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("key", v)) if !v.is_empty() => out.key = Some(v.to_string()),
            Some(("expires", v)) => out.expires = v.parse().ok(),
            _ => {}
        }
    }
    Ok(out)
}

/// Where to download a file from: Premium members can ask for any file, others need the key
/// and expiry from a link the site gave them.
pub fn download_url(api_key: &str, game: &str, mod_id: u64, file_id: u64, link: Option<&NxmLink>) -> Res<String> {
    #[derive(Deserialize)]
    struct Mirror {
        #[serde(rename = "URI")]
        uri: String,
    }
    let mut url = format!("{API}/v1/games/{game}/mods/{mod_id}/files/{file_id}/download_link.json");
    if let Some(l) = link {
        if let (Some(k), Some(e)) = (&l.key, l.expires) {
            url.push_str(&format!("?key={k}&expires={e}"));
        }
    }
    let mirrors: Vec<Mirror> = serde_json::from_str(&call(request("GET", &url, Some(api_key)), None)?).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    mirrors.into_iter().next().map(|m| m.uri).ok_or_else(|| "Nexus Mods offered no download for that file.".into())
}

/// The newest file that replaces `file_id`, following Nexus's chain of file updates.
pub fn newer_file(api_key: &str, game: &str, mod_id: u64, file_id: u64) -> Res<Option<(u64, String)>> {
    #[derive(Deserialize)]
    struct Update {
        old_file_id: u64,
        new_file_id: u64,
    }
    #[derive(Deserialize)]
    struct File {
        file_id: u64,
        #[serde(default)]
        version: Option<String>,
    }
    #[derive(Deserialize)]
    struct Files {
        files: Vec<File>,
        #[serde(default)]
        file_updates: Vec<Update>,
    }
    let f: Files = serde_json::from_str(&call(request("GET", &format!("{API}/v1/games/{game}/mods/{mod_id}/files.json"), Some(api_key)), None)?)
        .ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    let mut current = file_id;
    let mut steps = 0;
    while let Some(u) = f.file_updates.iter().find(|u| u.old_file_id == current) {
        current = u.new_file_id;
        steps += 1;
        if steps > 1000 {
            break;
        }
    }
    if current == file_id {
        return Ok(None);
    }
    let version = f.files.iter().find(|x| x.file_id == current).and_then(|x| x.version.clone()).unwrap_or_default();
    Ok(Some((current, version)))
}

/// A game's mods on Nexus Mods. `ModRef` ids are mod ids and versions are file ids.
pub struct NexusSource {
    domain: &'static str,
    game_id: u64,
    key: Option<String>,
    premium: OnceLock<bool>,
}

impl NexusSource {
    pub fn new(domain: &'static str, game_id: u64, key: Option<String>) -> Self {
        NexusSource { domain, game_id, key, premium: OnceLock::new() }
    }

    fn key(&self) -> Res<&str> {
        self.key.as_deref().ok_or_else(|| "Add your Nexus Mods API key in Settings first: Nexus Mods needs it for every download.".into())
    }

    fn mod_id(id: &str) -> Res<u64> {
        id.parse().map_err(|_| format!("Not a Nexus Mods mod id: {id}"))
    }

    fn ids(r: &ModRef) -> Res<(u64, Option<u64>)> {
        let bad = || format!("Not a Nexus Mods file: {}", r.id);
        let file = r.version.as_deref().map(|f| f.parse().map_err(|_| bad())).transpose()?;
        Ok((r.id.parse().map_err(|_| bad())?, file))
    }
}

impl ModSource for NexusSource {
    fn id(&self) -> &str {
        NEXUS
    }

    fn details(&self, id: &str) -> Res<Option<SourceMod>> {
        let d = details(self.domain, self.game_id, Self::mod_id(id)?)?;
        Ok(Some(SourceMod {
            description: Some(d.description),
            versions: d
                .files
                .into_iter()
                .map(|f| SourceVersion {
                    id: f.file_id.to_string(),
                    version: f.version,
                    name: Some(f.name),
                    kind: Some(f.category),
                    date: f.date,
                    size: f.size_in_bytes.and_then(|s| s.parse().ok()),
                    ..Default::default()
                })
                .collect(),
            ..source_mod(self.domain, d.info)
        }))
    }

    /// Nexus Mods has no relevance order or category filter here: most endorsed comes first.
    fn search(&self, q: &SearchQuery) -> Res<SearchPage> {
        if !q.categories.is_empty() {
            return Err("Nexus Mods cannot be searched by category from Strata.".into());
        }
        let sort = match q.sort {
            Sort::Relevance | Sort::Rating => "endorsements",
            Sort::Downloads => "downloads",
            Sort::Updated => "updatedAt",
            Sort::Created => "createdAt",
            Sort::Name => "name",
        };
        let page = search(self.domain, &q.text, sort, q.offset, if q.limit == 0 { 50 } else { q.limit }, q.nsfw)?;
        let mods = page
            .mods
            .into_iter()
            .map(|mut m| {
                m.name = fix_mojibake(&m.name);
                m.summary = fix_mojibake(&m.summary);
                source_mod(self.domain, m)
            })
            .collect();
        Ok(SearchPage { total: page.total, mods })
    }

    fn page(&self, id: &str) -> Res<Option<String>> {
        Ok(Some(mod_page(self.domain, Self::mod_id(id)?)))
    }

    fn like(&self, id: &str) -> Res<Like> {
        let Some(key) = &self.key else { return Ok(Like::on_site(Some("Add your Nexus Mods API key in Settings to endorse mods from Strata.".into()))) };
        Ok(Like::here(Some(endorsed(key, self.domain, Self::mod_id(id)?)?), true))
    }

    /// Nexus asks which version is endorsed; without the installed one it gets the newest.
    fn set_like(&self, id: &str, version: Option<&str>, on: bool) -> Res<Like> {
        let mod_id = Self::mod_id(id)?;
        let version = match version {
            Some(v) => v.to_string(),
            None => details(self.domain, self.game_id, mod_id)?.info.version,
        };
        Ok(Like::here(Some(endorse(self.key()?, self.domain, mod_id, &version, on)?), true))
    }

    /// Premium accounts download through the API; others start each download on the site,
    /// which sends an nxm:// link back, or download the file by hand.
    fn acquire(&self, r: &ModRef) -> Res<Acquire> {
        let (mod_id, file_id) = Self::ids(r)?;
        let file_id = file_id.ok_or("No Nexus Mods file given")?;
        let key = self.key()?;
        if *self.premium.get_or_init(|| validate(key).is_ok_and(|a| a.premium)) {
            return Ok(Acquire::Download { url: download_url(key, self.domain, mod_id, file_id, None)? });
        }
        let d = details(self.domain, self.game_id, mod_id).ok();
        Ok(Acquire::Pending(Pending {
            mod_ref: r.clone(),
            name: d.as_ref().map_or_else(|| format!("Nexus mod {mod_id}"), |d| d.info.name.clone()),
            page_url: manager_download_page(self.domain, mod_id, file_id),
            // A manual download keeps the file's name on the site.
            file_name: d.and_then(|d| d.files.into_iter().find(|f| f.file_id == file_id)).map(|f| f.uri).filter(|u| u.contains('.') && !u.contains('/')),
            hash: None,
        }))
    }

    /// One API call per mod.
    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>> {
        let key = self.key()?;
        let mut out = Vec::new();
        for r in installed.iter().filter(|r| r.source == NEXUS) {
            let (mod_id, Some(file_id)) = Self::ids(r)? else { continue };
            if let Some((newer, version)) = newer_file(key, self.domain, mod_id, file_id)? {
                out.push(SourceUpdate { current: r.clone(), latest: ModRef { version: Some(newer.to_string()), ..r.clone() }, version });
            }
        }
        Ok(out)
    }
}

/// Nexus often serves text that was UTF-8 read as Windows-1252 ("JÃ¶tunn"). This undoes that
/// when the whole text maps back cleanly, and otherwise leaves it.
pub fn fix_mojibake(s: &str) -> String {
    if !s.contains(['Ã', 'Â', 'Ë', 'Ê', 'Ð', 'â']) {
        return s.to_string();
    }
    const CP1252: [(char, u8); 27] = [
        ('€', 0x80), ('‚', 0x82), ('ƒ', 0x83), ('„', 0x84), ('…', 0x85), ('†', 0x86), ('‡', 0x87), ('ˆ', 0x88), ('‰', 0x89),
        ('Š', 0x8A), ('‹', 0x8B), ('Œ', 0x8C), ('Ž', 0x8E), ('‘', 0x91), ('’', 0x92), ('“', 0x93), ('”', 0x94), ('•', 0x95),
        ('–', 0x96), ('—', 0x97), ('˜', 0x98), ('™', 0x99), ('š', 0x9A), ('›', 0x9B), ('œ', 0x9C), ('ž', 0x9E), ('Ÿ', 0x9F),
    ];
    let mut bytes = Vec::with_capacity(s.len());
    for c in s.chars() {
        let b = if (c as u32) < 0x100 {
            c as u32 as u8
        } else if let Some((_, b)) = CP1252.iter().find(|(x, _)| *x == c) {
            *b
        } else {
            return s.to_string();
        };
        bytes.push(b);
    }
    String::from_utf8(bytes).unwrap_or_else(|_| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nxm_links() {
        let l = parse_nxm("nxm://valheim/mods/1138/files/9001?key=abcDEF&expires=1700000000&user_id=5").unwrap();
        assert_eq!(l, NxmLink { game: "valheim".into(), mod_id: 1138, file_id: 9001, key: Some("abcDEF".into()), expires: Some(1700000000) });
        let l = parse_nxm("nxm://Valheim/mods/1/files/2").unwrap();
        assert_eq!((l.game.as_str(), l.key), ("valheim", None));
        assert!(parse_nxm("nxm://valheim/collections/x/revisions/1").is_err());
        assert!(parse_nxm("https://evil/mods/1/files/2").is_err());
    }

    #[test]
    fn null_fields_are_empty() {
        let f: NexusFile = serde_json::from_str(r#"{"fileId":21232,"name":"EquipmentAndQuickSlots-3.0.0.zip","version":null,"category":"OLD_VERSION","sizeInBytes":null,"date":1787770341,"description":null,"uri":"35/be"}"#).unwrap();
        assert_eq!((f.description.as_str(), f.version.as_str(), f.size_in_bytes), ("", "", None));
        let m: NexusMod = serde_json::from_str(r#"{"modId":92,"name":"Equipment and Quick Slots","summary":null,"author":null,"endorsements":null,"modCategory":null}"#).unwrap();
        assert_eq!((m.summary.as_str(), m.endorsements), ("", 0));
    }

    #[test]
    fn mojibake_is_undone() {
        assert_eq!(fix_mojibake("JÃ¶tunn"), "Jötunn");
        assert_eq!(fix_mojibake("(/ËˆjÉ”Ë\u{90}tÊŠn/"), "(/ˈjɔːtʊn/");
        assert_eq!(fix_mojibake("plain"), "plain");
        assert_eq!(fix_mojibake("Ã and a real ✓"), "Ã and a real ✓");
    }
}
