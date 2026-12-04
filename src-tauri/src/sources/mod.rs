//! Where mods come from: Thunderstore-style package indexes (Thunderstore, Hexium, custom
//! servers), Nexus Mods, and local folders.

pub mod index;
pub mod markdown;
pub mod modhost;
pub mod nexus;
pub mod resolve;
pub mod search;

use crate::util::Res;
use serde::{Deserialize, Serialize};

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

/// The sources every game of a Thunderstore community has.
pub fn builtin(community: &str) -> Vec<SourceConfig> {
    vec![
        SourceConfig {
            id: THUNDERSTORE.into(),
            name: "Thunderstore".into(),
            listing_url: format!("https://thunderstore.io/c/{community}/api/v1/package-listing-index/"),
            api_base: "https://thunderstore.io".into(),
        },
        // Hexium's /c/<community>/ listing is not filtered by community; its subdomain is.
        SourceConfig {
            id: HEXIUM.into(),
            name: "Hexium".into(),
            listing_url: format!("https://{community}.hexium.gg/api/v1/package-listing-index/"),
            api_base: "https://hexium.gg".into(),
        },
    ]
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
    let parsed = tauri::Url::parse(link.trim()).map_err(|_| bad("it could not be read"))?;
    let add_source = parsed.host_str().is_some_and(|h| h.eq_ignore_ascii_case("add-source")) && matches!(parsed.path(), "" | "/");
    if parsed.scheme() != "strata" || !add_source {
        return Err(bad("it is not an add-source link"));
    }
    let get = |key: &str| parsed.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let url = get("url").trim_end_matches('/').to_string();
    check_url(&url)?;
    let host = tauri::Url::parse(&url).ok().filter(|u| u.query().is_none() && u.fragment().is_none()).and_then(|u| u.host_str().map(str::to_string));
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
    let parsed = tauri::Url::parse(url).map_err(|_| format!("{url} is not a web address."))?;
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
