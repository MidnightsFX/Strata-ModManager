//! Public Steam Web API calls that need no API key.

use serde::{Deserialize, Serialize};
use std::time::Duration;

const DETAILS_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
const COLLECTION_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetCollectionDetails/v1/";

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Strata/", env!("CARGO_PKG_VERSION")))
        .build()
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopItem {
    pub id: String,
    /// False when Steam has no such item, or it is private or removed.
    pub found: bool,
    pub title: String,
    pub preview_url: Option<String>,
    pub time_updated: Option<i64>,
    pub time_created: Option<i64>,
    pub file_size: Option<u64>,
    pub subscriptions: Option<u64>,
    pub favorited: Option<u64>,
    pub app_id: Option<u32>,
    pub tags: Vec<String>,
    pub description: String,
}

#[derive(Deserialize)]
struct DetailsEnvelope {
    response: DetailsResponse,
}

#[derive(Deserialize)]
struct DetailsResponse {
    #[serde(default)]
    publishedfiledetails: Vec<RawDetails>,
}

#[derive(Deserialize)]
struct RawTag {
    tag: String,
}

#[derive(Deserialize)]
struct RawDetails {
    publishedfileid: String,
    result: i32,
    #[serde(default)]
    title: String,
    preview_url: Option<String>,
    time_updated: Option<i64>,
    time_created: Option<i64>,
    #[serde(default, deserialize_with = "num_or_str")]
    file_size: Option<u64>,
    subscriptions: Option<u64>,
    favorited: Option<u64>,
    consumer_app_id: Option<u32>,
    #[serde(default)]
    tags: Vec<RawTag>,
    #[serde(default)]
    description: String,
}

/// Steam returns `file_size` as a string for some items and a number for others.
fn num_or_str<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.parse().ok(),
        _ => None,
    })
}

/// Details for any number of items, fetched in batches of 100.
pub fn item_details(ids: &[String]) -> Result<Vec<WorkshopItem>, String> {
    let agent = agent();
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(100) {
        let mut form: Vec<(String, String)> = vec![("itemcount".into(), chunk.len().to_string())];
        for (i, id) in chunk.iter().enumerate() {
            form.push((format!("publishedfileids[{i}]"), id.clone()));
        }
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let env: DetailsEnvelope = agent
            .post(DETAILS_URL)
            .send_form(&pairs)
            .map_err(|e| format!("Steam did not answer: {e}"))?
            .into_json()
            .map_err(|e| format!("Unexpected answer from Steam: {e}"))?;
        for raw in env.response.publishedfiledetails {
            let found = raw.result == 1;
            out.push(WorkshopItem {
                id: raw.publishedfileid,
                found,
                title: raw.title,
                preview_url: raw.preview_url.filter(|u| !u.is_empty()),
                time_updated: raw.time_updated,
                time_created: raw.time_created,
                file_size: raw.file_size,
                subscriptions: raw.subscriptions,
                favorited: raw.favorited,
                app_id: raw.consumer_app_id,
                tags: raw.tags.into_iter().map(|t| t.tag).collect(),
                description: raw.description,
            });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct CollectionEnvelope {
    response: CollectionResponse,
}

#[derive(Deserialize)]
struct CollectionResponse {
    #[serde(default)]
    collectiondetails: Vec<RawCollection>,
}

#[derive(Deserialize)]
struct RawCollection {
    result: i32,
    #[serde(default)]
    children: Vec<RawChild>,
}

#[derive(Deserialize)]
struct RawChild {
    publishedfileid: String,
    #[serde(default)]
    sortorder: i64,
    /// 0 for an item; 2 for a collection the collection links to.
    #[serde(default)]
    filetype: u32,
}

/// The item ids in a Workshop collection, in the collection's order. Collections it links to are
/// left out.
pub fn collection_items(collection_id: &str) -> Result<Vec<String>, String> {
    let env: CollectionEnvelope = agent()
        .post(COLLECTION_URL)
        .send_form(&[("collectioncount", "1"), ("publishedfileids[0]", collection_id)])
        .map_err(|e| format!("Steam did not answer: {e}"))?
        .into_json()
        .map_err(|e| format!("Unexpected answer from Steam: {e}"))?;
    let col = env
        .response
        .collectiondetails
        .into_iter()
        .next()
        .filter(|c| c.result == 1)
        .ok_or_else(|| format!("{collection_id} is not a public Workshop collection"))?;
    let mut children = col.children;
    children.sort_by_key(|c| c.sortorder);
    Ok(children.into_iter().filter(|c| c.filetype == 0).map(|c| c.publishedfileid).collect())
}

/// Downloads a text file such as the community rules database.
pub fn get_text(url: &str) -> Result<String, String> {
    agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?
        .into_string()
        .map_err(|e| format!("Download failed: {e}"))
}

pub fn download_to(url: &str, dest: &std::path::Path) -> Result<(), String> {
    let resp = agent().get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    std::io::copy(&mut resp.into_reader(), &mut file).map_err(|e| format!("Download failed: {e}"))?;
    Ok(())
}
