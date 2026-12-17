//! Where mods come from: Thunderstore-style package indexes (Thunderstore, Hexium, custom
//! servers), Nexus Mods, CurseForge, Modrinth and the Steam Workshop, each a `ModSource`.

pub mod curseforge;
pub mod index;
pub mod markdown;
pub mod modhost;
pub mod modrinth;
pub mod nexus;
pub mod packages;
pub mod pending;
pub mod resolve;
pub mod search;
pub mod thunderstore;

use crate::common::game::{GameDef, SourceDef};
use crate::common::mods::{Dependency, ModRef};
use crate::context::Core;
use crate::steam::commands::SteamState;
use crate::steam::source::WorkshopSource;
use crate::util::Res;
use pending::Pending;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ts_rs::TS;

/// A mod as its source describes it.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SourceMod {
    /// The mod, without a version.
    pub fetch: ModRef,
    pub name: String,
    pub authors: Vec<String>,
    pub summary: String,
    /// The long description as safe HTML, from a source that keeps one per mod rather than a
    /// README per version.
    pub description: Option<String>,
    /// An image URL.
    pub icon: Option<String>,
    pub website: Option<String>,
    /// The mod's page on its source's site.
    pub page: Option<String>,
    pub categories: Vec<String>,
    pub version: Option<String>,
    pub created: Option<i64>,
    pub updated: Option<i64>,
    /// Downloads, or Workshop subscribers.
    pub downloads: Option<u64>,
    /// Rating, Nexus endorsements or Workshop favourites.
    pub rating: Option<i64>,
    pub size: Option<u64>,
    pub deprecated: bool,
    pub nsfw: bool,
    /// The game's other sources that have a mod of this id.
    pub also_in: Vec<String>,
    /// Newest first.
    pub versions: Vec<SourceVersion>,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SourceVersion {
    /// What a `ModRef` names it by: the version number, or a Nexus file id.
    pub id: String,
    pub version: String,
    /// A file's own name and kind (on Nexus: MAIN, OPTIONAL, UPDATE, ...).
    pub name: Option<String>,
    pub kind: Option<String>,
    pub date: i64,
    pub size: Option<u64>,
    pub downloads: Option<u64>,
    pub dependencies: Vec<Dependency>,
    /// Mods it works with but does not need.
    pub optional: Vec<Dependency>,
    /// Mods it does not work with.
    pub incompatible: Vec<Dependency>,
}

/// A project's versions that fit the profile in use, newest first, and the one installing it
/// without a version would pick.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Fitting {
    pub versions: Vec<SourceVersion>,
    pub picked: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Doc {
    Readme,
    Changelog,
}

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub text: String,
    pub sort: search::Sort,
    /// Category names, or Workshop tags: a mod with any of them will do.
    pub categories: Vec<String>,
    /// For a game with versions and loaders (Minecraft): only mods for this game version, with
    /// one of these loaders.
    pub game_version: Option<String>,
    pub loaders: Vec<String>,
    /// The kind of content: a Modrinth project type, or a CurseForge class id.
    pub kind: Option<String>,
    /// Also adult and deprecated mods.
    pub nsfw: bool,
    pub deprecated: bool,
    pub offset: usize,
    /// At most this many; a source may return fewer.
    pub limit: usize,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    /// How many mods match, as far as the source can say.
    pub total: usize,
    /// Without their versions.
    pub mods: Vec<SourceMod>,
}

/// How to get a mod's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acquire {
    Download { url: String },
    /// Steam downloads it once the user subscribes.
    Steam { app: u32, item: String },
    /// Only the user can start the download, on the source's site.
    Pending(Pending),
}

/// A newer version of an installed mod.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SourceUpdate {
    pub current: ModRef,
    pub latest: ModRef,
    /// The newer version's number, for a source whose `ModRef` versions are file ids.
    pub version: String,
}

/// Whether the user likes a mod on its source's site (a Nexus endorsement, a Workshop vote, a
/// Modrinth follow), and whether Strata can change that or only the mod's page can.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ModLike")]
pub struct Like {
    pub here: bool,
    /// None when the site does not say.
    pub liked: Option<bool>,
    /// A like given here can be taken back here; a Workshop vote cannot.
    pub undo: bool,
    /// What would let Strata like it here, when it cannot.
    pub why: Option<String>,
}

impl Like {
    pub fn here(liked: Option<bool>, undo: bool) -> Self {
        Like { here: true, liked, undo, why: None }
    }

    pub fn on_site(why: Option<String>) -> Self {
        Like { why, ..Default::default() }
    }
}

