//! Modpacks on Strata Mod Host servers, read through the server's `/api/v2` (documented in
//! Strata Mod Host's `docs/api.md`).

use super::check_url;
use crate::util::{Ctx, Res};
use crate::modpack::{sha256_hex, Definition};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackRef {
    /// The server's address, without a trailing slash.
    pub server: String,
    pub community: String,
    pub owner: String,
    pub name: String,
}

impl PackRef {
    fn api(&self) -> String {
        format!("{}/api/v2/communities/{}/modpacks/{}/{}", self.server, self.community, self.owner, self.name)
    }
}

/// Team and modpack names: letters, digits and underscores, like package names.
fn is_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Refuses a modpack address that came from elsewhere (the window) and was not parsed here.
pub fn check(r: &PackRef) -> Res<()> {
    checked(&r.server, &r.community, &r.owner, &r.name).map(|_| ())
}

fn checked(server: &str, community: &str, owner: &str, name: &str) -> Res<PackRef> {
    let server = server.trim().trim_end_matches('/').to_string();
    check_url(&server)?;
    let plain = url::Url::parse(&server).ok().is_some_and(|u| u.query().is_none() && u.fragment().is_none() && u.host_str().is_some_and(|h| !h.is_empty()));
    if !plain || !super::is_community(community) || !is_name(owner) || !is_name(name) {
        return Err("Not a usable modpack link.".into());
    }
    Ok(PackRef { server, community: community.to_string(), owner: owner.to_string(), name: name.to_string() })
}

