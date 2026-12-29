//! Tests against the live sources and the Valheim install on this machine. They are ignored by
//! default; `cargo test --release -- --ignored --nocapture` runs them. They write only into
//! `STRATA_TEST_DIR` (or a temp folder), never into the game or other managers' folders.

use super::{BEP, NEXUS_DOMAIN};
use crate::common::bepinex::commands::{haves, install_into, loader_item, scan_profile};
use crate::common::bepinex::loader::BEPINEX;
use crate::common::bepinex::{game, import, profile, scan, BepState};
use crate::files::{rel, walk};
use crate::formats::ini::{self, Dialect};
use crate::modpack::code::Shared;
use crate::modpack::engine::{self, Cx};
use crate::modpack::{same_value, share, ShareRequest};
use crate::sources::index;
use crate::sources::resolve::{self, Request};
use std::path::PathBuf;
use std::time::Instant;

fn test_root() -> PathBuf {
    std::env::var_os("STRATA_TEST_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-valheim-live"))
}

#[test]
#[ignore]
fn detect_valheim() {
    let env = game::detect(&BEP, &Default::default());
    println!("{env:#?}");
}

/// Shares every profile in `STRATA_TEST_DIR`, a copy of Strata's data folder, as a code with its
/// changed settings.
#[test]
#[ignore]
fn share_codes_of_real_profiles() {
    let (g, st) = (super::game(), BepState::new(&BEP, &test_root()));
    let cx = Cx { app: None, st: &st };
    for p in profile::list(&st.data_dir) {
        let id = &p.header.id;
        let t = Instant::now();
        let options = share::options(&g, &cx, id).unwrap();
        let looked = t.elapsed();
        let full = share::share(&g, &cx, &options.defaults(id)).unwrap();
        let mods = share::share(&g, &cx, &ShareRequest { id: id.clone(), ..Default::default() }).unwrap();
        let code = full.to_code().unwrap();
        let back = Shared::from_code(&code).unwrap();
        engine::check_for(&g, &back.definition).unwrap();
        assert_eq!((&back.definition.config, &back.blobs, &back.definition.sources), (&full.definition.config, &full.blobs, &full.definition.sources));
        let named = |s: &Shared| s.definition.mods.iter().map(|m| (m.key(), m.version.clone(), m.enabled, m.file.clone())).collect::<Vec<_>>();
        assert_eq!(named(&back), named(&full));

        let dir = profile::path(&st.data_dir, id).unwrap();
        let held = |path: &str| back.definition.config.iter().find(|f| f.path == path).map(|f| String::from_utf8_lossy(&back.blobs[&f.sha256]).into_owned()).unwrap_or_default();
        let out = |path: &str| options.files.iter().any(|f| f.path == path && !f.on);
        let (mut settings, mut kept) = (0, 0);
        for f in walk(&dir.join(BEPINEX.config_dir)) {
            let path = rel(&dir, &f);
            if !path.ends_with(".cfg") || out(&path) {
                continue;
            }
            let (all, some) = (ini::entries(Dialect::Cfg, &std::fs::read_to_string(&f).unwrap()), ini::entries(Dialect::Cfg, &held(&path)));
            for ((section, key), e) in &all {
                let value = some.get(&(section.clone(), key.clone())).map(|x| x.value.as_str()).or(e.default.as_deref());
                let secret = options.secrets.iter().any(|s| (&s.path, &s.section, &s.key) == (&path, section, key));
                assert!(secret || value.is_some_and(|v| same_value(v, &e.value)), "{path}: {key} would come out as {value:?}, not {:?}", e.value);
            }
            (settings, kept) = (settings + all.len(), kept + some.len());
        }
        let leftovers: Vec<&str> = options.files.iter().filter(|f| f.leftover).map(|f| f.path.as_str()).collect();
        println!(
            "{}: {} mods in {} characters; with {kept} of {settings} settings {}; looked through in {looked:.1?}\n  of mods that are gone: {leftovers:?}\n  left out as secret: {:?}",
            p.header.name,
            full.definition.mods.len(),
            mods.to_code().unwrap().len(),
            code.len(),
            options.secrets.iter().map(|s| (&s.path, &s.key)).collect::<Vec<_>>()
        );
    }
}

