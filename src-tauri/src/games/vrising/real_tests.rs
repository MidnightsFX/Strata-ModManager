//! Tests against the live sources and the V Rising install on this machine. They are ignored by
//! default and only read: listings go into a temp folder, never the game's.

use super::BEP;
use crate::common::bepinex::commands::loader_item;
use crate::common::bepinex::{game, BepState};
use crate::sources::{index, nexus};
use std::path::PathBuf;

#[test]
#[ignore]
fn the_game_and_its_server_are_found_on_this_pc() {
    let env = game::detect(&BEP, &Default::default());
    println!("{env:#?}");
    let dir = PathBuf::from(env.game_dir.expect("V Rising is installed"));
    assert!(env.exe.is_some_and(|e| e.ends_with("VRising.exe")));
    let server = PathBuf::from(env.server_dir.expect("a server is found"));
    assert!(server.join("VRisingServer.exe").is_file());
    if crate::steam::library::find_app(1829350, "VRisingDedicatedServer").is_none() {
        assert_eq!(server, dir.join("VRising_Server"), "without the dedicated server, the game's own copy is used");
    }
}

#[test]
#[ignore]
fn thunderstore_has_the_bepinex_pack() {
    let root = std::env::temp_dir().join(format!("strata-vrising-live-{}", std::process::id()));
    let st = BepState::new(&BEP, &root);
    let sources = st.sources();
    assert_eq!(sources.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["thunderstore"], "Hexium has no V Rising listing");
    st.set_index(index::refresh(&st.data_dir, &sources[0], false).unwrap().unwrap());
    let i = st.index("thunderstore").unwrap();
    println!("{} packages", i.packages.len());
    let item = loader_item(&st).unwrap();
    println!("{} {} {}", item.full_name, item.version, item.url);
    assert_eq!(item.full_name, BEP.loader);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
#[ignore]
fn nexus_has_mods_for_the_game() {
    let page = nexus::search("vrising", "", "endorsements", 0, 5, false).unwrap();
    println!("{} mods; first {:?}", page.total, page.mods.iter().map(|m| &m.name).collect::<Vec<_>>());
    assert!(page.total > 0);
}
