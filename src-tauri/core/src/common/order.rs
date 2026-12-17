//! A game whose mods load in the order of its profile's list.

use super::mods::{Issue, RuleSource};
use crate::context::Core;
use crate::util::Res;
use serde::Serialize;
use ts_rs::TS;

pub trait LoadOrder: Send + Sync {
    /// The profile's list of mod keys in load order, as `check` and `sort` take it.
    fn order(&self, app: &Core, profile: &str) -> Res<Vec<String>>;
    /// Saves the profile's list in this order, which holds the same keys as `order` gave.
    fn save_order(&self, app: &Core, profile: &str, keys: &[String]) -> Res<()>;
    /// The problems of a list of mod keys in load order.
    fn check(&self, app: &Core, keys: &[String]) -> Res<Vec<Issue>>;
    /// Sorts the list. `method` is one the game's UI offers; none is the user's default.
    fn sort(&self, _app: &Core, _keys: &[String], _method: Option<&str>) -> Res<SortResult> {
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

/// `items` in the order of `keys`, which must name each item once.
pub fn reorder<T>(items: Vec<T>, key: impl Fn(&T) -> &str, keys: &[String]) -> Res<Vec<T>> {
    let changed = || "The profile's list changed while it was being sorted. Sort it again.".to_string();
    if items.len() != keys.len() {
        return Err(changed());
    }
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    keys.iter()
        .map(|k| {
            let at = slots.iter().position(|s| s.as_ref().is_some_and(|i| key(i).eq_ignore_ascii_case(k))).ok_or_else(changed)?;
            Ok(slots[at].take().unwrap())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorders_by_key() {
        let items = vec![("a", 1), ("B", 2), ("c", 3)];
        let keys = ["c", "b", "a"].map(String::from);
        assert_eq!(reorder(items.clone(), |i| i.0, &keys).unwrap(), vec![("c", 3), ("B", 2), ("a", 1)]);
        assert!(reorder(items.clone(), |i| i.0, &keys[..2]).is_err());
        assert!(reorder(items, |i| i.0, &["c", "b", "d"].map(String::from)).is_err());
    }
}
