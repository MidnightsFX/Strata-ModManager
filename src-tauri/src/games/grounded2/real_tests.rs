//! Tests against the game installed on this PC and Nexus Mods. They are ignored by default;
//! `cargo test grounded2 -- --ignored --nocapture` runs them. They only read.

use super::{detect, Hooks, APP_ID, DEF, UE4SS_NEXUS_ID};
use crate::common::deploy::{Common, Hooks as _, Start};
use crate::sources::nexus;
use std::path::{Path, PathBuf};

/// Needs the game installed through Steam and started once.
#[test]
#[ignore]
fn the_game_is_found_on_this_pc() {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let env = detect(&Common::default(), &std::env::temp_dir().join("strata-grounded2-live"), local.as_deref());
    println!("{env:#?}");
    assert!(env.loc.problems.is_empty(), "{:?}", env.loc.problems);
    let hooks = Hooks { local_appdata: local.clone() };
    assert!(matches!(hooks.start(&Common::default(), &env, false), Some(Start::Steam(APP_ID))), "Steam's copy is started by Steam");
    let dir = PathBuf::from(env.loc.game_dir.expect("game folder"));
    assert!(dir.join("Augusta/Content/Paks").is_dir());
    assert_eq!(env.binaries, "Win64");
    assert!(dir.join("Augusta/Binaries/Win64").is_dir());
    assert!(Path::new(&env.config_dir.expect("settings folder")).join("GameUserSettings.ini").is_file());
}

#[test]
#[ignore]
fn nexus_has_ue4ss_for_the_game() {
    let n = DEF.nexus().unwrap();
    let d = nexus::details(n.domain, n.id, UE4SS_NEXUS_ID.parse().unwrap()).expect("details");
    println!("{}: {} with {} files", n.domain, d.info.name, d.files.len());
    assert!(d.info.name.to_lowercase().contains("ue4ss"));
}
