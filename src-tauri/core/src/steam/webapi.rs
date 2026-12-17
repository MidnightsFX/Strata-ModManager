use crate::util::Res;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const DETAILS_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
const COLLECTION_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetCollectionDetails/v1/";
const QUERY_URL: &str = "https://api.steampowered.com/IPublishedFileService/QueryFiles/v1/";
const FILE_DETAILS_URL: &str = "https://api.steampowered.com/IPublishedFileService/GetDetails/v1/";

pub fn load_key(data: &Path) -> Option<String> {
    crate::secrets::load(data, "steam-web-api-key", "steam-key")
}

pub fn save_key(data: &Path, key: Option<&str>) -> Res<()> {
    crate::secrets::save(data, "steam-web-api-key", "steam-key", key)
}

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

/// Steam's `EPublishedFileQueryType`s that Workshop search orders by.
pub mod order {
    pub const VOTES: u32 = 0;
    pub const NEWEST: u32 = 1;
    pub const TREND: u32 = 3;
    pub const SUBSCRIPTIONS: u32 = 9;
    pub const TEXT: u32 = 12;
    pub const UPDATED: u32 = 21;
}

pub struct ItemQuery<'a> {
    pub app_id: u32,
    pub text: &'a str,
    /// One of `order`.
    pub order: u32,
    /// Items with any of these tags.
    pub tags: &'a [String],
    /// From 1.
    pub page: usize,
    pub per_page: usize,
}

#[derive(Deserialize)]
struct QueryEnvelope {
    response: QueryResponse,
}

#[derive(Deserialize)]
struct QueryResponse {
    #[serde(default)]
    total: usize,
    #[serde(default)]
    publishedfiledetails: Vec<RawFile>,
}

/// An item as `IPublishedFileService` describes it, which names some fields differently from
/// `ISteamRemoteStorage`.
#[derive(Deserialize)]
struct RawFile {
    publishedfileid: String,
    #[serde(default = "found")]
    result: i32,
    #[serde(default)]
    title: String,
    preview_url: Option<String>,
    time_updated: Option<i64>,
    time_created: Option<i64>,
    #[serde(default, deserialize_with = "num_or_str")]
    file_size: Option<u64>,
    #[serde(default, deserialize_with = "num_or_str")]
    subscriptions: Option<u64>,
    #[serde(default, deserialize_with = "num_or_str")]
    favorited: Option<u64>,
    consumer_appid: Option<u32>,
    #[serde(default)]
    tags: Vec<RawTag>,
    #[serde(default)]
    short_description: String,
    #[serde(default)]
    file_description: String,
    #[serde(default)]
    children: Vec<RawFileChild>,
}

fn found() -> i32 {
    1
}

#[derive(Deserialize)]
struct RawFileChild {
    publishedfileid: String,
    /// 0 for an item.
    #[serde(default)]
    file_type: u32,
}

impl From<RawFile> for WorkshopItem {
    fn from(f: RawFile) -> Self {
        WorkshopItem {
            id: f.publishedfileid,
            found: f.result == 1,
            title: f.title,
            preview_url: f.preview_url.filter(|u| !u.is_empty()),
            time_updated: f.time_updated,
            time_created: f.time_created,
            file_size: f.file_size,
            subscriptions: f.subscriptions,
            favorited: f.favorited,
            app_id: f.consumer_appid,
            tags: f.tags.into_iter().map(|t| t.tag).collect(),
            description: if f.short_description.is_empty() { f.file_description } else { f.short_description },
        }
    }
}

