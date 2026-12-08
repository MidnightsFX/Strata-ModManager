//! Checks against the Conan Exiles install on this machine and the live Steam Workshop. They
//! only read the game's files; anything they write goes under `STRATA_TEST_DIR` (or a temp
//! folder). Run with `cargo build && cargo test conan -- --ignored --nocapture`.

use super::game::{self, Settings, APP_ID};
use super::{check, modlist, pak, required, scan};
use crate::steam::steamcmd;
use std::path::PathBuf;

fn test_dir() -> PathBuf {
    std::env::var_os("STRATA_TEST_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-conan-live")).join("conan")
}

#[test]
#[ignore]
fn reads_the_real_install_and_its_list() {
    let env = game::detect(&Settings::default());
    println!("env: {env:#?}");
    assert!(env.exe.is_some(), "Conan Exiles not found");
    let c = scan::scan(&env, None, &required::Cache::new());
    for m in &c.mods {
        println!("{:>12} {:?} {} {:?} for {:?} {:?}", m.key, m.installed_by, m.name, m.version, m.supported_versions, m.problem);
    }
    assert!(c.mods.iter().all(|m| m.problem.is_none()), "an installed mod has a problem");
    println!("ported from Legacy: {:?}", c.ports);

    let list = env.mods_dir().unwrap().join(modlist::FILE);
    let text = std::fs::read_to_string(&list).unwrap();
    let paks = modlist::parse(&text);
    let keys: Vec<String> = paks.iter().map(|p| c.key_of(p)).collect();
    println!("the game's list: {keys:?}");
    assert!(keys.iter().all(|k| c.get(k).is_some()), "the game's list names a mod the scan did not find");
    // Strata writes a list exactly as the game does.
    let ours: Vec<PathBuf> = keys.iter().filter_map(|k| c.pak(k)).collect();
    assert_eq!(modlist::render(&ours), text);
    for i in check::check(&c, &keys) {
        println!("issue: {:?} {}", i.kind, i.message);
    }
}

/// Asks the Steam client, which must be running, what the installed Workshop mods require.
/// Runs the worker in the app built beside the tests, so build it first (`cargo build`).
#[test]
#[ignore]
fn reads_required_items_from_the_workshop() {
    let env = game::detect(&Settings::default());
    let c = scan::scan(&env, None, &required::Cache::new());
    let items: Vec<(String, Option<i64>)> = c.mods.iter().filter(|m| m.fetch.is_some()).map(|m| (m.key.clone(), m.updated)).collect();
    assert!(!items.is_empty(), "no Workshop mods installed");
    let mut cache = required::Cache::new();
    let failed = required::fetch(&test_dir(), &mut cache, &items, true).unwrap();
    println!("{cache:#?}");
    assert!(failed.is_empty(), "Steam did not answer for {failed:?}");
    assert!(items.iter().all(|(id, _)| cache.contains_key(id)));
}

/// Downloads a small Conan mod with SteamCMD signed in as anonymous, into the test folder.
#[test]
#[ignore]
fn steamcmd_downloads_a_workshop_item_anonymously() {
    let dir = test_dir().join("steamcmd");
    let exe = dir.join(steamcmd::exe_name());
    if !exe.is_file() {
        steamcmd::install(&dir, |l| println!("{l}")).unwrap();
    }
    let id = "3720326124".to_string();
    let has_pak = |d: &std::path::Path| std::fs::read_dir(d).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "pak")));
    let r = steamcmd::download(&exe, APP_ID, std::slice::from_ref(&id), has_pak, |l| println!("{l}")).unwrap();
    println!("{r:?}");
    assert!(r[0].ok, "{}", r[0].message);
    let item = steamcmd::content_dir(&exe, APP_ID).join(&id);
    let pak = std::fs::read_dir(&item).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pak")).unwrap();
    let info = pak::read(&pak).expect("modinfo.json");
    println!("{info:#?}");
    assert_eq!(info.steam_workshop_file_ids.main_client, id);
}
