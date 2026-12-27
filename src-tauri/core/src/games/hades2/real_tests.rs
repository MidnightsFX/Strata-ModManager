//! Tests against the live source and the Hades II install on this machine. They are ignored by
//! default and only read the game: listings and packages go into a temp folder.

use super::{BEP, HELL2MODDING};
use crate::common::bepinex::commands::{haves, install_into, loader_item, scan_profile};
use crate::common::bepinex::{game, profile, scan, BepState};
use crate::sources::index;
use crate::sources::resolve::{self, Request};

#[test]
#[ignore]
fn the_game_is_found_on_this_pc() {
    let env = game::detect(&BEP, &Default::default());
    println!("{env:#?}");
    assert!(env.game_dir.is_some_and(|d| d.ends_with("Ship")));
    assert!(env.exe.is_some_and(|e| e.ends_with("Hades2.exe")));
}

#[test]
#[ignore]
fn a_profile_gets_the_loader_and_a_mod_with_what_it_needs() {
    let root = std::env::temp_dir().join(format!("strata-hades2-live-{}", std::process::id()));
    let st = BepState::new(&BEP, &root);
    let sources = st.sources();
    assert_eq!(sources.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["thunderstore"], "Hexium has no Hades II listing");
    st.set_index(index::refresh(&st.data_dir, &sources[0], false).unwrap().unwrap());
    println!("{} packages", st.index("thunderstore").unwrap().packages.len());

    let p = profile::create(&HELL2MODDING, &st.data_dir, "Live").unwrap();
    let mut items = vec![loader_item(&st).unwrap()];
    assert_eq!(items[0].full_name, BEP.pack);
    let requests = [Request { source: "thunderstore".into(), full_name: "PonyWarrior-PonyMenu".into(), version: None }];
    let plan = resolve::plan(&st.indexes(), &haves(&p), HELL2MODDING.resolver(true), &requests);
    assert!(plan.missing.is_empty(), "{:?}", plan.missing);
    items.extend(plan.items);
    println!("{:?}", items.iter().map(|i| format!("{} {}", i.full_name, i.version)).collect::<Vec<_>>());
    let errors = install_into(&st, &p.header.id, &items, &|_, _, _, _| {}).unwrap();
    assert!(errors.is_empty(), "{errors:?}");

    let s = scan_profile(&st, &profile::load(&st.data_dir, &p.header.id).unwrap()).unwrap();
    assert!(s.loader.is_some_and(|l| l.present && l.managed));
    assert_eq!(s.mods.len(), items.len() - 1);
    let dir = profile::path(&st.data_dir, &p.header.id).unwrap();
    for m in &s.mods {
        assert!(dir.join("ReturnOfModding/plugins").join(&m.package).join("main.lua").is_file(), "{} has a main.lua", m.package);
    }
    assert!(!s.issues.iter().any(|i| i.severity == scan::Severity::Error), "{:?}", s.issues);
    std::fs::remove_dir_all(&root).unwrap();
}
