//! An author's Skyrim profile, and one that follows it, without a server.

use super::commands::tests::{new_profile, setup, zip};
use super::commands::{Profile, SkyrimState};
use super::plugin::tests::make;
use super::PACKS_SE;
use crate::common::deploy::fomod::{FilesCtx, Installer, Selections};
use crate::common::deploy::store;
use crate::common::profiles::ProfileFile;
use crate::modpack::code::Shared;
use crate::modpack::engine::{self, Cx, Outcome, Remote};
use crate::modpack::{share, store_blob, Definition, FileAction, ModAction, Origin, PackLink, PackMod, Plan};
use crate::sources::modhost::PackRef;
use crate::util::Res;
use std::fs;
use std::path::{Path, PathBuf};

const FOMOD: &str = r#"<config><moduleName>Choice</moduleName><installSteps order="Explicit"><installStep name="Pick"><optionalFileGroups order="Explicit"><group name="Which" type="SelectExactlyOne"><plugins order="Explicit">
    <plugin name="Red"><description/><files><file source="red\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    <plugin name="Blue"><description/><files><file source="blue\\Choice.esp" destination="Choice.esp"/></files><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group></optionalFileGroups></installStep></installSteps>
    <conditionalFileInstalls><patterns><pattern><dependencies operator="And"><fileDependency file="Lib.esm" state="Active"/></dependencies><files><file source="patch\\ForLib.esp" destination="ForLib.esp"/></files></pattern></patterns></conditionalFileInstalls></config>"#;

fn pick(option: usize) -> impl Fn(&str, Installer, FilesCtx, Selections) -> Res<Selections> {
    move |_, _, _, _| Ok(Selections::from([("0.0".to_string(), vec![option])]))
}

fn never(name: &str, _: Installer, _: FilesCtx, _: Selections) -> Res<Selections> {
    panic!("{name} asked the subscriber")
}

struct Archives {
    lib: PathBuf,
    lib2: PathBuf,
    patch: PathBuf,
    choice: PathBuf,
    own: PathBuf,
}

fn archives(root: &Path) -> Archives {
    let at = |name: &str, files: &[(&str, &[u8])]| {
        let path = root.join(name);
        zip(&path, files);
        path
    };
    let (red, blue) = (make(0, 44, &["Skyrim.esm"], "red"), make(0, 44, &["Skyrim.esm"], "blue"));
    Archives {
        lib: at("lib.zip", &[("Lib.esm", &make(1, 44, &["Skyrim.esm"], "a"))]),
        lib2: at("lib2.zip", &[("Lib.esm", &make(1, 44, &["Skyrim.esm"], "a2"))]),
        patch: at("patch.zip", &[("Patch.esp", &make(0, 44, &["Lib.esm"], "b"))]),
        choice: at("choice.zip", &[("fomod/ModuleConfig.xml", FOMOD.as_bytes()), ("red/Choice.esp", &red), ("blue/Choice.esp", &blue), ("patch/ForLib.esp", &make(0, 44, &["Lib.esm"], "p"))]),
        own: at("own.zip", &[("Own.esp", &make(0, 44, &["Skyrim.esm"], "o"))]),
    }
}

fn origin() -> Origin {
    Origin::Modhost(PackRef { server: "https://mods.example".into(), community: "skyrim-special-edition".into(), owner: "Team".into(), name: "Pack".into() })
}

fn cx(st: &SkyrimState) -> Cx<'_, SkyrimState> {
    Cx { app: None, st }
}

/// What a server would hand out for the author's profile.
fn publish(st: &SkyrimState, author: &str, revision: &str) -> Remote {
    let snap = engine::snapshot(&PACKS_SE, &cx(st), author, &[], &[], &[]).unwrap();
    for (sha, bytes) in &snap.blobs {
        store_blob(&st.data_dir, sha, bytes).unwrap();
    }
    engine::check_for(&PACKS_SE, &snap.definition).unwrap();
    let definition: Definition = serde_json::from_str(&serde_json::to_string(&snap.definition).unwrap()).unwrap();
    let Origin::Modhost(r) = origin() else { unreachable!() };
    crate::util::write_json(&engine::revision_path(&st.data_dir, &r, revision), &definition).unwrap();
    Remote { revision: revision.into(), definition }
}

