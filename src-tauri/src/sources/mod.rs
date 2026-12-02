//! Where mods come from: Thunderstore-style package indexes (Thunderstore, Hexium, custom
//! servers), Nexus Mods, and local folders.

pub mod index;
pub mod markdown;
pub mod nexus;
pub mod resolve;
pub mod search;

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

/// Sources must use https, except a server on this machine.
pub fn check_url(url: &str) -> crate::util::Res<()> {
    let lower = url.to_ascii_lowercase();
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|p| lower.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/'])));
    if lower.starts_with("https://") || local {
        Ok(())
    } else {
        Err("Use an https:// address (plain http is only allowed for a server on this machine).".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn urls() {
        assert!(super::check_url("https://mods.example").is_ok());
        assert!(super::check_url("http://localhost:8080").is_ok());
        assert!(super::check_url("http://127.0.0.1").is_ok());
        assert!(super::check_url("http://localhost.evil.com").is_err());
        assert!(super::check_url("http://mods.example").is_err());
        assert!(super::check_url("file:///c:/x").is_err());
    }
}