pub trait ModSource: Send + Sync {
    /// The `source` of the `ModRef`s it serves.
    fn id(&self) -> &str;
    /// None when the source has no such mod.
    fn details(&self, id: &str) -> Res<Option<SourceMod>>;
    fn search(&self, q: &SearchQuery) -> Res<SearchPage>;
    /// The mod's page on the source's site.
    fn page(&self, id: &str) -> Res<Option<String>> {
        Ok(self.details(id)?.and_then(|d| d.page))
    }
    fn like(&self, _id: &str) -> Res<Like> {
        Ok(Like::on_site(None))
    }
    /// `version` is the installed version, which Nexus Mods asks for with an endorsement.
    fn set_like(&self, _id: &str, _version: Option<&str>, _on: bool) -> Res<Like> {
        Err("This site only takes likes on its own pages.".into())
    }
    /// A version's README or changelog as safe HTML; None when it has none.
    fn document(&self, _version: &ModRef, _doc: Doc) -> Res<Option<String>> {
        Ok(None)
    }
    fn acquire(&self, version: &ModRef) -> Res<Acquire>;
    /// Newer versions of the given mods; refs from other sources are skipped.
    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>>;
}

/// The sources `def` names, without the ones in `off`.
pub fn shared(def: &GameDef, app: &Core, off: &[String]) -> Vec<Arc<dyn ModSource>> {
    let root = &app.state::<crate::settings::Shared>().root_dir;
    def.sources_on(off)
        .map(|s| -> Arc<dyn ModSource> {
            match *s {
                SourceDef::Workshop(id) => Arc::new(WorkshopSource::new(id, app.state::<SteamState>().items.clone(), crate::steam::webapi::load_key(root))),
                SourceDef::Nexus(n) => Arc::new(nexus::NexusSource::new(n.domain, n.id, nexus::load_key(root))),
                SourceDef::CurseForge(id) => Arc::new(curseforge::CurseForgeSource::new(id, curseforge::load_key(root))),
                SourceDef::Modrinth => Arc::new(modrinth::ModrinthSource::new(modrinth::load_token(root))),
            }
        })
        .collect()
}

/// APIs send `null` for empty fields, which `#[serde(default)]` alone does not accept.
pub(crate) fn or_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// The source of `fetch`, among a game's sources.
pub fn find<'a>(sources: &'a [Arc<dyn ModSource>], fetch: &ModRef) -> Res<&'a dyn ModSource> {
    sources.iter().find(|s| s.id() == fetch.source).map(|s| s.as_ref()).ok_or_else(|| format!("The source {} is not turned on for this game.", fetch.source))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    /// A Thunderstore `package-listing-index/` URL, or a plain `/api/v1/package/` list.
    pub listing_url: String,
    /// Base URL of the site's `/api/experimental/` endpoints (READMEs, profile codes).
    pub api_base: String,
}

pub const THUNDERSTORE: &str = "thunderstore";
pub const HEXIUM: &str = "hexium";

/// The communities Hexium mirrors.
const HEXIUM_COMMUNITIES: [&str; 1] = ["valheim"];

/// The sources every game of a Thunderstore community has: Thunderstore, and Hexium where it
/// mirrors the community.
pub fn builtin(community: &str) -> Vec<SourceConfig> {
    let mut all = vec![SourceConfig {
        id: THUNDERSTORE.into(),
        name: "Thunderstore".into(),
        listing_url: format!("https://thunderstore.io/c/{community}/api/v1/package-listing-index/"),
        api_base: "https://thunderstore.io".into(),
    }];
    if HEXIUM_COMMUNITIES.contains(&community) {
        // Hexium's /c/<community>/ listing is not filtered by community; its subdomain is.
        all.push(SourceConfig {
            id: HEXIUM.into(),
            name: "Hexium".into(),
            listing_url: format!("https://{community}.hexium.gg/api/v1/package-listing-index/"),
            api_base: "https://hexium.gg".into(),
        });
    }
    all
}

/// A Thunderstore community id, such as `valheim`.
pub fn is_community(c: &str) -> bool {
    !c.is_empty() && c.len() <= 64 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundListing {
    pub listing_url: String,
    pub api_base: String,
    pub packages: usize,
}

/// Finds a Thunderstore-compatible server's package listing for a community and counts its packages.
pub fn find_listing(base: &str, community: &str) -> Res<FoundListing> {
    let base = base.trim().trim_end_matches('/');
    check_url(base)?;
    if !is_community(community) {
        return Err("The community is a name like valheim.".into());
    }
    let candidates = [format!("{base}/c/{community}/api/v1/package-listing-index/"), format!("{base}/c/{community}/api/v1/package/")];
    let mut last = String::new();
    for url in candidates {
        match index::probe(&url) {
            Ok(packages) => return Ok(FoundListing { listing_url: url, api_base: base.to_string(), packages }),
            Err(e) => last = e,
        }
    }
    Err(format!("No Thunderstore-style package listing found there ({last})."))
}

/// What a Strata Mod Host server's "Add to Strata Modmanager" button asks for.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLink {
    /// The server's address, without a trailing slash.
    pub url: String,
    pub community: String,
    pub name: String,
}

