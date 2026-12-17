//! Checks an active mod list for anything that would break or misbehave in game.

pub use crate::common::mods::{Issue, IssueKind};
pub use crate::common::Severity;
use crate::common::mods::{InstalledBy, ModRow};
use crate::games::rimworld::model::Catalog;
use crate::games::rimworld::game::OFFICIAL_IDS;
use crate::games::rimworld::rules::Rules;
use crate::games::rimworld::sorter::{build_edges, rule_key, Positions, RuleSource, TIER_ZERO};
use std::collections::HashSet;

/// An inactive installed mod whose package id ends the same way as a missing one, e.g.
/// `carls.interconnectedstory` → `midnightsfx.interconnectedstory` after an author rename.
fn likely_replacement<'a>(missing: &str, catalog: &'a Catalog, active: &Positions) -> Option<&'a ModRow> {
    let tail = missing.rsplit('.').next().filter(|t| t.len() >= 4 && *t != missing)?;
    let mut found = catalog
        .mods
        .iter()
        .filter(|m| m.problem.is_none() && active.get(&m.key).is_none())
        .filter(|m| m.key.rsplit('.').next() == Some(tail));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// `version_dismissed(package_id)` tells whether the user dismissed a mod's warning about not
/// being marked for `game_version`.
pub fn check(
    ids: &[String],
    catalog: &Catalog,
    rules: &Rules,
    game_version: &str,
    version_dismissed: impl Fn(&str) -> bool,
) -> Vec<Issue> {
    let mut out = Vec::new();
    let pos = Positions::new(ids);
    let name = |id: &str| catalog.find(id).map(|m| m.name.clone()).unwrap_or_else(|| id.to_string());
    let issue = |severity, kind, mod_id: &str, other: Option<String>, message: String| Issue { other, ..Issue::new(severity, kind, Some(mod_id), message) };

    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            out.push(issue(Severity::Error, IssueKind::Duplicate, id, None, "Listed more than once.".into()));
        }
    }

    let mut incompatible_pairs = HashSet::new();
    for id in ids {
        let Some(m) = catalog.get(id) else {
            let message = match likely_replacement(id, catalog, &pos) {
                Some(r) => format!("Not installed, but {} ({}) looks like the same mod under a new id.", r.name, r.key),
                None => "Not installed. Subscribe to it or remove it from the list.".into(),
            };
            out.push(issue(
                Severity::Error,
                IssueKind::NotInstalled,
                id,
                likely_replacement(id, catalog, &pos).map(|r| r.key.clone()),
                message,
            ));
            continue;
        };
        if let Some(p) = &m.problem {
            out.push(issue(Severity::Error, IssueKind::Unusable, id, None, p.clone()));
        }
        if !m.supports_current && m.installed_by != InstalledBy::Game && !version_dismissed(&m.package) {
            let listed = if m.supported_versions.is_empty() {
                "no versions".to_string()
            } else {
                m.supported_versions.join(", ")
            };
            out.push(issue(
                Severity::Warning,
                IssueKind::WrongVersion,
                id,
                None,
                format!("Made for {listed}, not {game_version}. It may still work."),
            ));
        }

        for d in &m.dependencies {
            let candidates: Vec<&String> = std::iter::once(&d.key).chain(d.alternatives.iter()).collect();
            if candidates.iter().any(|c| pos.get(c).is_some()) {
                continue;
            }
            let installed = candidates.iter().find_map(|c| catalog.find(c));
            let dep_name = installed.map(|i| i.name.clone()).or_else(|| d.name.clone()).unwrap_or_else(|| d.key.clone());
            let is_dlc = d.key.starts_with("ludeon.rimworld.");
            let message = match (installed, is_dlc) {
                (Some(_), _) => format!("Needs {dep_name}, which is installed but not active."),
                (None, true) => format!("Needs the {dep_name} expansion, which is not installed."),
                (None, false) => format!("Needs {dep_name}, which is not installed."),
            };
            out.push(match installed {
                Some(i) => issue(Severity::Error, IssueKind::DependencyDisabled, id, Some(i.key.clone()), message),
                None => Issue { fetch: d.fetch.clone(), ..issue(Severity::Error, IssueKind::MissingDependency, id, Some(d.key.clone()), message) },
            });
        }

        let key = rule_key(id, Some(m));
        let declared = m.incompatible_with.iter();
        let from_rules = rules
            .community(&key)
            .into_iter()
            .chain(rules.user.get(key.as_ref()))
            .flat_map(|r| r.incompatible_with.iter());
        for other in declared.chain(from_rules) {
            if let Some(p) = pos.get(other) {
                let other_id = &ids[p];
                let pair = if id < other_id { (id.clone(), other_id.clone()) } else { (other_id.clone(), id.clone()) };
                if other_id != id && incompatible_pairs.insert(pair) {
                    out.push(issue(
                        Severity::Error,
                        IssueKind::Incompatible,
                        id,
                        Some(other_id.clone()),
                        format!("Does not work together with {}.", name(other_id)),
                    ));
                }
            }
        }
    }

    let edges = build_edges(ids, catalog, rules);

    // Only mods some rule puts before the base game (Harmony, Prepatcher, ...) belong above it.
    if let Some(core) = pos.get(OFFICIAL_IDS[0]) {
        let mut must_precede = vec![false; ids.len()];
        let mut stack = vec![core];
        while let Some(v) = stack.pop() {
            for e in edges.iter().filter(|e| e.after == v) {
                if !must_precede[e.before] {
                    must_precede[e.before] = true;
                    stack.push(e.before);
                }
            }
        }
        for (i, id) in ids.iter().enumerate().take(core) {
            if !must_precede[i] && !TIER_ZERO.contains(&rule_key(id, catalog.get(id)).as_ref()) {
                out.push(Issue {
                    rule: Some(RuleSource::Builtin),
                    ..issue(
                        Severity::Warning,
                        IssueKind::LoadOrder,
                        id,
                        Some(ids[core].clone()),
                        "Loads before the base game. Only a few mods, like Harmony, belong above Core.".into(),
                    )
                });
            }
        }
    }

    for e in edges {
        if e.before < e.after {
            continue;
        }
        let (before, after) = (&ids[e.before], &ids[e.after]);
        let (severity, why) = match e.source {
            RuleSource::Dependency => (Severity::Warning, "it depends on it"),
            RuleSource::About => (Severity::Warning, "its author says so"),
            RuleSource::Builtin => (Severity::Warning, "the game requires it"),
            RuleSource::User => (Severity::Warning, "your rule says so"),
            RuleSource::Community => (Severity::Info, "a community rule says so"),
        };
        out.push(Issue {
            rule: Some(e.source),
            ..issue(
                severity,
                IssueKind::LoadOrder,
                after,
                Some(before.clone()),
                format!("Should load after {}, because {why}.", name(before)),
            )
        });
    }

    out.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.key.as_deref().and_then(|k| pos.get(k)).cmp(&b.key.as_deref().and_then(|k| pos.get(k)))));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::rimworld::sorter::tests::{dep, m};

    #[test]
    fn finds_problems() {
        let mut a = m("a.a", "A");
        a.dependencies = vec![dep("b.b"), dep("c.c")];
        a.incompatible_with = vec!["d.d".into()];
        a.supports_current = false;
        a.supported_versions = vec!["1.5".into()];
        let b = m("b.b", "B");
        let c = m("c.c", "C");
        let d = m("d.d", "D");
        let cat = Catalog::new(vec![a, b, c, d]);
        let rules = Rules::default();
        let ids: Vec<String> = ["a.a", "b.b", "d.d", "x.x"].iter().map(|s| s.to_string()).collect();
        let issues = check(&ids, &cat, &rules, "1.7", |_| false);
        let kinds: Vec<IssueKind> = issues.iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&IssueKind::NotInstalled));
        assert!(kinds.contains(&IssueKind::Incompatible));
        assert!(kinds.contains(&IssueKind::WrongVersion));
        let off = issues.iter().find(|i| i.kind == IssueKind::DependencyDisabled).unwrap();
        assert_eq!(off.other.as_deref(), Some("c.c"));
        let order = issues.iter().find(|i| i.kind == IssueKind::LoadOrder).unwrap();
        assert_eq!((order.key.as_deref(), order.other.as_deref()), (Some("a.a"), Some("b.b")));
        // Errors come first.
        assert_eq!(issues[0].severity, Severity::Error);
    }

    #[test]
    fn flags_mods_above_core_unless_a_rule_puts_them_there() {
        let mut harmony = m("brrainz.harmony", "Harmony");
        harmony.load_before = vec!["ludeon.rimworld".into()];
        let mut sorter_mod = m("x.optionssort", "Options Sort");
        sorter_mod.load_before = vec!["ludeon.rimworld".into()];
        let core = m("ludeon.rimworld", "Core");
        let stray = m("s.stray", "Stray");
        let cat = Catalog::new(vec![harmony, sorter_mod, core, stray]);
        let ids: Vec<String> =
            ["brrainz.harmony", "x.optionssort", "s.stray", "ludeon.rimworld"].iter().map(|s| s.to_string()).collect();
        let issues = check(&ids, &cat, &Rules::default(), "1.7", |_| false);
        let above: Vec<&str> = issues.iter().filter(|i| i.kind == IssueKind::LoadOrder).filter_map(|i| i.key.as_deref()).collect();
        assert_eq!(above, vec!["s.stray"]);
    }

    #[test]
    fn a_dismissed_version_warning_stays_dismissed_only_for_that_game_version() {
        let mut old = m("a.old", "Old");
        old.package = "A.Old".into();
        old.supports_current = false;
        old.supported_versions = vec!["1.6".into()];
        let cat = Catalog::new(vec![old]);
        let ids = vec!["a.old".to_string()];
        let mut settings = crate::games::rimworld::settings::Settings::default();
        let warned = |s: &crate::games::rimworld::settings::Settings, version: &str| {
            check(&ids, &cat, &Rules::default(), version, |p| s.version_warning_dismissed(p, version))
                .iter()
                .any(|i| i.kind == IssueKind::WrongVersion)
        };
        assert!(warned(&settings, "1.7"));
        settings.version_warnings_dismissed.insert("a.old".into(), "1.7".into());
        assert!(!warned(&settings, "1.7"));
        assert!(warned(&settings, "1.8"), "a new game version brings the warning back");
    }
}
