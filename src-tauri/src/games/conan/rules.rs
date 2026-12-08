//! The user's own load order rules: mods set to load before or after all others.

use super::game::Settings;
use crate::common::mods::{Issue, IssueKind};
use crate::common::order::SortResult;
use crate::common::Severity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    First,
    Anywhere,
    Last,
}

fn place(s: &Settings, key: &str) -> Place {
    if s.load_first.iter().any(|k| k == key) {
        Place::First
    } else if s.load_last.iter().any(|k| k == key) {
        Place::Last
    } else {
        Place::Anywhere
    }
}

/// The list with the mods set to load first at the top and those set to load last at the
/// bottom, each group in the order it had.
pub fn sort(s: &Settings, keys: &[String]) -> SortResult {
    let mut order = keys.to_vec();
    order.sort_by_key(|k| place(s, k));
    let moved = order.iter().zip(keys).filter(|(a, b)| a != b).count();
    SortResult { order, moved, ignored: Vec::new() }
}

/// A problem for each mod set to load first or last that another mod loads before or after.
pub fn check(s: &Settings, keys: &[String], label: impl Fn(&str) -> String) -> Vec<Issue> {
    let places: Vec<Place> = keys.iter().map(|k| place(s, k)).collect();
    let mut issues = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let (other, text) = match places[i] {
            Place::First => (places[..i].iter().position(|p| *p != Place::First), "Set to load first, but {} loads before it."),
            Place::Last => (places[i + 1..].iter().rposition(|p| *p != Place::Last).map(|j| i + 1 + j), "Set to load last, but {} loads after it."),
            Place::Anywhere => (None, ""),
        };
        if let Some(j) = other {
            issues.push(Issue::new(Severity::Warning, IssueKind::LoadOrder, Some(key), text.replace("{}", &label(&keys[j]))).other(&keys[j]));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_mods_go_to_the_ends_and_others_keep_their_order() {
        let s = Settings { load_first: vec!["f".into()], load_last: vec!["l1".into(), "l2".into()], ..Default::default() };
        let keys: Vec<String> = ["l2", "a", "f", "b", "l1", "c"].map(String::from).to_vec();
        let found: Vec<(String, Option<String>)> = check(&s, &keys, str::to_string).into_iter().map(|i| (i.key.unwrap(), i.other)).collect();
        assert_eq!(found, [("l2".into(), Some("c".into())), ("f".into(), Some("l2".into())), ("l1".into(), Some("c".into()))]);
        let r = sort(&s, &keys);
        assert_eq!(r.order, ["f", "a", "b", "c", "l2", "l1"]);
        assert!(check(&s, &r.order, str::to_string).is_empty());
        assert_eq!(sort(&s, &r.order).moved, 0);
    }
}