/// Imports the code of the profile with the id `STRATA_TEST_PROFILE` in `STRATA_TEST_DIR` into the new data
/// folder `friend` there, downloading its mods, and compares the two.
#[test]
#[ignore]
fn import_the_code_of_a_real_profile() {
    let (g, root) = (super::game(), test_root());
    let st = BepState::new(&BEP, &root);
    let cx = Cx { app: None, st: &st };
    let Some(id) = std::env::var("STRATA_TEST_PROFILE").ok().filter(|id| profile::load(&st.data_dir, id).is_ok()) else {
        println!("STRATA_TEST_PROFILE names no profile in {}", st.data_dir.display());
        return;
    };
    let options = share::options(&g, &cx, &id).unwrap();
    let code = share::share(&g, &cx, &options.defaults(&id)).unwrap().to_code().unwrap();
    let theirs = profile::load(&st.data_dir, &id).unwrap();

    let friend = BepState::new(&BEP, &root.join("friend"));
    friend.save_settings(crate::common::bepinex::settings::Settings { sources: st.settings().sources.clone(), ..Default::default() }).unwrap();
    let cx = Cx { app: None, st: &friend };
    let shared = Shared::from_code(&code).unwrap();
    let seen = share::preview(&g, &cx, &shared).unwrap();
    assert!(seen.missing_sources.is_empty(), "{:?}", seen.missing_sources);
    let t = Instant::now();
    let (new, out) = share::import(&g, &cx, &shared, &seen.name, &|_, _, _, _| {}).unwrap();
    println!("imported {} mods in {:.1?}; problems {:?}; to download by hand {:?}", seen.mods.len(), t.elapsed(), out.problems, out.pending.iter().map(|p| &p.name).collect::<Vec<_>>());
    let mine = profile::load(&friend.data_dir, &new).unwrap();
    for m in &theirs.mods {
        let got = mine.mods.iter().find(|x| x.pack_key() == m.pack_key());
        if got.map(|x| (&x.version, x.enabled)) != Some((&m.version, m.enabled)) {
            println!("  {} {} (on: {}) came over as {:?}", m.full_name, m.version, m.enabled, got.map(|x| (&x.version, x.enabled)));
            assert!(out.failed.contains(&m.pack_key()) || options.mods.iter().any(|o| o.key == m.pack_key() && o.unshareable.is_some()) || !out.problems.is_empty());
        }
    }
    for m in mine.mods.iter().filter(|m| !theirs.mods.iter().any(|x| x.pack_key() == m.pack_key())) {
        println!("  {} {} came along as a dependency", m.full_name, m.version);
    }
    let (from, to) = (profile::path(&st.data_dir, &id).unwrap(), profile::path(&friend.data_dir, &new).unwrap());
    for f in &shared.definition.config {
        let read = |dir: &std::path::Path| ini::entries(Dialect::Cfg, &std::fs::read_to_string(dir.join(&f.path)).unwrap());
        let (before, after) = (read(&from), read(&to));
        assert!(!after.is_empty() && after.iter().all(|(k, e)| before[k].value == e.value), "{}", f.path);
    }
    println!("{} settings files written; profile folder: {}", shared.definition.config.len(), to.display());
}

#[test]
#[ignore]
fn live_indexes_and_profile() {
    let root = test_root();
    let st = BepState::new(&BEP, &root);
    for src in st.sources() {
        let t = Instant::now();
        let fresh = index::refresh(&st.data_dir, &src, false).expect("refresh").expect("a listing");
        let fetched = t.elapsed();
        let pkgs = fresh.packages.len();
        let versions: usize = fresh.packages.iter().map(|p| p.versions.len()).sum();
        st.set_index(fresh);
        let t = Instant::now();
        let cached = index::load_cached(&st.data_dir, &src).expect("cached index");
        println!(
            "{}: {pkgs} packages, {versions} versions, {} categories; fetched and built in {fetched:.1?}, rebuilt from disk in {:.1?}",
            src.id,
            cached.categories.len(),
            t.elapsed()
        );
    }

    let name = std::env::var("STRATA_TEST_PROFILE").unwrap_or_else(|_| "AutoTest".into());
    let p = match profile::list(&st.data_dir).into_iter().find(|p| p.header.name == name) {
        Some(p) => p,
        None => profile::create(&BEPINEX, &st.data_dir, &name).unwrap(),
    };
    let dir = profile::path(&st.data_dir, &p.header.id).unwrap();
    let mut items = vec![loader_item(&st).unwrap()];
    let requests = [Request { source: "thunderstore".into(), full_name: "Vapok-AdventureBackpacks".into(), version: None }];
    let plan = resolve::plan(&st.indexes(), &haves(&p), BEPINEX.resolver(true), &requests);
    assert!(plan.missing.is_empty(), "missing: {:?}", plan.missing);
    items.extend(plan.items);
    for it in &items {
        println!("install {} {} from {} ({:?})", it.full_name, it.version, it.source, it.reason);
    }
    let t = Instant::now();
    let errors = install_into(&st, &p.header.id, &items, &|_, _, _, _| {}).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    println!("installed in {:.1?}", t.elapsed());
    assert!((BEPINEX.present)(&dir));
    let p = profile::load(&st.data_dir, &p.header.id).unwrap();
    let scan = scan_profile(&st, &p).unwrap();
    for m in &scan.mods {
        println!("  {} {:?} enabled={} dlls={:?}", m.package, m.version, m.enabled, m.files);
    }
    for i in &scan.issues {
        println!("  issue: {}", i.message);
    }
    assert!(scan.issues.iter().all(|i| !matches!(i.severity, scan::Severity::Error)));
    std::fs::write(dir.join("valheim-autotest.txt"), "Test profile made by the Strata live test.\n").unwrap();
    println!("profile folder: {}", dir.display());
}

