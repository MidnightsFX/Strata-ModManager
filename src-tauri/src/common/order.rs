//! A game whose mods load in the order of its profile's list.

use super::mods::{Issue, RuleSource};
use crate::util::Res;
use serde::Serialize;
use tauri::AppHandle;
use ts_rs::TS;

pub trait LoadOrder: Send + Sync {
    /// The problems of a list of mod keys in load order.
    fn check(&self, app: &AppHandle, keys: &[String]) -> Res<Vec<Issue>>;
    /// Sorts the list. `method` is one the game's UI offers; none is the user's default.
    fn sort(&self, _app: &AppHandle, _keys: &[String], _method: Option<&str>) -> Res<SortResult> {
        Err("This game's mods are put in order by hand.".into())
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IgnoredRule {
    pub before: String,
    pub after: String,
    pub source: RuleSource,
    /// The loop the rule was part of, in load order.
    pub cycle: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SortResult {
    pub order: Vec<String>,
    /// How many mods ended up in a different position.
    pub moved: usize,
    /// Rules that were left out because they contradicted stronger ones.
    pub ignored: Vec<IgnoredRule>,
}