fn keyed(r: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, String> {
    r.map_err(|e| match e {
        ureq::Error::Status(401 | 403, _) => "Steam did not accept the Web API key.".to_string(),
        e => format!("Steam did not answer: {e}"),
    })
}

/// One page of the game's Workshop items, and how many match. Items, not collections.
pub fn query_files(key: &str, q: &ItemQuery) -> Res<(usize, Vec<WorkshopItem>)> {
    let mut req = agent()
        .get(QUERY_URL)
        .query("key", key)
        .query("appid", &q.app_id.to_string())
        .query("query_type", &q.order.to_string())
        .query("page", &q.page.max(1).to_string())
        .query("numperpage", &q.per_page.clamp(1, 100).to_string())
        .query("filetype", "0")
        .query("return_tags", "true")
        .query("return_short_description", "true")
        .query("match_all_tags", "false");
    if !q.text.trim().is_empty() {
        req = req.query("search_text", q.text.trim());
    }
    if q.order == order::TREND {
        req = req.query("days", "7");
    }
    for (i, t) in q.tags.iter().enumerate() {
        req = req.query(&format!("requiredtags[{i}]"), t);
    }
    let env: QueryEnvelope = keyed(req.call())?.into_json().map_err(|e| format!("Unexpected answer from Steam: {e}"))?;
    Ok((env.response.total, env.response.publishedfiledetails.into_iter().map(WorkshopItem::from).collect()))
}

pub fn check_key(key: &str) -> Res<()> {
    query_files(key, &ItemQuery { app_id: 294100, text: "", order: order::TREND, tags: &[], page: 1, per_page: 1 }).map(|_| ())
}

/// The Workshop items each item requires, which Steam lists as its children.
pub fn item_children(key: &str, ids: &[String]) -> Res<HashMap<String, Vec<String>>> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(100) {
        let mut req = agent().get(FILE_DETAILS_URL).query("key", key).query("includechildren", "true");
        for (i, id) in chunk.iter().enumerate() {
            req = req.query(&format!("publishedfileids[{i}]"), id);
        }
        let env: QueryEnvelope = keyed(req.call())?.into_json().map_err(|e| format!("Unexpected answer from Steam: {e}"))?;
        for f in env.response.publishedfiledetails.into_iter().filter(|f| f.result == 1) {
            out.insert(f.publishedfileid, f.children.into_iter().filter(|c| c.file_type == 0).map(|c| c.publishedfileid).collect());
        }
    }
    Ok(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_search_answers_read_as_items() {
        let env: QueryEnvelope = serde_json::from_str(
            r#"{"response":{"total":1234,"publishedfiledetails":[
              {"result":1,"publishedfileid":"2009463077","creator":"76561198000000000","creator_appid":294100,"consumer_appid":294100,"file_size":"1048576","preview_url":"https://images.example/x.png","title":"Harmony","short_description":"[h1]Harmony[/h1]\nA library","time_created":1580000000,"time_updated":1700000000,"subscriptions":1234567,"favorited":4567,"tags":[{"tag":"Mod","display_name":"Mod"},{"tag":"1.5","display_name":"1.5"}]},
              {"result":9,"publishedfileid":"1"}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(env.response.total, 1234);
        let items: Vec<WorkshopItem> = env.response.publishedfiledetails.into_iter().map(WorkshopItem::from).collect();
        let h = &items[0];
        assert!(h.found && !items[1].found);
        assert_eq!((h.id.as_str(), h.title.as_str(), h.app_id, h.file_size, h.subscriptions), ("2009463077", "Harmony", Some(294100), Some(1048576), Some(1234567)));
        assert_eq!((h.tags.clone(), h.description.as_str()), (vec!["Mod".to_string(), "1.5".to_string()], "[h1]Harmony[/h1]\nA library"));
    }

    #[test]
    fn requirements_are_an_items_children() {
        let env: QueryEnvelope = serde_json::from_str(
            r#"{"response":{"publishedfiledetails":[
              {"result":1,"publishedfileid":"10","num_children":2,"children":[{"publishedfileid":"11","sortorder":1,"file_type":0},{"publishedfileid":"12","sortorder":2,"file_type":2}]},
              {"result":1,"publishedfileid":"20"}
            ]}}"#,
        )
        .unwrap();
        let kids: Vec<(String, Vec<String>)> = env.response.publishedfiledetails.into_iter().map(|f| (f.publishedfileid, f.children.into_iter().filter(|c| c.file_type == 0).map(|c| c.publishedfileid).collect())).collect();
        assert_eq!(kids, [("10".to_string(), vec!["11".to_string()]), ("20".to_string(), vec![])]);
    }
}
