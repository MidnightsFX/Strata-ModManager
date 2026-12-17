//! The problems of a profile's list of mods.

use super::game::Edition;
use super::scan::{Catalog, LOCAL};
use crate::common::mods::{Issue, IssueKind, ModRef};
use crate::common::Severity;
use std::collections::{HashMap, HashSet};

pub(super) fn label(c: &Catalog, key: &str) -> String {
    match c.get(key) {
        Some(m) => m.name.clone(),
        None if key.starts_with(LOCAL) => key[LOCAL.len()..].to_string(),
        None => format!("Workshop item {key}"),
    }
}

pub fn check(c: &Catalog, keys: &[String]) -> Vec<Issue> {
    let mut issues = Vec::new();
    let active: HashSet<&str> = keys.iter().map(String::as_str).collect();
    let mut folders: HashMap<String, &str> = HashMap::new();
    let other_edition = if c.edition == Edition::Enhanced { "Legacy" } else { "Enhanced" };
    for key in keys {
        let port = c.ports.get(key).filter(|p| *p != key);
        let Some(m) = c.get(key) else {
            let mut i = Issue::new(Severity::Error, IssueKind::NotInstalled, Some(key), "Not installed.".into());
            if let Some(p) = port {
                i.message = format!("Not installed. It was ported to Enhanced as {}, which is.", label(c, p));
                i = i.other(p);
            } else if !key.starts_with(LOCAL) {
                i.fetch = Some(ModRef::workshop(key));
            }
            issues.push(i);
            continue;
        };
        if let Some(problem) = &m.problem {
            issues.push(Issue::new(Severity::Error, IssueKind::Unusable, Some(key), problem.clone()));
            continue;
        }
        if !m.supports_current {
            let mut i = Issue::new(Severity::Warning, IssueKind::WrongVersion, Some(key), format!("Made for Conan Exiles {other_edition}, so it may not load."));
            if let Some(p) = port {
                i.message = format!("Made for Conan Exiles Legacy. Its Enhanced port, {}, is installed.", label(c, p));
                i = i.other(p);
            }
            issues.push(i);
        }
        for d in &m.dependencies {
            if active.contains(d.key.as_str()) {
                continue;
            }
            let needed = d.name.clone().unwrap_or_else(|| label(c, &d.key));
            let (kind, text) = if c.get(&d.key).is_some() { (IssueKind::DependencyDisabled, "is not in the list") } else { (IssueKind::MissingDependency, "is not installed") };
            let mut i = Issue::new(Severity::Error, kind, Some(key), format!("Needs {needed}, which {text}.")).other(&d.key);
            i.fetch = d.fetch.clone();
            issues.push(i);
        }
        match folders.get(&m.package.to_lowercase()) {
            Some(first) => issues.push(
                Issue::new(Severity::Error, IssueKind::DuplicateFiles, Some(key), format!("The same mod as {}: the game loads only one of them.", label(c, first))).other(first),
            ),
            None => {
                folders.insert(m.package.to_lowercase(), key);
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::super::scan::{scan, tests::{env, item}};
    use super::*;
    use std::fs;

    #[test]
    fn finds_what_is_missing_off_or_for_the_other_edition() {
        let root = std::env::temp_dir().join(format!("strata-conan-check-{}", std::process::id()));
        let ws = root.join("workshop");
        item(&ws, "100", "Alpha", true, "");
        item(&ws, "200", "Beta", true, "");
        item(&ws, "300", "Beta", true, "");
        item(&ws, "400", "Old", false, "");
        item(&ws, "500", "New", true, "400");
        item(&ws, "600", "Ported", true, "650");
        let mut required = super::super::required::Cache::new();
        required.insert("100".into(), super::super::required::Requires { updated: None, items: vec![("200".into(), "Beta".into()), ("900".into(), "Gone".into())] });
        let c = scan(&env(&root), None, &required);
        let keys: Vec<String> = ["100", "300", "200", "400", "777", "650"].map(String::from).to_vec();
        let issues = check(&c, &keys);
        let found: Vec<(IssueKind, &str, Option<&str>)> = issues.iter().map(|i| (i.kind, i.key.as_deref().unwrap(), i.other.as_deref())).collect();
        assert_eq!(
            found,
            [
                (IssueKind::MissingDependency, "100", Some("900")),
                (IssueKind::DuplicateFiles, "200", Some("300")),
                (IssueKind::WrongVersion, "400", Some("500")),
                (IssueKind::NotInstalled, "777", None),
                (IssueKind::NotInstalled, "650", Some("600")),
            ]
        );
        // A Legacy item with its port installed is swapped, not fetched.
        assert!(issues[3].fetch.is_some() && issues[4].fetch.is_none());
        let without_beta: Vec<String> = ["100"].map(String::from).to_vec();
        assert_eq!(check(&c, &without_beta)[0].kind, IssueKind::DependencyDisabled);
        fs::remove_dir_all(&root).unwrap();
    }
}
