//! Conan Exiles modpacks: Workshop items in load order, the profile's server settings files, and
//! the edition they are made for.

use super::commands::{self, load_profile, store_profile, ConanState, Entry, Profile};
use super::game::{self, Edition, APP_ID};
use super::scan::{Catalog, LOCAL};
use super::Conan;
use crate::common::mods::{ModRow, ProgressFn, WORKSHOP};
use crate::common::profiles;
use crate::context::Core;
use crate::modpack::engine::{list_after, Commit, Cx, Job, Outcome, PackGame, Secret, SnapshotMods};
use crate::modpack::{Definition, Kind, LocalMod, PackMod, ShareMod};
use crate::steam::{steamcmd, workshop_jobs};
use crate::util::Res;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;
use std::sync::Arc;

const COMMUNITY: &str = "conan-exiles";
const SETTINGS: &str = "server/";

/// The server's passwords, which stay with each profile.
const SECRETS: [Secret; 3] = [
    Secret { file: "Engine.ini", section: "OnlineSubsystem", key: "ServerPassword" },
    Secret { file: "ServerSettings.ini", section: "ServerSettings", key: "AdminPassword" },
    Secret { file: "Game.ini", section: "RconPlugin", key: "RconPassword" },
];

/// What a modpack names a mod by; loose paks keep their own key.
pub fn key_of(id: &str) -> String {
    if id.starts_with(LOCAL) {
        id.to_string()
    } else {
        format!("{WORKSHOP}:{id}")
    }
}

fn id_of(key: &str) -> &str {
    key.strip_prefix(WORKSHOP).and_then(|k| k.strip_prefix(':')).unwrap_or(key)
}

/// Steam's update time, which is all it says of a Workshop item's version.
fn version_of(m: &ModRow) -> Option<String> {
    m.updated.map(|t| t.to_string())
}

/// An installed mod the game can load.
fn installed<'a>(c: &'a Catalog, id: &str) -> Option<&'a ModRow> {
    c.get(id).filter(|_| c.pak(id).is_some())
}

fn local_mod(m: &ModRow, enabled: bool) -> LocalMod {
    LocalMod { key: key_of(&m.key), name: m.name.clone(), label: m.name.clone(), version: version_of(m).unwrap_or_default(), file: None, enabled, from_source: !m.key.starts_with(LOCAL) }
}

/// The listed mods in load order, then the modpack's installed ones that are not listed, as off.
/// A listed mod that is not installed is not there.
pub fn local_mods(p: &Profile, c: &Catalog, members: &HashSet<String>) -> Vec<LocalMod> {
    let listed: HashSet<&str> = p.mods.iter().map(|e| e.id.as_str()).collect();
    let mut out: Vec<LocalMod> = p.mods.iter().filter_map(|e| installed(c, &e.id)).map(|m| local_mod(m, true)).collect();
    out.extend(c.mods.iter().filter(|m| !listed.contains(m.key.as_str()) && members.contains(&key_of(&m.key)) && c.pak(&m.key).is_some()).map(|m| local_mod(m, false)));
    out
}

fn unshareable(e: &Entry, c: &Catalog) -> Option<&'static str> {
    if e.id.starts_with(LOCAL) {
        Some("It was put in the game's Mods folder by hand, so others could not download it.")
    } else if installed(c, &e.id).and_then(version_of).is_none() {
        Some("It is not installed yet.")
    } else {
        None
    }
}

fn label(e: &Entry, c: &Catalog) -> String {
    c.get(&e.id).map(|m| m.name.clone()).or_else(|| e.name.clone()).unwrap_or_else(|| e.id.clone())
}

pub fn snapshot_mods(p: &Profile, c: &Catalog) -> SnapshotMods {
    let mut out = SnapshotMods::default();
    for e in &p.mods {
        match installed(c, &e.id).and_then(|m| Some((m, version_of(m)?))).filter(|_| unshareable(e, c).is_none()) {
            Some((m, version)) => out.mods.push(PackMod {
                source: WORKSHOP.into(),
                id: e.id.clone(),
                version,
                enabled: true,
                name: Some(m.name.clone()),
                url: Some(crate::steam::source::item_page(&e.id)),
                ..Default::default()
            }),
            None => out.unshareable.push((key_of(&e.id), label(e, c))),
        }
    }
    out
}