/// Imports a small Gale profile and an r2modman profile with a mods.yml into the test data
/// folder (copies; the originals are only read).
#[test]
#[ignore]
fn import_other_managers() {
    let st = BepState::new(&BEP, &test_root());
    for src in st.sources() {
        match index::load_cached(&st.data_dir, &src) {
            Some(i) => st.set_index(i),
            None => st.set_index(index::refresh(&st.data_dir, &src, false).unwrap().unwrap()),
        }
    }
    let others = import::other_profiles(&BEP);
    println!("{} profiles from other managers", others.len());
    for (manager, name) in [("Gale", "MWLAuto"), ("r2modman", "Modtest")] {
        let Some(o) = others.iter().find(|o| o.manager == manager && o.name == name) else {
            println!("no {manager} profile {name}");
            continue;
        };
        let t = Instant::now();
        let new_name = format!("{manager} {name} {}", crate::util::now());
        let p = import::import_folder(&BEPINEX, &st.data_dir, std::path::Path::new(&o.path), &new_name, &st.indexes()).unwrap();
        let scan = scan_profile(&st, &p).unwrap();
        let managed = scan.mods.iter().filter(|m| m.installed_by == crate::common::mods::InstalledBy::Strata).count();
        println!(
            "{manager} {name}: {} packages managed ({} rows, {} unmanaged), loader {:?} {:?}, {} issues, in {:.1?}",
            p.mods.len(),
            scan.mods.len(),
            scan.mods.len() - managed,
            scan.loader.as_ref().map(|l| l.present),
            scan.loader.as_ref().and_then(|l| l.version.as_ref()),
            scan.issues.len(),
            t.elapsed()
        );
        for m in p.mods.iter().take(6) {
            println!("   {} {} {} enabled={}", m.full_name, m.version, m.source, m.enabled);
        }
        for i in scan.issues.iter().take(5) {
            println!("   issue: {}", i.message);
        }
    }
}

/// Browsing Nexus needs no key: search, a mod's description and its files.
#[test]
#[ignore]
fn nexus_browse_without_key() {
    use crate::sources::nexus;
    let t = Instant::now();
    let page = nexus::search(NEXUS_DOMAIN, "jotunn", "endorsements", 0, 5, false).unwrap();
    println!("{} matches; first {:?} in {:.1?}", page.total, page.mods.iter().map(|m| &m.name).collect::<Vec<_>>(), t.elapsed());
    assert!(page.total > 0);
    let d = nexus::details(NEXUS_DOMAIN, 3667, page.mods[0].mod_id).unwrap();
    println!("{}: {} files, newest main {:?}; description starts {:?}", d.info.name, d.files.len(), d.files.first().map(|f| (&f.name, &f.version)), d.description.chars().take(120).collect::<String>());
    assert!(!d.files.is_empty());
    assert!(!d.description.contains("[b]"), "BBCode is converted");
    assert!(!d.description.contains("Ã"), "mojibake is undone");
    // Equipment and Quick Slots, Epic Loot: old files without a description.
    for id in [92, 387] {
        let d = nexus::details(NEXUS_DOMAIN, 3667, id).unwrap();
        println!("{}: {} files", d.info.name, d.files.len());
    }
}

/// Windows' Credential Manager keeps a secret (on a test entry, not the app's).
#[test]
#[ignore]
#[cfg(windows)]
fn keyring_round_trip() {
    let e = keyring::Entry::new("Strata-test", "round-trip").unwrap();
    e.set_password("not-a-real-key").unwrap();
    let again = keyring::Entry::new("Strata-test", "round-trip").unwrap();
    assert_eq!(again.get_password().unwrap(), "not-a-real-key");
    again.delete_credential().unwrap();
    assert!(matches!(again.get_password(), Err(keyring::Error::NoEntry)));
}
