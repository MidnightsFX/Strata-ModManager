use super::webapi::{self, order, ItemQuery, WorkshopItem};
use crate::common::mods::{ModRef, WORKSHOP};
use crate::sources::search::Sort;
use crate::sources::{markdown, Acquire, Like, ModSource, SearchPage, SearchQuery, SourceMod, SourceUpdate};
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
    key: Option<String>,
}

impl WorkshopSource {
    pub fn new(app: u32, items: Arc<ItemCache>, key: Option<String>) -> Self {
        WorkshopSource { app, items, key }
    }
}

/// An item without its description.
fn source_mod(i: WorkshopItem) -> SourceMod {
    SourceMod {
        fetch: ModRef::workshop(&i.id),
        page: Some(item_page(&i.id)),
        name: i.title,
        icon: i.preview_url,
        categories: i.tags,
        version: i.time_updated.map(|t| t.to_string()),
        created: i.time_created,
        updated: i.time_updated,
        downloads: i.subscriptions,
        rating: i.favorited.map(|f| f as i64),
        size: i.file_size,
        ..Default::default()
    }
}

/// The first line of a Workshop description, without its markup.
fn summary(description: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in description.chars() {
        match c {
            '[' => tag = true,
            ']' if tag => tag = false,
            _ if tag => {}
            '\n' | '\r' if !out.trim().is_empty() => break,
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl ModSource for WorkshopSource {
    fn id(&self) -> &str {
        WORKSHOP
    }

    fn details(&self, id: &str) -> Res<Option<SourceMod>> {
        let Some(i) = self.items.get(&[id.to_string()], false)?.into_iter().next().filter(|i| i.found) else { return Ok(None) };
        let description = (!i.description.is_empty()).then(|| markdown::workshop_to_html(&i.description));
        Ok(Some(SourceMod { description, ..source_mod(i) }))
    }

    /// Steam serves whole pages, so an offset inside a page starts at the page's beginning and
    /// skips ahead.
    fn search(&self, q: &SearchQuery) -> Res<SearchPage> {
        let key = self.key.as_deref().ok_or("Add your Steam Web API key in Settings first: Steam needs it to search the Workshop.")?;
        let order = match q.sort {
            Sort::Relevance if q.text.trim().is_empty() => order::TREND,
            Sort::Relevance => order::TEXT,
            Sort::Downloads => order::SUBSCRIPTIONS,
            Sort::Rating => order::VOTES,
            Sort::Updated => order::UPDATED,
            Sort::Created => order::NEWEST,
            Sort::Name => return Err("The Workshop cannot sort by name.".into()),
        };
        let per_page = if q.limit == 0 { 50 } else { q.limit.min(100) };
        let query = ItemQuery { app_id: self.app, text: &q.text, order, tags: &q.categories, page: q.offset / per_page + 1, per_page };
        let (total, items) = webapi::query_files(key, &query)?;
        let mods = items
            .into_iter()
            .filter(|i| i.found)
            .skip(q.offset % per_page)
            .map(|i| {
                let summary = summary(&i.description);
                SourceMod { summary, ..source_mod(i) }
            })
            .collect();
        Ok(SearchPage { total, mods })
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_summary_is_the_first_line_without_markup() {
        assert_eq!(super::summary("[h1]Harmony[/h1]\nA library"), "Harmony");
        assert_eq!(super::summary("\n\n  [b]Big[/b]  mod  [url=https://x]link[/url]\r\nmore"), "Big mod link");
        assert_eq!(super::summary(""), "");
    }
}
