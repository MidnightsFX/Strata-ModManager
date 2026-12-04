//! Checks against the RimWorld install on this machine. Read-only; run with
//! `cargo test -- --ignored --nocapture`.

use crate::games::rimworld::issues::{self, Severity};
use crate::games::rimworld::model::Catalog;
use crate::games::rimworld::{game, modsconfig, saves, scan};
use crate::games::rimworld::settings::{Settings, SortMethod};
use crate::games::rimworld::{rules, sorter};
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
        by(crate::games::rimworld::model::ModSource::Core),
        by(crate::games::rimworld::model::ModSource::Dlc),
        by(crate::games::rimworld::model::ModSource::Local),
        by(crate::games::rimworld::model::ModSource::Workshop),
        r.problems.len()
    );
    for p in r.problems.iter().take(10) {
        println!("  problem: {} — {}", p.path, p.message);
    }
    for m in r.mods.iter().filter(|m| m.problem.is_some()).take(10) {
        println!("  unusable: {} — {:?}", m.id, m.problem);
    }

    let catalog = Catalog::new(r.mods);
    let tmp = std::env::temp_dir().join("strata-real-test");
    let rules = rules::load(&tmp, true);
    let cfg = modsconfig::read(&modsconfig::path_in(&env.config_dir().unwrap())).unwrap();
    println!("active in game: {}", cfg.active.len());

    let t = Instant::now();
    let issues_before = issues::check(&cfg.active, &catalog, &rules, &env.version, |_| false);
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
        let after = issues::check(&sorted.order, &catalog, &rules, &env.version, |_| false);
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

    let t = Instant::now();
    let folders = [saves::SaveFolder { data_dir: env.config_dir().unwrap(), profile_id: None }];
    let all = saves::list(&folders);
    println!("listed {} saves in {:?}", all.len(), t.elapsed());
    for s in all.iter().take(6) {
        println!(
            "  {} | {:?} | {} mods | {:?} | {:?} {:?} | day {:?} | {:?} s | preview {} | {:?}",
            s.name,
            s.game_version,
            s.mod_count,
            s.scenario,
            s.storyteller,
            s.difficulty,
            s.days,
            s.play_seconds.map(|p| p as u64),
            s.preview.is_some(),
            s.problem
        );
    }
    let unreadable: Vec<_> = all.iter().filter(|s| s.problem.is_some()).map(|s| (&s.name, &s.problem)).collect();
    println!("  unreadable: {unreadable:?}");
    if let Some(newest) = all.first() {
        let t = Instant::now();
        let (_, mods) = saves::details(std::path::Path::new(&newest.path), None, &catalog).unwrap();
        let missing = mods.iter().filter(|e| catalog.get(&e.id).is_none()).count();
        println!("  {}: {} mods, {} not installed, read in {:?}", newest.name, mods.len(), missing, t.elapsed());
    }
}