fn follow(st: &SkyrimState, remote: &Remote) -> (String, Outcome) {
    let id = new_profile_named(st, "Follower");
    let mut p = st.load_profile(&id).unwrap();
    let base = Definition { community: "skyrim-special-edition".into(), ..Default::default() };
    p.header_mut().modpack = Some(PackLink { origin: origin(), author: false, applied: String::new(), base, auto: true, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] });
    st.save_profile(&mut p).unwrap();
    let out = apply(st, &id, remote);
    (id, out)
}

fn new_profile_named(st: &SkyrimState, name: &str) -> String {
    st.create_profile(&crate::common::profiles::NewProfile { name: name.into(), copy_of: None, options: serde_json::Value::Null }).unwrap()
}

fn apply(st: &SkyrimState, id: &str, remote: &Remote) -> Outcome {
    engine::apply(&PACKS_SE, &cx(st), id, remote, None, &|_, _, _, _| {}).unwrap()
}

fn plan(st: &SkyrimState, id: &str, remote: &Remote) -> Plan {
    let link = st.load_profile(id).unwrap().header().modpack.clone().unwrap();
    engine::plan_for(&PACKS_SE, &cx(st), id, &link, &remote.definition).unwrap()
}

/// The profile's mods, by name, with whether each is on.
fn mods(st: &SkyrimState, id: &str) -> Vec<(String, bool)> {
    let c = store::load(&st.data_dir);
    st.load_profile(id).unwrap().mods.iter().map(|m| (c[&m.key].name.clone(), m.enabled)).collect()
}

fn plugins(p: &Profile) -> Vec<String> {
    p.plugins.iter().filter(|e| !e.name.starts_with(['S', 'U', 'D', 'H'])).map(|e| format!("{}{}", if e.active { "*" } else { "" }, e.name)).collect()
}

fn choice_bytes(st: &SkyrimState, id: &str) -> Vec<u8> {
    let c = store::load(&st.data_dir);
    let p = st.load_profile(id).unwrap();
    let key = &p.mods.iter().find(|m| c[&m.key].name == "Choice").unwrap().key;
    fs::read(st.env().loc.mods_dir().join(key).join("Choice.esp")).unwrap()
}

fn set_plugins(st: &SkyrimState, id: &str, f: impl FnOnce(&mut Profile)) {
    let mut p = st.load_profile(id).unwrap();
    f(&mut p);
    st.save_profile(&mut p).unwrap();
}

fn on(name: &str) -> (String, bool) {
    (name.into(), true)
}