/// Reads a modpack page's "Subscribe in Strata" link, `strata://modpack?server=…&community=…&owner=…&name=…`,
/// or the address of a modpack's page, `<server>/c/<community>/modpacks/<owner>/<name>/`.
pub fn parse_pack_link(link: &str) -> Res<PackRef> {
    let link = link.trim();
    let parsed = url::Url::parse(link).map_err(|_| "Not a modpack link or address.".to_string())?;
    if parsed.scheme() == "strata" {
        if !parsed.host_str().is_some_and(|h| h.eq_ignore_ascii_case("modpack")) || !matches!(parsed.path(), "" | "/") {
            return Err("Not a modpack link.".into());
        }
        let get = |key: &str| parsed.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        return checked(&get("server"), &get("community"), &get("owner"), &get("name"));
    }
    let path = parsed.path().trim_end_matches('/');
    let at = path.rfind("/c/").ok_or("Not the address of a modpack page.")?;
    let parts: Vec<&str> = path[at + 3..].split('/').collect();
    let [community, "modpacks", owner, name] = parts.as_slice() else { return Err("Not the address of a modpack page.".into()) };
    let server = format!("{}{}", parsed.origin().ascii_serialization(), &path[..at]);
    checked(&server, community, owner, name)
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase"))]
#[ts(export, rename = "PackRevision", rename_all = "camelCase")]
pub struct RevisionMeta {
    pub revision: i64,
    pub date_created: String,
    pub created_by: String,
    #[serde(default)]
    pub changelog: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase"))]
#[ts(export, rename = "PackSummary", rename_all = "camelCase")]
pub struct Summary {
    pub owner: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub date_updated: String,
    pub latest_revision: i64,
    pub page_url: String,
    /// None for a modpack without an icon, or a server too old to have them.
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub latest: Option<RevisionMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase"))]
#[ts(export, rename = "PackListing", rename_all = "camelCase")]
pub struct Listing {
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
    pub modpacks: Vec<Summary>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Revision {
    pub definition: Definition,
}

/// What subscribers poll: a few hundred bytes.
pub fn summary(r: &PackRef) -> Res<Summary> {
    crate::net::get_json(&r.api())
}

pub fn list(server: &str, community: &str, text: &str, page: usize) -> Res<Listing> {
    let mut url = url::Url::parse(&format!("{}/api/v2/communities/{community}/modpacks", server.trim_end_matches('/'))).map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("q", text.trim()).append_pair("page", &page.max(1).to_string()).append_pair("per_page", "50");
    crate::net::get_json(url.as_str())
}

#[derive(Deserialize)]
struct Community {
    modpacks: Option<PackRules>,
}

/// What a server's modpacks may hold in a community.
#[derive(Deserialize)]
pub struct PackRules {
    /// The definition formats it stores.
    pub formats: Vec<u32>,
    /// The longest README it takes, in characters; None for a server that takes none.
    #[serde(default)]
    pub max_readme: Option<usize>,
    /// The largest icon it takes, in bytes; None for a server that takes none.
    #[serde(default)]
    pub max_icon: Option<usize>,
}

/// A server older than format 2 does not say, and takes format 1, no README and no icon.
pub fn rules(server: &str, community: &str) -> Res<PackRules> {
    let server = server.trim_end_matches('/');
    let c: Community = crate::net::get_json(&format!("{server}/api/v2/communities/{community}")).map_err(|e| format!("{server} has no {community} community, or did not answer: {e}"))?;
    Ok(c.modpacks.unwrap_or(PackRules { formats: vec![1], max_readme: None, max_icon: None }))
}

pub fn revision(r: &PackRef, revision: i64) -> Res<Revision> {
    crate::net::get_json(&format!("{}/revisions/{revision}", r.api()))
}

/// A stored settings file, checked against its name.
pub fn blob(server: &str, sha: &str) -> Res<Vec<u8>> {
    let bytes = crate::net::get_bytes(&format!("{}/api/v2/blobs/{sha}", server.trim_end_matches('/')))?;
    if sha256_hex(&bytes) != sha {
        return Err(format!("{server} sent a settings file that does not match its name."));
    }
    Ok(bytes)
}

/// A Strata Mod Host server Strata holds a token for, and what the token may publish.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ModhostAccount")]
pub struct Account {
    pub server: String,
    /// The account's username, or the name of the server config's publisher entry.
    pub name: String,
    /// The owners (teams) it may publish modpacks for.
    pub teams: Vec<String>,
    /// It may publish for any owner (a config publisher with "*").
    #[serde(default)]
    pub any_team: bool,
}

fn server_key(server: &str) -> String {
    server.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn token_names(server: &str) -> (String, String) {
    let key = server_key(server);
    (format!("modhost:{key}"), format!("modhost-{}.key", &sha256_hex(key.as_bytes())[..16]))
}

pub fn token(data: &Path, server: &str) -> Option<String> {
    let (name, file) = token_names(server);
    crate::secrets::load(data, &name, &file)
}

fn accounts_path(data: &Path) -> PathBuf {
    data.join("modhost-accounts.json")
}

pub fn accounts(data: &Path) -> Vec<Account> {
    std::fs::read(accounts_path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_accounts(data: &Path, all: &[Account]) -> Res<()> {
    crate::util::write_atomic(&accounts_path(data), &serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?)
}

fn remember(data: &Path, account: &Account, token: &str) -> Res<()> {
    let (name, file) = token_names(&account.server);
    crate::secrets::save(data, &name, &file, Some(token))?;
    let mut all = accounts(data);
    all.retain(|a| server_key(&a.server) != server_key(&account.server));
    all.push(account.clone());
    all.sort_by(|a, b| a.server.cmp(&b.server));
    save_accounts(data, &all)
}

pub fn sign_out(data: &Path, server: &str) -> Res<()> {
    let (name, file) = token_names(server);
    crate::secrets::save(data, &name, &file, None)?;
    let mut all = accounts(data);
    all.retain(|a| server_key(&a.server) != server_key(server));
    save_accounts(data, &all)
}

fn servers_path(data: &Path) -> PathBuf {
    data.join("modhost-servers.json")
}

/// The servers the user added, in Settings or by following one of their modpacks.
pub fn servers(data: &Path) -> Vec<String> {
    std::fs::read(servers_path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_servers(data: &Path, all: &[String]) -> Res<()> {
    crate::util::write_atomic(&servers_path(data), &serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?)
}

/// Adds a server to the list, if it is not there yet.
pub fn remember_server(data: &Path, server: &str) -> Res<()> {
    let server = plain_server(server)?;
    let mut all = servers(data);
    if !all.iter().any(|s| server_key(s) == server_key(&server)) {
        all.push(server);
        save_servers(data, &all)?;
    }
    Ok(())
}

/// Takes a server off the list and signs out of it.
pub fn forget_server(data: &Path, server: &str) -> Res<()> {
    let mut all = servers(data);
    all.retain(|s| server_key(s) != server_key(server));
    save_servers(data, &all)?;
    sign_out(data, server)
}

/// A server in Settings → Strata Mod Host: on the list, or signed in to.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ModhostServer")]
pub struct ServerEntry {
    pub server: String,
    pub account: Option<Account>,
}

/// The listed servers and the ones signed in to, by address.
pub fn server_entries(data: &Path) -> Vec<ServerEntry> {
    let accounts = accounts(data);
    let mut out: Vec<ServerEntry> = servers(data).into_iter().map(|server| ServerEntry { account: accounts.iter().find(|a| server_key(&a.server) == server_key(&server)).cloned(), server }).collect();
    for a in accounts {
        if !out.iter().any(|e| server_key(&e.server) == server_key(&a.server)) {
            out.push(ServerEntry { server: a.server.clone(), account: Some(a) });
        }
    }
    out.sort_by_key(|e| server_key(&e.server));
    out
}

#[derive(Deserialize)]
struct Communities {
    communities: Vec<CommunityName>,
}

#[derive(Deserialize)]
struct CommunityName {
    name: String,
    #[serde(default)]
    strata_modpacks: bool,
}

/// Checks that `server` is a Strata Mod Host server, then adds it. Returns the games it has
/// modpacks for.
pub fn add_server(data: &Path, server: &str) -> Res<Vec<String>> {
    let server = plain_server(server)?;
    let c: Communities = crate::net::get_json(&format!("{server}/api/v2/communities")).map_err(|e| format!("{server} is not a Strata Mod Host server, or did not answer: {e}"))?;
    remember_server(data, &server)?;
    Ok(c.communities.into_iter().filter(|c| c.strata_modpacks).map(|c| c.name).collect())
}

/// The server's own explanation of a refusal, when it gave one.
fn refusal(server: &str, status: u16, body: &[u8]) -> String {
    let said = serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|v| v["error"].as_str().map(str::to_string));
    match said {
        Some(e) => format!("{server}: {e}"),
        None => format!("{server} answered {status}"),
    }
}

fn plain_server(server: &str) -> Res<String> {
    let server = server.trim().trim_end_matches('/').to_string();
    check_url(&server)?;
    Ok(server)
}

#[derive(Deserialize)]
struct Team {
    name: String,
}

#[derive(Deserialize)]
struct CurrentUser {
    name: String,
    #[serde(default)]
    teams: Vec<Team>,
    #[serde(default)]
    any_team: bool,
}

/// Checks an API token with the server, then keeps it.
pub fn set_token(data: &Path, server: &str, token: &str) -> Res<Account> {
    let server = plain_server(server)?;
    let token = token.trim();
    let (status, body) = crate::net::send("GET", &format!("{server}/api/v2/current-user"), Some(token), "", &[])?;
    if status != 200 {
        return Err(refusal(&server, status, &body));
    }
    let u: CurrentUser = serde_json::from_slice(&body).ctx(|| format!("Unexpected answer from {server}"))?;
    let account = Account { server, name: u.name, teams: u.teams.into_iter().map(|t| t.name).collect(), any_team: u.any_team };
    remember(data, &account, token)?;
    Ok(account)
}

struct Pending {
    server: String,
    verifier: String,
    started: Instant,
}

/// Sign-ins started in the browser and not finished yet, by their `state`.
fn pending() -> &'static Mutex<HashMap<String, Pending>> {
    static P: OnceLock<Mutex<HashMap<String, Pending>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn random_hex(len: usize) -> Res<String> {
    let mut b = vec![0u8; len];
    getrandom::fill(&mut b).map_err(|e| format!("No random numbers: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

pub fn challenge(verifier: &str) -> String {
    sha256_hex(verifier.as_bytes())
}

/// Starts signing in through the browser: the page to open, and the `state` that finishes it.
pub fn start_sign_in(server: &str, device: &str) -> Res<(String, String)> {
    let server = plain_server(server)?;
    let (state, verifier) = (random_hex(16)?, random_hex(32)?);
    let mut url = url::Url::parse(&format!("{server}/strata/authorize/")).map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("state", &state).append_pair("challenge", &challenge(&verifier)).append_pair("device", device);
    let mut p = pending().lock().unwrap();
    p.retain(|_, x| x.started.elapsed() < Duration::from_secs(15 * 60));
    p.insert(state.clone(), Pending { server, verifier, started: Instant::now() });
    Ok((url.to_string(), state))
}

/// Reads `strata://auth?server=…&code=…&state=…` into (code, state). The code is redeemed at
/// the server the sign-in started with, so the link's `server` is not used.
pub fn parse_auth_link(link: &str) -> Res<(String, String)> {
    let parsed = url::Url::parse(link.trim()).map_err(|_| "Not a sign-in link.".to_string())?;
    if parsed.scheme() != "strata" || !parsed.host_str().is_some_and(|h| h.eq_ignore_ascii_case("auth")) || !matches!(parsed.path(), "" | "/") {
        return Err("Not a sign-in link.".into());
    }
    let get = |key: &str| parsed.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.trim().to_string()).filter(|v| !v.is_empty());
    Ok((get("code").ok_or("The sign-in link has no code.")?, get("state").ok_or("The sign-in link has no state.")?))
}

#[derive(Deserialize)]
struct Granted {
    token: String,
    username: String,
    #[serde(default)]
    teams: Vec<Team>,
}

/// Redeems the code the server's page handed over (in a link or pasted) for a token.
pub fn finish_sign_in(data: &Path, state: &str, code: &str) -> Res<Account> {
    let (server, verifier) = {
        let p = pending().lock().unwrap();
        let x = p.get(state).ok_or("This sign-in has expired or was not started here. Start it again.")?;
        (x.server.clone(), x.verifier.clone())
    };
    let body = serde_json::json!({ "code": code.trim(), "verifier": verifier }).to_string();
    let (status, out) = crate::net::send("POST", &format!("{server}/api/v2/auth/token"), None, "application/json", body.as_bytes())?;
    if status != 200 {
        return Err(refusal(&server, status, &out));
    }
    let g: Granted = serde_json::from_slice(&out).ctx(|| format!("Unexpected answer from {server}"))?;
    pending().lock().unwrap().remove(state);
    let account = Account { server, name: g.username, teams: g.teams.into_iter().map(|t| t.name).collect(), any_team: false };
    remember(data, &account, &g.token)?;
    Ok(account)
}

/// The community a Thunderstore-style listing URL serves: `<server>/c/<community>/api/v1/…`.
pub fn community_of(listing_url: &str) -> Option<&str> {
    let rest = &listing_url[listing_url.find("/c/")? + 3..];
    rest.split('/').next().filter(|c| super::is_community(c))
}

/// Whether the token's account likes a package, after `method` (GET to read, PUT to like,
/// DELETE to unlike). None when the server takes no likes or has no such package: an older server
/// answers 404 to a GET and 405 to the others, its route for a version taking `like` for one.
pub fn like(server: &str, community: &str, full_name: &str, token: &str, method: &str) -> Res<Option<bool>> {
    #[derive(Deserialize)]
    struct State {
        liked: bool,
    }
    let (owner, name) = full_name.split_once('-').filter(|(o, n)| is_name(o) && is_name(n)).ok_or_else(|| format!("{full_name} is not a package name."))?;
    let url = format!("{}/api/v2/communities/{community}/packages/{owner}/{name}/like", server.trim_end_matches('/'));
    match crate::net::send(method, &url, Some(token), "application/json", b"")? {
        (200, body) => Ok(Some(serde_json::from_slice::<State>(&body).ctx(|| format!("Unexpected answer from {server}"))?.liked)),
        (404 | 405, _) => Ok(None),
        (status, body) => Err(refusal(server, status, &body)),
    }
}

/// Whether `server` is one the user added in Settings or signed in to.
pub fn is_known(data: &Path, server: &str) -> bool {
    server_entries(data).iter().any(|e| server_key(&e.server) == server_key(server))
}

pub enum Pushed {
    Stored { revision: i64, page_url: String },
    /// Someone pushed since `base` (or the modpack exists and `base` was None).
    Taken { latest: i64 },
}

/// What goes with a revision. The modpack's description, README and icon are replaced only
/// when given.
#[derive(Default, Clone, Copy)]
pub struct Notes<'a> {
    pub changelog: &'a str,
    pub description: Option<&'a str>,
    pub readme: Option<&'a str>,
    /// The SHA-256 of the icon's image, which the server asks for like a settings file it lacks.
    pub icon: Option<&'a str>,
}

/// An image to publish as a modpack's icon, for a server that takes icons of up to `max` bytes
/// (None for one that takes none). The server checks its size in pixels.
pub fn read_icon(path: &Path, server: &str, max: Option<usize>) -> Res<Vec<u8>> {
    let max = max.ok_or_else(|| format!("{server} cannot store an icon: it needs a newer Strata Mod Host."))?;
    let size = std::fs::metadata(path).ctx(|| format!("Could not read {}", path.display()))?.len();
    if size > max as u64 {
        return Err(format!("The icon is {} KB; {server} takes at most {} KB.", size.div_ceil(1024), max / 1024));
    }
    let b = std::fs::read(path).ctx(|| format!("Could not read {}", path.display()))?;
    let image = b.starts_with(b"\x89PNG\r\n\x1a\n") || b.starts_with(&[0xFF, 0xD8, 0xFF]) || (b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP");
    if !image {
        return Err(format!("{} is not a PNG, JPEG or WebP image.", path.display()));
    }
    Ok(b)
}

fn upload_blob(r: &PackRef, token: &str, sha: &str, bytes: &[u8]) -> Res<()> {
    match crate::net::send("PUT", &format!("{}/api/v2/blobs/{sha}", r.server), Some(token), "application/octet-stream", bytes)? {
        (200 | 201, _) => Ok(()),
        (status, out) => Err(refusal(&r.server, status, &out)),
    }
}

/// Replaces the modpack's icon without a revision.
pub fn set_icon(r: &PackRef, token: &str, image: &[u8]) -> Res<()> {
    let sha = sha256_hex(image);
    upload_blob(r, token, &sha, image)?;
    let body = serde_json::json!({ "icon": sha }).to_string();
    match crate::net::send("PUT", &format!("{}/icon", r.api()), Some(token), "application/json", body.as_bytes())? {
        (204, _) => Ok(()),
        (status, out) => Err(refusal(&r.server, status, &out)),
    }
}

/// Replaces the modpack's README without a revision.
pub fn set_readme(r: &PackRef, token: &str, readme: &str) -> Res<()> {
    let body = serde_json::json!({ "readme": readme }).to_string();
    match crate::net::send("PUT", &format!("{}/readme", r.api()), Some(token), "application/json", body.as_bytes())? {
        (204, _) => Ok(()),
        (status, out) => Err(refusal(&r.server, status, &out)),
    }
}

/// Stores a new revision, written in `format`. Settings files the server lacks are uploaded from
/// `blob` (by SHA-256).
pub fn push(r: &PackRef, token: &str, base: Option<i64>, (d, format): (&Definition, u32), notes: Notes, blob: impl Fn(&str) -> Option<Vec<u8>>) -> Res<Pushed> {
    let mut body = serde_json::json!({ "base_revision": base, "definition": d.to_wire(format)?, "changelog": notes.changelog });
    if let Some(text) = notes.description {
        body["description"] = text.into();
    }
    if let Some(text) = notes.readme {
        body["readme"] = text.into();
    }
    if let Some(sha) = notes.icon {
        body["icon"] = sha.into();
    }
    let body = body.to_string();
    let url = format!("{}/revisions", r.api());
    for _ in 0..2 {
        let (status, out) = crate::net::send("POST", &url, Some(token), "application/json", body.as_bytes())?;
        let json = || serde_json::from_slice::<serde_json::Value>(&out).unwrap_or_default();
        match status {
            201 => {
                let v = json();
                return Ok(Pushed::Stored { revision: v["revision"].as_i64().unwrap_or_default(), page_url: v["page_url"].as_str().unwrap_or_default().to_string() });
            }
            409 => return Ok(Pushed::Taken { latest: json()["latest"].as_i64().unwrap_or_default() }),
            422 => {
                for sha in json()["missing"].as_array().into_iter().flatten().filter_map(|s| s.as_str()) {
                    let bytes = blob(sha).ok_or_else(|| format!("A settings file to publish is gone ({sha}). Publish again."))?;
                    upload_blob(r, token, sha, &bytes)?;
                }
            }
            _ => return Err(refusal(&r.server, status, &out)),
        }
    }
    Err(format!("{} kept asking for settings files.", r.server))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn sign_in_links_and_challenges() {
        assert_eq!(parse_auth_link("strata://auth?server=https%3A%2F%2Fmods.example&code=abc&state=s1").unwrap(), ("abc".to_string(), "s1".to_string()));
        assert_eq!(parse_auth_link("STRATA://auth/?code=abc&state=s1").unwrap().0, "abc");
        for bad in ["strata://auth?state=s1", "strata://auth?code=abc", "strata://modpack?code=a&state=b", "https://mods.example/?code=a&state=b"] {
            assert!(parse_auth_link(bad).is_err(), "{bad}");
        }
        assert_eq!(challenge("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let (url, state) = start_sign_in("http://127.0.0.1:8791/", "PC").unwrap();
        let u = url::Url::parse(&url).unwrap();
        assert_eq!(u.path(), "/strata/authorize/");
        let q: HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!(q["state"], state);
        assert_eq!(q["device"], "PC");
        assert_eq!(q["challenge"], challenge(&pending().lock().unwrap()[&state].verifier));
        assert!(finish_sign_in(Path::new("."), "unknown", "x").is_err());
    }

    /// Each request's head and body.
    pub type Requests = std::thread::JoinHandle<Vec<(String, Vec<u8>)>>;

    /// Answers one request per (status, body), in order.
    pub fn serve(answers: Vec<(&'static str, String)>) -> (String, Requests) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let handle = std::thread::spawn(move || {
            let answer = |(status, body): (&str, String)| {
                let mut conn = BufReader::new(listener.accept().unwrap().0);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") && conn.read_line(&mut head).unwrap() > 0 {}
                let len = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|n| n.trim().parse::<usize>().unwrap())).unwrap_or(0);
                let mut sent = vec![0; len];
                conn.read_exact(&mut sent).unwrap();
                write!(conn.get_mut(), "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                (head, sent)
            };
            answers.into_iter().map(answer).collect()
        });
        (server, handle)
    }

    fn answer_once(status: &'static str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let (server, requests) = serve(vec![(status, body.to_string())]);
        (server, std::thread::spawn(move || requests.join().unwrap().remove(0).0))
    }

    #[test]
    fn icons_go_with_a_push_or_alone() {
        let pack = |server: &str| PackRef { server: server.into(), community: "valheim".into(), owner: "Team".into(), name: "Pack".into() };
        let icon = b"\x89PNG\r\n\x1a\n...".to_vec();
        let sha = sha256_hex(&icon);
        let stored = r#"{"revision": 1, "page_url": "p"}"#.to_string();
        let (server, requests) = serve(vec![("422 Unprocessable Entity", format!(r#"{{"missing": ["{sha}"]}}"#)), ("201 Created", String::new()), ("201 Created", stored)]);
        let d = Definition { community: "valheim".into(), ..Default::default() };
        let notes = Notes { icon: Some(&sha), ..Default::default() };
        let pushed = push(&pack(&server), "tok", None, (&d, 1), notes, |s| (s == sha).then(|| icon.clone())).unwrap();
        assert!(matches!(pushed, Pushed::Stored { revision: 1, .. }));
        let sent = requests.join().unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&sent[0].1).unwrap()["icon"], sha.as_str());
        assert!(sent[1].0.starts_with(&format!("PUT /api/v2/blobs/{sha} HTTP/1.1")), "{}", sent[1].0);
        assert_eq!((&sent[1].1, &sent[2].1), (&icon, &sent[0].1), "the icon, then the same push again");

        let (server, requests) = serve(vec![("200 OK", String::new()), ("204 No Content", String::new())]);
        set_icon(&pack(&server), "tok", &icon).unwrap();
        let sent = requests.join().unwrap();
        assert_eq!(sent[0].1, icon, "uploaded first, though the server has it");
        assert!(sent[1].0.starts_with("PUT /api/v2/communities/valheim/modpacks/Team/Pack/icon HTTP/1.1"), "{}", sent[1].0);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&sent[1].1).unwrap(), serde_json::json!({"icon": sha}));

        let refused = r#"{"error": "the icon is 2048x256 pixels; it is at most 1024 a side"}"#.to_string();
        let (server, requests) = serve(vec![("201 Created", String::new()), ("400 Bad Request", refused)]);
        assert_eq!(set_icon(&pack(&server), "tok", &icon).unwrap_err(), format!("{server}: the icon is 2048x256 pixels; it is at most 1024 a side"));
        requests.join().unwrap();
    }

    #[test]
    fn icon_files() {
        let dir = std::env::temp_dir().join(format!("strata-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let png = file("icon.png", b"\x89PNG\r\n\x1a\n....");
        assert_eq!(read_icon(&png, "S", Some(1024)).unwrap().len(), 12);
        for ok in [&b"\xFF\xD8\xFF\xE0"[..], b"RIFF\0\0\0\0WEBPVP8 "] {
            assert!(read_icon(&file("icon", ok), "S", Some(1024)).is_ok());
        }
        assert_eq!(read_icon(&png, "S", None).unwrap_err(), "S cannot store an icon: it needs a newer Strata Mod Host.");
        assert_eq!(read_icon(&file("big.png", &[0; 3000]), "S", Some(2048)).unwrap_err(), "The icon is 3 KB; S takes at most 2 KB.");
        let svg = file("icon.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>");
        assert_eq!(read_icon(&svg, "S", Some(1024)).unwrap_err(), format!("{} is not a PNG, JPEG or WebP image.", svg.display()));
        assert!(read_icon(&dir.join("gone.png"), "S", Some(1024)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn likes() {
        assert_eq!(community_of("https://mods.example/host/c/valheim/api/v1/package-listing-index/"), Some("valheim"));
        assert_eq!(community_of("https://thunderstore.io/api/v1/package/"), None);

        let (server, req) = answer_once("200 OK", r#"{"liked": true, "likes": 3}"#);
        assert_eq!(like(&server, "valheim", "Team-Cozy_Mod", "tok", "PUT").unwrap(), Some(true));
        let head = req.join().unwrap();
        assert!(head.starts_with("PUT /api/v2/communities/valheim/packages/Team/Cozy_Mod/like HTTP/1.1"), "{head}");
        assert!(head.to_ascii_lowercase().contains("authorization: bearer tok"), "{head}");

        let (server, req) = answer_once("404 Not Found", r#"{"error": "no such endpoint"}"#);
        assert_eq!(like(&server, "valheim", "Team-Cozy_Mod", "tok", "GET").unwrap(), None, "an older server");
        req.join().unwrap();

        let (server, req) = answer_once("405 Method Not Allowed", "");
        assert_eq!(like(&server, "valheim", "Team-Cozy_Mod", "tok", "PUT").unwrap(), None, "an older server's version route");
        req.join().unwrap();

        let (server, req) = answer_once("403 Forbidden", r#"{"error": "a publishers token is not a person"}"#);
        assert_eq!(like(&server, "valheim", "Team-Cozy_Mod", "tok", "DELETE").unwrap_err(), format!("{server}: a publishers token is not a person"));
        req.join().unwrap();

        assert!(like("http://127.0.0.1:9", "valheim", "../x", "tok", "GET").is_err());
    }

    #[test]
    fn pack_links() {
        let want = PackRef { server: "https://mods.example/host".into(), community: "valheim".into(), owner: "Team".into(), name: "Cozy_Pack".into() };
        assert_eq!(parse_pack_link("strata://modpack?server=https%3A%2F%2Fmods.example%2Fhost%2F&community=valheim&owner=Team&name=Cozy_Pack").unwrap(), want);
        assert_eq!(parse_pack_link("https://mods.example/host/c/valheim/modpacks/Team/Cozy_Pack/").unwrap(), want);
        assert_eq!(parse_pack_link("http://127.0.0.1:8791/c/valheim/modpacks/Team/Cozy_Pack").unwrap().server, "http://127.0.0.1:8791");
        for bad in [
            "strata://modpack?server=http%3A%2F%2Fmods.example&community=valheim&owner=Team&name=P",
            "strata://modpack?server=https%3A%2F%2Fa%40evil.example&community=valheim&owner=Team&name=P",
            "strata://modpack?server=https%3A%2F%2Fmods.example&community=valheim&owner=Team&name=..%2Fx",
            "strata://modpack?server=https%3A%2F%2Fmods.example&community=valheim&owner=Team",
            "strata://add-source?url=https%3A%2F%2Fmods.example&community=valheim",
            "https://mods.example/c/valheim/packages/Team/P/",
            "https://mods.example/c/valheim/modpacks/Team/P/extra/",
            "not a link",
        ] {
            assert!(parse_pack_link(bad).is_err(), "{bad}");
        }
    }
}
