//! Checks against the RimWorld install on this machine. Read-only; run with
//! `cargo test -- --ignored --nocapture`.

use crate::issues::{self, Severity};
use crate::model::Catalog;
use crate::rimworld::{game, modsconfig, scan};
use crate::settings::{Settings, SortMethod};
use crate::{rules, sorter};
use std::time::Instant;

#[test]
#[ignore]
fn real_install() {
    let env = game::detect(&Settings::default());
    println!("env: {env:#?}");
    assert!(env.game_dir.is_some(), "RimWorld not found");

    let r = scan::scan(&env, None);
    let by = |s| r.mods.iter().filter(|m| m.source == s).count();
    println!(
        "scanned {} mods in {} ms: core {}, dlc {}, local {}, workshop {}; {} problems",
        r.mods.len(),
        r.millis,
        by(crate::model::ModSource::Core),
        by(crate::model::ModSource::Dlc),
        by(crate::model::ModSource::Local),
        by(crate::model::ModSource::Workshop),
        r.problems.len()
    );
    for p in r.problems.iter().take(10) {
        println!("  problem: {} — {}", p.path, p.message);
    }
    for m in r.mods.iter().filter(|m| m.problem.is_some()).take(10) {
        println!("  unusable: {} — {:?}", m.id, m.problem);
    }

    let catalog = Catalog::new(r.mods);
    let tmp = std::env::temp_dir().join("smm-real-test");
    let rules = rules::load(&tmp, true);
    let cfg = modsconfig::read(&modsconfig::path_in(&env.config_dir().unwrap())).unwrap();
    println!("active in game: {}", cfg.active.len());

    let t = Instant::now();
    let issues_before = issues::check(&cfg.active, &catalog, &rules, &env.version);
    println!("checked in {:?}", t.elapsed());
    let count = |list: &[issues::Issue], s: Severity| list.iter().filter(|i| i.severity == s).count();
    println!(
        "issues in current order: {} errors, {} warnings, {} info",
        count(&issues_before, Severity::Error),
        count(&issues_before, Severity::Warning),
        count(&issues_before, Severity::Info)
    );
    for i in issues_before.iter().filter(|i| i.severity == Severity::Error).take(12) {
        println!("  {:?} {} -> {:?}: {}", i.kind, i.mod_id, i.other_id, i.message);
    }

    for method in [SortMethod::Alphabetical, SortMethod::KeepOrder] {
        let t = Instant::now();
        let sorted = sorter::sort(&cfg.active, &catalog, &rules, method);
        let took = t.elapsed();
        let after = issues::check(&sorted.order, &catalog, &rules, &env.version);
        let order_issues = after.iter().filter(|i| i.kind == issues::IssueKind::LoadOrder).count();
        println!(
            "{method:?}: sorted in {took:?}, moved {}, ignored {} rules, load order issues after: {order_issues}",
            sorted.moved,
            sorted.ignored.len()
        );
        for ig in &sorted.ignored {
            println!("  ignored {:?} rule {} before {} (loop {:?})", ig.source, ig.before, ig.after, ig.cycle);
        }
        for i in after.iter().filter(|i| i.kind == issues::IssueKind::LoadOrder).take(5) {
            println!("  still: {} -> {:?}: {}", i.mod_id, i.other_id, i.message);
        }
        println!("  first 12: {:?}", &sorted.order[..12.min(sorted.order.len())]);
        println!("  last 5: {:?}", &sorted.order[sorted.order.len().saturating_sub(5)..]);
        assert_eq!(sorted.order.len(), cfg.active.len());
    }
}
