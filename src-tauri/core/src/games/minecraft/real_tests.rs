//! Live tests against Modrinth and CurseForge (`cargo test -- --ignored`). They download into
//! `STRATA_TEST_DIR` (or a temp folder) and never touch the launcher's own folders. The
//! CurseForge part needs `CURSEFORGE_API_KEY`, or the key in the repository's `.env`.

use super::game::{Loader, Setup};
use super::install::{self, Target};
use super::scan::{self, Cache, Installed};
use crate::common::mods::IssueKind;
use crate::sources::curseforge::{self, CURSEFORGE};
use crate::sources::modrinth::{self, MODRINTH};
use crate::sources::resolve::Request;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::var_os("STRATA_TEST_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-minecraft-live")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn target(setup: &Setup) -> Target<'_> {
    Target { setup, on: vec![MODRINTH, CURSEFORGE], curseforge_key: curseforge::live::test_key(), provided: HashSet::new() }
}

fn install_all(t: &Target, dir: &std::path::Path, records: &mut Vec<Installed>, requests: &[Request]) -> Vec<String> {
    let (plan, files) = install::plan(t, records, requests).unwrap();
    assert!(plan.missing.is_empty() && plan.pending.is_empty(), "{:?} {:?}", plan.missing, plan.pending);
    for it in &plan.items {
        let p = &files.iter().find(|(url, _)| *url == it.url).unwrap().1;
        install::install(dir, records, p, &it.url, &|_, _, _, _| {}).unwrap();
    }
    plan.items.iter().map(|i| i.name.clone().unwrap_or_default()).collect()
}

/// The versions Browse lists for the profile hold `installed`, and their pick is what installing
/// without a version chooses.
fn check_fitting(t: &Target, source: &str, id: &str, installed: &str) -> Vec<crate::sources::SourceVersion> {
    let fit = install::fitting(t, source, id).unwrap();
    assert!(fit.versions.iter().any(|v| v.id == installed), "{installed} is not listed");
    let picked = fit.picked.as_deref().and_then(|p| fit.versions.iter().find(|v| v.id == p)).expect("a pick among the versions");
    let (plan, _) = install::plan(t, &[], &[Request { source: source.into(), full_name: id.into(), version: None }]).unwrap();
    assert_eq!(plan.items[0].version, picked.version);
    fit.versions
}

#[test]
#[ignore = "live: downloads from Modrinth"]
fn modrinth_installs_a_mod_with_what_it_needs_and_finds_updates() {
    let dir = dir("modrinth");
    let setup = Setup { version: "1.21.4".into(), loader: Loader::Fabric, loader_version: None };
    let t = target(&setup);
    let iris = modrinth::project("iris").unwrap().unwrap();
    let old = modrinth::versions(&iris.id, &["fabric"], &["1.21.4"]).unwrap().pop().unwrap();
    let mut records = Vec::new();
    let names = install_all(&t, &dir, &mut records, &[Request { source: MODRINTH.into(), full_name: iris.id.clone(), version: Some(old.id.clone()) }]);
    assert!(names.contains(&"Sodium".to_string()), "Iris needs Sodium: {names:?}");
    let listed = check_fitting(&t, MODRINTH, &iris.id, &old.id);
    assert!(listed.iter().all(|v| v.name.as_deref().is_some_and(|n| n.contains("fabric") && n.contains("1.21.4"))), "{listed:?}");

    let found = scan::files(&dir, &mut Cache::new());
    let s = scan::scan(&found, &setup, &records, &HashMap::new());
    assert!(found.iter().any(|f| f.key == "iris") && found.iter().any(|f| f.key == "sodium"), "{:?}", found.iter().map(|f| &f.key).collect::<Vec<_>>());
    assert!(!s.issues.iter().any(|i| matches!(i.kind, IssueKind::MissingDependency | IssueKind::WrongVersion)), "{:?}", s.issues);

    let which: Vec<&Installed> = records.iter().collect();
    let ups = install::updates(&t, &dir, &which).unwrap();
    let iris_up = ups.iter().find(|(_, r, _)| r.full_name == iris.id).expect("a newer Iris");
    let (plan, _) = install::plan(&t, &records, std::slice::from_ref(&iris_up.1)).unwrap();
    assert_eq!((plan.items.len(), plan.items[0].replaces.as_deref()), (1, Some(old.version_number.as_str())));

    let (again, _) = install::plan(&t, &records, &[Request { source: MODRINTH.into(), full_name: "sodium".into(), version: None }]).unwrap();
    assert!(again.items.is_empty(), "Sodium is installed already: {:?}", again.items);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "live: downloads from CurseForge with the test key"]
fn curseforge_installs_a_mod_for_the_profile_and_finds_updates() {
    let Some(key) = curseforge::live::test_key() else {
        eprintln!("no CurseForge key, skipped");
        return;
    };
    let dir = dir("curseforge");
    let setup = Setup { version: "1.21.1".into(), loader: Loader::NeoForge, loader_version: None };
    let t = target(&setup);
    let mut records = Vec::new();
    // Just Enough Items, at its oldest file for the profile.
    const JEI: &str = "238222";
    let old = curseforge::files_for(&key, JEI.parse().unwrap(), "1.21.1", Some(6)).unwrap().pop().unwrap();
    install_all(&t, &dir, &mut records, &[Request { source: CURSEFORGE.into(), full_name: JEI.into(), version: Some(old.id.to_string()) }]);
    let found = scan::files(&dir, &mut Cache::new());
    let jei = found.iter().find(|f| f.key == "jei").expect("the JEI jar");
    assert_eq!(jei.info.loader, Some(Loader::NeoForge));
    assert!(records[0].game_versions.contains(&"1.21.1".to_string()), "{:?}", records[0].game_versions);
    check_fitting(&t, CURSEFORGE, JEI, &old.id.to_string());

    let which: Vec<&Installed> = records.iter().collect();
    let ups = install::updates(&t, &dir, &which).unwrap();
    let up = ups.iter().find(|(_, r, _)| r.full_name == JEI).expect("a newer JEI");
    let (plan, _) = install::plan(&t, &records, std::slice::from_ref(&up.1)).unwrap();
    let replaced: Vec<_> = plan.items.iter().filter_map(|i| Some((i.full_name.as_str(), i.replaces.as_deref()?))).collect();
    assert_eq!(replaced, [(JEI, records[0].version.as_str())], "newer JEI files may also bring new libraries");
    println!("JEI {} updates to {}, bringing {} more", records[0].version, up.2, plan.items.len() - 1);
    let _ = std::fs::remove_dir_all(&dir);
}
