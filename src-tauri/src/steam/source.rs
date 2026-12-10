//! Steam Workshop items as a mod source. Browsing stays in the Workshop webview: finding items
//! needs a Web API key.

use super::webapi::{self, WorkshopItem};
use crate::common::mods::{ModRef, WORKSHOP};
use crate::sources::{markdown, Acquire, Like, ModSource, SourceMod, SourceUpdate};
use crate::util::Res;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Workshop item details fetched this session; item ids are the same for every game.
#[derive(Default)]
pub struct ItemCache(Mutex<HashMap<String, WorkshopItem>>);

impl ItemCache {
    /// Fetches the items not yet known, or all of them with `refresh`.
    pub fn get(&self, ids: &[String], refresh: bool) -> Res<Vec<WorkshopItem>> {
        let lock = || self.0.lock().unwrap_or_else(|e| e.into_inner());
        let missing: Vec<String> = {
            let cache = lock();
            ids.iter().filter(|id| refresh || !cache.contains_key(*id)).cloned().collect()
        };
        if !missing.is_empty() {
            let fetched = webapi::item_details(&missing)?;
            let mut cache = lock();
            for item in fetched {
                cache.insert(item.id.clone(), item);
            }
        }
        let cache = lock();
        Ok(ids.iter().filter_map(|id| cache.get(id).cloned()).collect())
    }
}

pub fn item_page(id: &str) -> String {
    format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}")
}

/// Items voted up this session. Asking Steam for a vote means starting the Steam helper, which
/// shows the user as playing the game, so it is not asked just to draw a button.
static VOTED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// `ModRef` versions are the item's update time, which is all Steam says about versions.
pub struct WorkshopSource {
    app: u32,
    items: Arc<ItemCache>,
}

impl WorkshopSource {
    pub fn new(app: u32, items: Arc<ItemCache>) -> Self {
        WorkshopSource { app, items }
    }
}

impl ModSource for WorkshopSource {
    fn id(&self) -> &str {
        WORKSHOP
    }

    fn details(&self, id: &str) -> Res<Option<SourceMod>> {
        let Some(i) = self.items.get(&[id.to_string()], false)?.into_iter().next().filter(|i| i.found) else { return Ok(None) };
        Ok(Some(SourceMod {
            fetch: ModRef::workshop(id),
            name: i.title,
            description: (!i.description.is_empty()).then(|| markdown::workshop_to_html(&i.description)),
            icon: i.preview_url,
            page: Some(item_page(id)),
            categories: i.tags,
            version: i.time_updated.map(|t| t.to_string()),
            created: i.time_created,
            updated: i.time_updated,
            downloads: i.subscriptions,
            rating: i.favorited.map(|f| f as i64),
            size: i.file_size,
            ..Default::default()
        }))
    }

    fn page(&self, id: &str) -> Res<Option<String>> {
        Ok(Some(item_page(id)))
    }

    /// Steam has no way to take a vote back, only to vote down, which is not the same.
    fn like(&self, id: &str) -> Res<Like> {
        let voted = VOTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|v| v.contains(id));
        Ok(Like::here(voted.then_some(true), false))
    }

    fn set_like(&self, id: &str, _version: Option<&str>, on: bool) -> Res<Like> {
        if !on {
            return Err("A Workshop vote can only be changed on the item's page.".into());
        }
        super::client::vote_up(self.app, id)?;
        VOTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(id.to_string());
        Ok(Like::here(Some(true), false))
    }

    fn acquire(&self, r: &ModRef) -> Res<Acquire> {
        Ok(Acquire::Steam { app: self.app, item: r.id.clone() })
    }

    /// Items Steam changed more than a minute after the installed copy.
    fn updates(&self, installed: &[ModRef]) -> Res<Vec<SourceUpdate>> {
        let have: Vec<(&ModRef, i64)> = installed.iter().filter(|r| r.source == WORKSHOP).filter_map(|r| Some((r, r.version.as_deref()?.parse().ok()?))).collect();
        let ids: Vec<String> = have.iter().map(|(r, _)| r.id.clone()).collect();
        let items: HashMap<String, WorkshopItem> = self.items.get(&ids, true)?.into_iter().map(|i| (i.id.clone(), i)).collect();
        Ok(have
            .into_iter()
            .filter_map(|(r, local)| {
                let updated = items.get(&r.id)?.time_updated.filter(|t| *t > local + 60)?;
                Some(SourceUpdate { current: r.clone(), latest: ModRef { version: Some(updated.to_string()), ..r.clone() }, version: updated.to_string() })
            })
            .collect())
    }
}