#[test]
fn a_followed_profile_gets_the_authors_mods_order_choices_and_plugins() {
    let (root, st) = setup("pack");
    let a = archives(&root);
    let author = new_profile(&st);
    st.install_nexus_test(&author, &a.lib, ("Lib", "MAIN", 10, 100), &never).unwrap();
    st.install_nexus_test(&author, &a.patch, ("Patch 1", "OPTIONAL", 10, 101), &never).unwrap();
    st.install_nexus_test(&author, &a.choice, ("Choice", "MAIN", 20, 200), &pick(1)).unwrap();
    st.install_test(&author, &a.own, "From disk", &never).unwrap();
    set_plugins(&st, &author, |p| {
        let patch = p.plugins.iter().position(|e| e.name == "Patch.esp").unwrap();
        let mut e = p.plugins.remove(patch);
        e.active = false;
        p.plugins.push(e);
    });
    let r1 = publish(&st, &author, "1");
    let keys: Vec<String> = r1.definition.mods.iter().map(PackMod::key).collect();
    assert_eq!((keys.len(), keys[0].as_str(), keys[2].as_str()), (3, "nexus:10", "nexus:20"));
    assert!(keys[1].starts_with("nexus:10:patch"), "{keys:?}");
    assert_eq!(r1.definition.config.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["profile/installers.json", "profile/plugins.txt"]);
    let list = r1.definition.config.iter().find(|f| f.path.ends_with("plugins.txt")).and_then(|f| crate::modpack::read_blob(&st.data_dir, &f.sha256)).unwrap();
    assert_eq!(list, "*Lib.esm\n*Choice.esp\n*ForLib.esp\nPatch.esp\n", "neither the game's own plugins nor a mod others cannot get");

    let (id, out) = follow(&st, &r1);
    assert!(out.problems.is_empty() && out.pending.is_empty(), "{:?}", out.problems);
    assert_eq!(mods(&st, &id), [on("Lib"), on("Patch 1"), on("Choice")]);
    assert_eq!(plugins(&st.load_profile(&id).unwrap()), ["*Lib.esm", "*Choice.esp", "*ForLib.esp", "Patch.esp"]);
    let none = plan(&st, &id, &r1);
    assert!(none.mods.is_empty() && none.files.is_empty() && none.order.is_none(), "{none:?}");

    // The subscriber adds a mod of their own ahead of the rest.
    let own = st.install_test(&id, &a.own, "Own", &never).unwrap();
    set_plugins(&st, &id, |p| {
        let at = p.mods.iter().position(|m| m.key == own).unwrap();
        let m = p.mods.remove(at);
        p.mods.insert(0, m);
    });
    let none = plan(&st, &id, &r1);
    assert!(none.mods.is_empty() && none.files.is_empty() && none.order.is_none(), "their own mod is no difference: {none:?}");

    // The author updates one mod, chooses otherwise in another, and moves a third.
    st.install_nexus_test(&author, &a.lib2, ("Lib", "MAIN", 10, 102), &never).unwrap();
    st.install_nexus_test(&author, &a.choice, ("Choice", "MAIN", 20, 200), &pick(0)).unwrap();
    set_plugins(&st, &author, |p| {
        p.mods.swap(1, 2);
        p.plugins.iter_mut().find(|e| e.name == "Patch.esp").unwrap().active = true;
    });
    let r2 = publish(&st, &author, "2");
    let p = plan(&st, &id, &r2);
    assert_eq!(p.mods.iter().map(|m| (m.key.as_str(), m.action)).collect::<Vec<_>>(), [("nexus:10", ModAction::Update)]);
    assert_eq!(p.files.iter().map(|f| (f.path.as_str(), f.action, f.conflict)).collect::<Vec<_>>(), [("profile/installers.json", FileAction::Replace, false), ("profile/plugins.txt", FileAction::Replace, false)]);
    assert!(p.order.as_ref().is_some_and(|o| !o.conflict));
    let blue = choice_bytes(&st, &id);
    let out = apply(&st, &id, &r2);
    assert!(out.problems.is_empty(), "{:?}", out.problems);
    assert_eq!(mods(&st, &id), [on("Own"), on("Lib"), on("Choice"), on("Patch 1")]);
    assert_ne!(choice_bytes(&st, &id), blue, "the installer's new choice");
    assert_eq!(plugins(&st.load_profile(&id).unwrap()), ["*Lib.esm", "*Choice.esp", "*ForLib.esp", "*Patch.esp", "*Own.esp"]);
    let none = plan(&st, &id, &r2);
    assert!(none.mods.is_empty() && none.files.is_empty() && none.order.is_none(), "{none:?}");
    let staging = st.env().loc.mods_dir().join(store::STAGING);
    assert!(!staging.read_dir().is_ok_and(|mut d| d.next().is_some()), "nothing is left in staging");

    // Both reorder the plugins.
    set_plugins(&st, &id, |p| p.plugins.reverse());
    set_plugins(&st, &author, |p| p.plugins.iter_mut().find(|e| e.name == "Choice.esp").unwrap().active = false);
    let r3 = publish(&st, &author, "3");
    assert!(plan(&st, &id, &r3).files.iter().any(|f| f.path == "profile/plugins.txt" && f.conflict));
    fs::remove_dir_all(&root).unwrap();
}

/// The author's profile as someone else reads it from its code.
fn code(st: &SkyrimState, author: &str) -> Shared {
    let options = share::options(&PACKS_SE, &cx(st), author).unwrap();
    let shared = share::share(&PACKS_SE, &cx(st), &options.defaults(author)).unwrap();
    Shared::from_code(&shared.to_code().unwrap()).unwrap()
}

