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
    use crate::common::mods::InstalledBy;
    let by = |s| r.mods.iter().filter(|m| m.installed_by == s).count();
    println!(
        "scanned {} mods in {} ms: official {}, local {}, steamcmd {}, workshop {}; {} problems",
        r.mods.len(),
        r.millis,
        by(InstalledBy::Game),
        by(InstalledBy::User),
        by(InstalledBy::Strata),
        by(InstalledBy::Steam),
        r.problems.len()
    );
    for p in r.problems.iter().take(10) {
        println!("  problem: {} — {}", p.path, p.message);
    }
    for m in r.mods.iter().filter(|m| m.problem.is_some()).take(10) {
        println!("  unusable: {} — {:?}", m.key, m.problem);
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
        println!("  {:?} {:?} -> {:?}: {}", i.kind, i.key, i.other, i.message);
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
            println!("  still: {:?} -> {:?}: {}", i.key, i.other, i.message);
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

/// Shares every profile in `STRATA_TEST_DIR`, a copy of Strata's data folder, as a code, and
/// imports it there again. The game's own folders are only read, and Steam is asked for names.
#[test]
#[ignore]
fn codes_of_real_profiles() {
    use crate::context::{tests::Quiet, Core};
    use crate::games::rimworld::{commands::AppState, profiles, RimWorld};
    use crate::modpack::code::Shared;
    use crate::modpack::ModpackOps;
    let Some(root) = std::env::var_os("STRATA_TEST_DIR") else { return };
    let app = Core::new(root.into(), crate::games::all(), Quiet::default());
    let data = app.state::<AppState>().data_dir.clone();
    for p in crate::common::profiles::list::<profiles::Profile>(&data) {
        let options = RimWorld.share_options(&app, &p.header.id).unwrap();
        let code = RimWorld.share(&app, &options.defaults(&p.header.id)).unwrap().to_code().unwrap();
        let shared = Shared::from_code(&code).unwrap();
        let seen = RimWorld.read_code(&app, &shared).unwrap();
        let unnamed = seen.mods.iter().filter(|m| m.name.parse::<u64>().is_ok()).count();
        let out = RimWorld.import_code(&app, &shared, &seen.name).unwrap();
        let ids = |p: &profiles::Profile| p.mods.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        let kept = ids(&profiles::load(&data, &out.profile).unwrap());
        let unshareable = options.mods.iter().filter(|m| m.unshareable.is_some()).count();
        println!("{}: {} mods, {unshareable} that cannot be shared, in {} characters; {} came over; Steam did not name {unnamed}; {} of {} settings files are of mods it does not have; {:?}", p.header.name, p.mods.len(), code.len(), kept.len(), options.files.iter().filter(|f| f.leftover).count(), options.files.len(), out.problems);
        assert!(out.problems.is_empty() && kept.len() + unshareable == p.mods.len());
        assert_eq!(ids(&p).into_iter().filter(|m| kept.contains(m)).collect::<Vec<_>>(), kept, "the load order");
    }
}