impl SourceLink {
    /// Whether a source's listing URL is this server's listing of this community.
    pub fn is_listing(&self, listing_url: &str) -> bool {
        let prefix = format!("{}/c/{}/api/v1/", self.url, self.community).to_ascii_lowercase();
        listing_url.to_ascii_lowercase().starts_with(&prefix)
    }
}

pub fn is_source_link(arg: &str) -> bool {
    arg.trim().get(..9).is_some_and(|p| p.eq_ignore_ascii_case("strata://"))
}

/// Reads `strata://add-source?url=<server>&community=<id>&name=<site name>` (form-urlencoded).
pub fn parse_source_link(link: &str) -> Res<SourceLink> {
    let bad = |why: &str| format!("Not a usable mod source link: {why}.");
    let parsed = url::Url::parse(link.trim()).map_err(|_| bad("it could not be read"))?;
    let add_source = parsed.host_str().is_some_and(|h| h.eq_ignore_ascii_case("add-source")) && matches!(parsed.path(), "" | "/");
    if parsed.scheme() != "strata" || !add_source {
        return Err(bad("it is not an add-source link"));
    }
    let get = |key: &str| parsed.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let url = get("url").trim_end_matches('/').to_string();
    check_url(&url)?;
    let host = url::Url::parse(&url).ok().filter(|u| u.query().is_none() && u.fragment().is_none()).and_then(|u| u.host_str().map(str::to_string));
    let Some(host) = host.filter(|h| !h.is_empty()) else { return Err(bad("the server address is not a plain web address")) };
    let community = get("community");
    if !is_community(&community) {
        return Err(bad("it names no community"));
    }
    let name: String = get("name").chars().filter(|c| !c.is_control()).take(80).collect();
    let name = match name.trim() {
        "" => host,
        n => n.to_string(),
    };
    Ok(SourceLink { url, community, name })
}

/// Sources must use https, except a server on this machine. A user name or password in the address
/// is refused: `https://mods.example@other.example` reads like mods.example but goes to other.example.
pub fn check_url(url: &str) -> Res<()> {
    let parsed = url::Url::parse(url).map_err(|_| format!("{url} is not a web address."))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Use an address without a user name or password in it.".into());
    }
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) => Ok(()),
        _ => Err("Use an https:// address (plain http is only allowed for a server on this machine).".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_community, is_source_link, parse_source_link};

    #[test]
    fn source_links() {
        let l = parse_source_link("strata://add-source?url=https%3A%2F%2Fmods.example%2Fhost%2F&community=valheim&name=Our+Mods").unwrap();
        assert_eq!((l.url.as_str(), l.community.as_str(), l.name.as_str()), ("https://mods.example/host", "valheim", "Our Mods"));
        assert!(l.is_listing("https://Mods.Example/host/c/valheim/api/v1/package-listing-index/"));
        assert!(l.is_listing("https://mods.example/host/c/valheim/api/v1/package/"));
        assert!(!l.is_listing("https://mods.example/host/c/other/api/v1/package/"));
        assert!(!l.is_listing("https://mods.example/c/valheim/api/v1/package/"));

        let local = parse_source_link("STRATA://add-source/?url=http://127.0.0.1:8790&community=valheim").unwrap();
        assert_eq!(local.url, "http://127.0.0.1:8790");
        assert_eq!(local.name, "127.0.0.1", "the host stands in for a missing name");
        assert!(is_source_link(" STRATA://add-source?x") && !is_source_link("nxm://valheim/mods/1/files/2"));

        for bad in [
            "strata://add-source?url=http%3A%2F%2Fmods.example&community=valheim",
            "strata://add-source?url=https%3A%2F%2Fmods.trusted.example%40evil.example&community=valheim",
            "strata://add-source?url=https%3A%2F%2Fuser%3Apass%40mods.example&community=valheim",
            "strata://add-source?url=https%3A%2F%2F%3Apass%40mods.example&community=valheim",
            "strata://add-source?url=http%3A%2F%2F127.0.0.1%3A80%40evil.example&community=valheim",
            "strata://add-source?url=https%3A%2F%2Fmods.example%3Fa%3D1&community=valheim",
            "strata://add-source?url=https%3A%2F%2Fmods.example&community=val%2Fheim",
            "strata://add-source?url=https%3A%2F%2Fmods.example",
            "strata://remove-source?url=https%3A%2F%2Fmods.example&community=valheim",
            "strata://add-source/more?url=https%3A%2F%2Fmods.example&community=valheim",
            "nxm://add-source?url=https%3A%2F%2Fmods.example&community=valheim",
        ] {
            assert!(parse_source_link(bad).is_err(), "{bad}");
        }
        assert!(is_community("valheim") && is_community("lethal-company") && !is_community("") && !is_community("a b"));
    }

    #[test]
    fn urls() {
        assert!(super::check_url("https://mods.example").is_ok());
        assert!(super::check_url("http://localhost:8080").is_ok());
        assert!(super::check_url("http://127.0.0.1").is_ok());
        assert!(super::check_url("http://localhost.evil.com").is_err());
        assert!(super::check_url("http://mods.example").is_err());
        assert!(super::check_url("file:///c:/x").is_err());
        assert!(super::check_url("http://[::1]:8080").is_ok());
        assert!(super::check_url("HTTP://LOCALHOST:8080").is_ok());
        assert!(super::check_url("https://mods.trusted.example@evil.example").is_err());
        assert!(super::check_url("http://127.0.0.1:80@evil.example").is_err(), "plain http to another host");
        assert!(super::check_url("https://").is_err());
    }
}