#[test]
fn a_code_carries_order_choices_and_plugins() {
    let (root, st) = setup("code");
    let a = archives(&root);
    let author = new_profile(&st);
    st.install_nexus_test(&author, &a.lib, ("Lib", "MAIN", 10, 100), &never).unwrap();
    st.install_nexus_test(&author, &a.patch, ("Patch 1", "OPTIONAL", 10, 101), &never).unwrap();
    st.install_nexus_test(&author, &a.choice, ("Choice", "MAIN", 20, 200), &pick(1)).unwrap();
    st.install_test(&author, &a.own, "From disk", &never).unwrap();
    set_plugins(&st, &author, |p| {
        p.mods.swap(1, 2);
        p.mods[0].enabled = false;
        p.plugins.iter_mut().find(|e| e.name == "Patch.esp").unwrap().active = false;
    });
    let (theirs, order) = (mods(&st, &author), plugins(&st.load_profile(&author).unwrap()));
    let shared = code(&st, &author);
    let seen = share::preview(&PACKS_SE, &cx(&st), &shared).unwrap();
    assert_eq!(seen.name, "Main 2");
    assert_eq!(seen.mods.iter().map(|m| (m.name.as_str(), m.enabled, m.source.as_str())).collect::<Vec<_>>(), [("Lib", false, "Nexus Mods"), ("Choice", true, "Nexus Mods"), ("Patch 1", true, "Nexus Mods")]);

    let (id, out) = share::import(&PACKS_SE, &cx(&st), &shared, &seen.name, &|_, _, _, _| {}).unwrap();
    assert!(out.problems.is_empty() && out.pending.is_empty(), "{:?}", out.problems);
    assert_eq!(mods(&st, &id), theirs[..3]);
    assert_eq!(choice_bytes(&st, &id), choice_bytes(&st, &author));
    assert_eq!(plugins(&st.load_profile(&id).unwrap()), order.into_iter().filter(|p| !p.ends_with("Own.esp")).collect::<Vec<_>>());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_mod_downloaded_by_hand_goes_where_the_modpack_has_it() {
    let (root, st) = setup("pack-pending");
    let a = archives(&root);
    let author = new_profile(&st);
    st.install_nexus_test(&author, &a.lib, ("Lib", "MAIN", 10, 100), &never).unwrap();
    st.install_nexus_test(&author, &a.choice, ("Choice", "MAIN", 20, 200), &pick(1)).unwrap();
    st.install_nexus_test(&author, &a.patch, ("Patch 1", "OPTIONAL", 10, 101), &never).unwrap();
    set_plugins(&st, &author, |p| p.mods[1].enabled = false);
    let remote = publish(&st, &author, "1");
    let shared = code(&st, &author);
    // The subscriber has none of the author's files but the last.
    st.remove(&author, &store::load(&st.data_dir).iter().filter(|(_, m)| m.name != "Patch 1").map(|(k, _)| k.clone()).collect::<Vec<_>>()).unwrap();

    waits_for_its_place(&st, &a, follow(&st, &remote), &remote);
    fs::remove_dir_all(&root).unwrap();

    let (root, st) = setup("code-pending");
    let a = archives(&root);
    st.install_nexus_test(&new_profile(&st), &a.patch, ("Patch 1", "OPTIONAL", 10, 101), &never).unwrap();
    let imported = share::import(&PACKS_SE, &cx(&st), &shared, "Imported", &|_, _, _, _| {}).unwrap();
    waits_for_its_place(&st, &a, imported, &Remote { revision: "1".into(), definition: shared.definition });
    fs::remove_dir_all(&root).unwrap();
}

/// A profile whose first two mods, one of them off, wait for the user to download them.
fn waits_for_its_place(st: &SkyrimState, a: &Archives, (id, out): (String, Outcome), remote: &Remote) {
    assert_eq!(out.pending.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Lib", "Choice"], "{:?}", out.problems);
    assert_eq!(mods(st, &id), [on("Patch 1")]);

    // By now the page has a newer main file, and lists this one as old.
    st.install_nexus_test(&id, &a.choice, ("Choice", "OLD_VERSION", 20, 200), &never).unwrap();
    st.install_nexus_test(&id, &a.lib, ("Lib", "OLD_VERSION", 10, 100), &never).unwrap();
    assert_eq!(mods(st, &id), [on("Lib"), ("Choice".into(), false), on("Patch 1")]);
    let plugins = plugins(&st.load_profile(&id).unwrap());
    assert_eq!(plugins[..2], ["*Lib.esm", "*Choice.esp"], "{plugins:?}");
    let none = plan(st, &id, remote);
    assert!(none.mods.is_empty() && none.files.is_empty() && none.order.is_none(), "{none:?}");
}