fn edition_name(e: Edition) -> &'static str {
    match e {
        Edition::Enhanced => "enhanced",
        Edition::Legacy => "legacy",
    }
}

pub fn new_list(p: &Profile, c: &Catalog, work: &Commit<()>, out: &mut Outcome) -> Vec<Entry> {
    let local: Vec<String> = p.mods.iter().map(|e| key_of(&e.id)).collect();
    let can_add = |key: &str| match installed(c, id_of(key)) {
        Some(_) => Ok(true),
        None => Err(format!("{}: it is not installed", c.get(id_of(key)).map_or(id_of(key), |m| m.name.as_str()))),
    };
    let keys = list_after(&local, work, |_| false, can_add, out);
    keys.iter().map(|k| Entry { id: id_of(k).to_string(), name: p.mods.iter().find(|e| key_of(&e.id) == *k).and_then(|e| e.name.clone()) }).collect()
}

fn catalog(cx: &Cx<ConanState>) -> Arc<Catalog> {
    commands::catalog(cx.st, cx.steamcmd().map(|e| steamcmd::content_dir(&e, APP_ID)).as_deref())
}

impl PackGame for Conan {
    type State = ConanState;
    type Fetched = ();

    fn state<'a>(&self, app: &'a Core) -> &'a ConanState {
        app.state::<ConanState>()
    }

    fn community(&self) -> &'static str {
        COMMUNITY
    }

    fn title(&self) -> &'static str {
        "Conan Exiles"
    }

    fn data_dir<'a>(&self, st: &'a ConanState) -> &'a Path {
        &st.data_dir
    }

    fn lock<'a>(&self, st: &'a ConanState) -> OpsGuard<'a> {
        st.lock_ops()
    }

    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Workshop]
    }

    fn ordered(&self) -> bool {
        true
    }

    fn config_root(&self) -> &'static str {
        SETTINGS
    }

    fn files_dir(&self, cx: &Cx<ConanState>, profile: &str) -> Res<PathBuf> {
        profiles::path(&cx.st.data_dir, profile)
    }

    /// The server reads the `.ini` files of one folder.
    fn config_rule(&self, path: &str) -> bool {
        path.strip_prefix(SETTINGS).is_some_and(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".ini"))
    }

    fn secrets(&self) -> &'static [Secret] {
        &SECRETS
    }

    fn environment(&self, cx: &Cx<ConanState>, _profile: &str) -> Res<BTreeMap<String, String>> {
        catalog(cx);
        Ok(BTreeMap::from([("edition".to_string(), edition_name(cx.st.lock().env.edition).to_string())]))
    }

    fn describe_environment(&self, env: &BTreeMap<String, String>) -> String {
        match env.get("edition").map(String::as_str) {
            Some("enhanced") => "the Enhanced edition".into(),
            Some("legacy") => "the Legacy edition".into(),
            _ => env.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "),
        }
    }

    fn local_mods(&self, cx: &Cx<ConanState>, profile: &str, members: &HashSet<String>) -> Res<Vec<LocalMod>> {
        let p = load_profile(cx.st, profile)?;
        Ok(local_mods(&p, &catalog(cx), members))
    }

    fn needs(&self, cx: &Cx<ConanState>, _profile: &str, _remote: &Definition) -> HashMap<String, Vec<String>> {
        cx.st.lock().required.iter().map(|(id, r)| (key_of(id), r.items.iter().map(|(child, _)| key_of(child)).collect())).collect()
    }

    fn snapshot_mods(&self, cx: &Cx<ConanState>, profile: &str) -> Res<SnapshotMods> {
        let p = load_profile(cx.st, profile)?;
        Ok(snapshot_mods(&p, &catalog(cx)))
    }

    fn share_mods(&self, cx: &Cx<ConanState>, profile: &str) -> Res<Vec<ShareMod>> {
        let p = load_profile(cx.st, profile)?;
        let c = catalog(cx);
        Ok(p.mods.iter().map(|e| ShareMod { key: key_of(&e.id), name: label(e, &c), version: installed(&c, &e.id).and_then(version_of).unwrap_or_default(), unshareable: unshareable(e, &c), needed_by: vec![] }).collect())
    }

    /// Gets the Workshop items that are not installed. Steam updates the others by itself.
    fn fetch(&self, cx: &Cx<ConanState>, _profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<()> {
        let c = catalog(cx);
        let wanted: Vec<(String, String)> = job.installs.iter().filter(|m| installed(&c, &m.id).is_none()).map(|m| (m.id.clone(), m.label().to_string())).collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let steamcmd = cx.steamcmd();
        let failed = workshop_jobs::get(&workshop_jobs::Fetch { app_id: APP_ID, steamcmd: steamcmd.clone(), complete: &super::mods::has_pak }, &wanted, progress);
        for (id, why) in failed {
            out.fail(key_of(&id), why);
        }
        commands::rescan_with(cx.st, steamcmd.map(|e| steamcmd::content_dir(&e, APP_ID)).as_deref());
        Ok(())
    }

    /// Removing a mod only takes it off the list: Workshop items are shared by every profile.
    fn commit(&self, cx: &Cx<ConanState>, profile: &str, work: Commit<()>, out: &mut Outcome, _progress: ProgressFn) -> Res<()> {
        let st = cx.st;
        let mut p = load_profile(st, profile)?;
        let c = catalog(cx);
        p.mods = new_list(&p, &c, &work, out);
        store_profile(st, &mut p)?;
        if st.lock().settings.active_profile.as_deref() == Some(profile) {
            commands::apply(st, &p)?;
        }
        Ok(())
    }

    fn in_use(&self, cx: &Cx<ConanState>, profile: &str) -> Option<String> {
        let active = cx.st.lock().settings.active_profile.as_deref() == Some(profile);
        if active && !game::running().is_empty() {
            return Some("Conan Exiles".into());
        }
        (crate::common::server::running_profile(&cx.st.data_dir, self).as_deref() == Some(profile)).then(|| "Conan Exiles Dedicated Server".into())
    }

    fn create_profile(&self, cx: &Cx<ConanState>, name: &str, _env: &BTreeMap<String, String>) -> Res<String> {
        let mut p: Profile = profiles::create(&cx.st.data_dir, name, |_: &mut Profile, _| Ok(()))?;
        store_profile(cx.st, &mut p)?;
        Ok(p.header.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::mods::InstalledBy;

    fn row(key: &str, updated: Option<i64>) -> ModRow {
        let mut m = super::super::scan::row(key.into(), Some(Path::new(&format!("C:/w/{key}/m.pak"))), None, InstalledBy::Steam, Edition::Enhanced);
        m.updated = updated;
        m
    }

    fn entry(id: &str) -> Entry {
        Entry { id: id.into(), name: None }
    }

    #[test]
    fn the_list_is_what_a_modpack_names() {
        let c = Catalog { mods: vec![row("1", Some(100)), row("2", Some(200)), row("3", None), row("local:x.pak", Some(5)), row("4", Some(400))], ..Default::default() };
        let p = Profile { mods: vec![entry("2"), entry("local:x.pak"), entry("1"), entry("9")], ..Default::default() };
        let snap = snapshot_mods(&p, &c);
        assert_eq!(snap.mods.iter().map(|m| (m.key(), m.version.as_str())).collect::<Vec<_>>(), [("workshop:2".to_string(), "200"), ("workshop:1".to_string(), "100")]);
        assert_eq!(snap.unshareable.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["local:x.pak", "workshop:9"]);

        let members = HashSet::from(["workshop:4".to_string()]);
        let local: Vec<(String, bool, bool)> = local_mods(&p, &c, &members).into_iter().map(|m| (m.key, m.enabled, m.from_source)).collect();
        assert_eq!(local, [("workshop:2".into(), true, true), ("local:x.pak".into(), true, false), ("workshop:1".into(), true, true), ("workshop:4".into(), false, true)]);
    }

    #[test]
    fn a_new_list_keeps_the_subscribers_place_for_their_own_mods() {
        let c = Catalog { mods: ["1", "2", "3", "4", "local:x.pak"].iter().map(|k| row(k, Some(1))).collect(), ..Default::default() };
        let p = Profile { mods: vec![entry("1"), entry("local:x.pak"), entry("2"), entry("3")], ..Default::default() };
        let remote: Vec<String> = ["workshop:3", "workshop:1", "workshop:4"].map(String::from).to_vec();
        let mut out = Outcome::default();
        let toggles = [("workshop:4".to_string(), true), ("workshop:9".to_string(), true)];
        let work = Commit { removals: vec!["workshop:2".to_string()], fetched: (), toggles: toggles.to_vec(), order: Some((remote, true)) };
        let list = new_list(&p, &c, &work, &mut out);
        assert_eq!(list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["3", "1", "local:x.pak", "4"]);
        assert_eq!(out.failed, HashSet::from(["workshop:9".to_string()]));
    }

    #[test]
    fn a_code_carries_the_list_and_the_chosen_server_settings() {
        use crate::modpack::code::Shared;
        use crate::modpack::{share, SettingRef};
        let dir = std::env::temp_dir().join(format!("strata-conan-code-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = Catalog { mods: ["1", "2", "3", "local:x.pak"].iter().map(|k| row(k, Some(1))).collect(), ..Default::default() };
        let st = ConanState::with_mods(dir.clone(), c);
        let cx = Cx { app: None, st: &st };
        let mut p: Profile = profiles::create(&dir, "Server", |_: &mut Profile, _| Ok(())).unwrap();
        p.mods = ["3", "local:x.pak", "1"].map(entry).to_vec();
        store_profile(&st, &mut p).unwrap();
        let ini = "[ServerSettings]\r\nAdminPassword=admin\r\nPVPEnabled=True\r\nDiscordToken=a.b\r\n";
        let server = |id: &str| profiles::path(&dir, id).unwrap().join("server/ServerSettings.ini");
        std::fs::create_dir_all(server(&p.header.id).parent().unwrap()).unwrap();
        std::fs::write(server(&p.header.id), ini).unwrap();

        let options = share::options(&Conan, &cx, &p.header.id).unwrap();
        assert_eq!(options.files.iter().map(|f| (f.path.as_str(), f.settings, f.on)).collect::<Vec<_>>(), [("server/ServerSettings.ini", None, false)]);
        assert_eq!(options.secrets, [SettingRef { path: "server/ServerSettings.ini".into(), section: "ServerSettings".into(), key: "DiscordToken".into() }]);
        assert_eq!(options.mods.iter().filter(|m| m.unshareable.is_some()).count(), 1);
        let mut req = options.defaults(&p.header.id);
        assert!(share::share(&Conan, &cx, &req).unwrap().definition.config.is_empty());
        req.files.push("server/ServerSettings.ini".into());
        let shared = Shared::from_code(&share::share(&Conan, &cx, &req).unwrap().to_code().unwrap()).unwrap();
        let (id, out) = share::import(&Conan, &cx, &shared, "Copy", &|_, _, _, _| {}).unwrap();
        assert!(out.problems.is_empty(), "{:?}", out.problems);
        assert_eq!(load_profile(&st, &id).unwrap().mods.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["3", "1"]);
        assert_eq!(std::fs::read_to_string(server(&id)).unwrap(), "[ServerSettings]\r\nPVPEnabled=True\r\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn server_passwords_never_travel() {
        use crate::formats::ini::{self, Dialect};
        let dir = std::env::temp_dir().join(format!("strata-conan-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("server/sub")).unwrap();
        std::fs::write(dir.join("server/Engine.ini"), "[OnlineSubsystem]\r\nServerName=Mine\r\nserverpassword=hunter2\r\n").unwrap();
        std::fs::write(dir.join("server/Game.ini"), "[RconPlugin]\r\nRconEnabled=1\r\nRconPassword=rcon\r\n").unwrap();
        std::fs::write(dir.join("server/ServerSettings.ini"), "[ServerSettings]\r\nAdminPassword=admin\r\nPVPEnabled=True\r\n").unwrap();
        std::fs::write(dir.join("server/sub/Other.ini"), "[x]\r\ny=1\r\n").unwrap();
        std::fs::write(dir.join("server/notes.txt"), "hi").unwrap();
        let snap = crate::modpack::engine::snapshot_of(&Conan, &dir, SnapshotMods::default(), BTreeMap::new(), &[], &[], &[]).unwrap();
        assert_eq!(snap.definition.config.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["server/Engine.ini", "server/Game.ini", "server/ServerSettings.ini"]);
        let all: String = snap.blobs.values().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
        assert!(!all.contains("hunter2") && !all.contains("rcon\r") && !all.contains("admin"), "{all}");
        let engine = snap.blobs.values().map(|b| String::from_utf8_lossy(b).into_owned()).find(|t| t.contains("OnlineSubsystem")).unwrap();
        assert_eq!(ini::get(Dialect::Ini, &engine, "OnlineSubsystem", "ServerName").as_deref(), Some("Mine"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
