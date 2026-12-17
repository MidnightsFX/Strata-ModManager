//! The Workshop items a mod requires. Steam's Web API returns them only with a key, and the
//! Workshop page refuses most programs, so they come from the Steam client through the Steam
//! worker, and are kept until the mod changes.

use super::game::APP_ID;
use crate::steam::client::{self, WorkerEvent};
use crate::steam::webapi;
use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Requires {
    /// The mod's update time when Steam was asked.
    pub updated: Option<i64>,
    /// (Workshop id, name).
    pub items: Vec<(String, String)>,
}

/// Workshop id → what it requires.
pub type Cache = HashMap<String, Requires>;

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("required.json")
}

pub fn load(data_dir: &Path) -> Cache {
    read_json(&path(data_dir)).unwrap_or_default()
}

/// The children Steam reported, by item.
fn children(events: Vec<WorkerEvent>) -> HashMap<String, Vec<String>> {
    events
        .into_iter()
        .filter_map(|e| match e {
            WorkerEvent::Children { id, children } => Some((id, children)),
            _ => None,
        })
        .collect()
}

/// Asks Steam what `items` (Workshop id, update time) require, for those the cache lacks or has
/// for an older version, or all of them with `refresh`. Returns the ids Steam did not know.
pub fn fetch(data_dir: &Path, cache: &mut Cache, items: &[(String, Option<i64>)], refresh: bool) -> Res<Vec<String>> {
    let wanted: Vec<&(String, Option<i64>)> = items.iter().filter(|(id, updated)| refresh || cache.get(id).is_none_or(|r| r.updated != *updated)).collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = wanted.iter().map(|(id, _)| id.clone()).collect();
    let mut found = children(client::run("children", APP_ID, &ids, |_| {})?);
    let mut needed: Vec<String> = found.values().flatten().cloned().collect();
    needed.sort();
    needed.dedup();
    let names: HashMap<String, String> = if needed.is_empty() { HashMap::new() } else { webapi::item_details(&needed).unwrap_or_default().into_iter().map(|i| (i.id, i.title)).collect() };
    let mut failed = Vec::new();
    for (id, updated) in wanted {
        match found.remove(id) {
            Some(list) => {
                let items = list.into_iter().map(|c| (c.clone(), names.get(&c).cloned().unwrap_or_default())).collect();
                cache.insert(id.clone(), Requires { updated: *updated, items });
            }
            None => failed.push(id.clone()),
        }
    }
    write_json(&path(data_dir), cache)?;
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_children_steam_reported() {
        let events = vec![
            WorkerEvent::Ready,
            WorkerEvent::Children { id: "1".into(), children: vec!["2".into(), "3".into()] },
            WorkerEvent::Children { id: "4".into(), children: vec![] },
            WorkerEvent::Done,
        ];
        let c = children(events);
        assert_eq!(c["1"], ["2", "3"]);
        assert!(c["4"].is_empty() && c.len() == 2);
    }
}