/// Searches each kind of source on the live sites. Run with `cargo test --release -- --ignored
/// --nocapture`. CurseForge needs a key (see `curseforge::live`) and the Workshop the user's Steam
/// Web API key, in `STEAM_WEB_API_KEY` or Strata's own setting; each is skipped without one.
#[cfg(test)]
mod live_search {
    use super::search::Sort;
    use super::*;
    use std::path::Path;

    fn names(page: &SearchPage) -> Vec<&str> {
        page.mods.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    #[ignore]
    fn every_kind_of_source() {
        let nexus = nexus::NexusSource::new("valheim", 3667, None);
        let page = nexus.search(&SearchQuery { text: "jotunn".into(), limit: 5, ..Default::default() }).unwrap();
        println!("Nexus: {} for jotunn: {:?}", page.total, names(&page));
        assert!(page.mods.iter().any(|m| m.name.to_lowercase().contains("jotunn") || m.name.contains("Jötunn")));
        assert!(page.mods.iter().all(|m| m.page.as_deref().is_some_and(|p| p.contains("/valheim/mods/"))));

        let modrinth = modrinth::ModrinthSource::new(None);
        let q = SearchQuery { text: "sodium".into(), kind: Some("mod".into()), game_version: Some("1.21.1".into()), loaders: vec!["fabric".into()], limit: 5, ..Default::default() };
        let page = modrinth.search(&q).unwrap();
        println!("Modrinth: {} for sodium: {:?}", page.total, names(&page));
        assert!(page.mods.len() <= 5 && names(&page).contains(&"Sodium"));
        assert!(modrinth.search(&SearchQuery { sort: Sort::Name, ..Default::default() }).is_err());

        match curseforge::live::test_key().or_else(|| curseforge::load_key(Path::new("."))) {
            Some(key) => {
                let cf = curseforge::CurseForgeSource::new(432, Some(key));
                let page = cf.search(&SearchQuery { text: "jei".into(), sort: Sort::Downloads, limit: 10, ..Default::default() }).unwrap();
                println!("CurseForge: {} for jei: {:?}", page.total, names(&page));
                assert!(page.mods.len() <= 10 && page.mods.iter().any(|m| m.name.contains("Just Enough Items")));
            }
            None => println!("CurseForge SKIPPED: no key"),
        }

        match std::env::var("STEAM_WEB_API_KEY").ok().or_else(|| crate::steam::webapi::load_key(Path::new("."))) {
            Some(key) => {
                crate::steam::webapi::check_key(&key).unwrap();
                let ws = WorkshopSource::new(294100, Default::default(), Some(key));
                let page = ws.search(&SearchQuery { text: "harmony".into(), limit: 10, ..Default::default() }).unwrap();
                println!("Workshop: {} for harmony: {:?}", page.total, names(&page));
                assert!(names(&page).contains(&"Harmony"));
                let newest = ws.search(&SearchQuery { sort: Sort::Created, limit: 3, ..Default::default() }).unwrap();
                assert_eq!(newest.mods.len(), 3);
            }
            None => println!("Workshop SKIPPED: no Steam Web API key"),
        }
        assert!(crate::steam::webapi::check_key("not-a-key").is_err());
    }
}
