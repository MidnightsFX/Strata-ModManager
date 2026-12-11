//! Tests against Nexus Mods, LOOT's releases and the games installed on this PC. They are ignored
//! by default; `cargo test --release skyrim -- --ignored --nocapture` runs them. They write only
//! into `STRATA_TEST_DIR` (or a temp folder).

use super::game::{self, Settings};
use super::{loot, Edition};
use crate::sources::nexus;
use std::path::{Path, PathBuf};

fn test_root() -> PathBuf {
    std::env::var_os("STRATA_TEST_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("strata-skyrim-live"))
}

#[test]
#[ignore]
fn loot_sets_itself_up_from_its_releases() {
    let root = test_root();
    std::fs::create_dir_all(&root).unwrap();
    let info = loot::setup(&root, |_, _| {}).expect("LOOT set up");
    println!("{info:#?}");
    assert!(info.installed && info.own && info.version.is_some());
    assert!(loot::own_dir(&root).join("LOOT.exe").is_file());
}

/// Only reads: needs both editions installed through Steam.
#[test]
#[ignore]
fn both_editions_are_found_on_this_pc() {
    for edition in [Edition::Le, Edition::Se] {
        let env = game::detect(edition, &Settings::default(), &test_root(), Some(Path::new(r"C:\local")));
        println!("{env:#?}");
        assert!(env.loc.problems.is_empty(), "{:?}", env.loc.problems);
        let dir = env.loc.game_dir.clone().expect("game folder");
        assert!(Path::new(&dir).join(edition.exe()).is_file());
        assert_eq!(env.store, "steam");
        assert!(env.my_games.is_some_and(|d| d.ends_with(if edition == Edition::Le { r"My Games\Skyrim" } else { r"My Games\Skyrim Special Edition" })));
    }
}

#[test]
#[ignore]
fn nexus_knows_both_editions() {
    for (edition, mod_id) in [(Edition::Le, 3863), (Edition::Se, 12604)] {
        let n = edition.def().nexus().unwrap();
        let d = nexus::details(n.domain, n.id, mod_id).expect("details");
        println!("{}: {} with {} files", n.domain, d.info.name, d.files.len());
        assert!(d.info.name.contains("SkyUI"));
        assert!(d.files.iter().any(|f| f.category == "MAIN"));
    }
}
