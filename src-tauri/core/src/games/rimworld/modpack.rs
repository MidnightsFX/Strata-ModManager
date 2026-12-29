//! RimWorld modpacks: Workshop items and the game's own content in load order, with the mods'
//! settings files. A profile that follows one is isolated, so the pack's settings never touch the
//! game's own folder.

use super::commands::{self, AppState};
use super::game::{self, APP_ID};
use super::model::Catalog;
use super::profiles::{self, Profile, ProfileEntry};
use super::RimWorld;
use crate::common::mods::{InstalledBy, ModRow, ProgressFn, WORKSHOP};
use crate::context::Core;
use crate::modpack::engine::{list_after, Commit, Cx, Job, Outcome, PackGame, SnapshotMods};
use crate::modpack::{Definition, Kind, LocalMod, PackMod, ShareMod, OFFICIAL};
use crate::steam::{steamcmd, workshop_jobs};
use crate::util::Res;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;
use std::sync::Arc;

const COMMUNITY: &str = "rimworld";
const CONFIG: &str = "Config/";
const LOCAL: &str = "local:";
/// The game's settings files that stay with each player.
const OWN_SETTINGS: [&str; 2] = ["Prefs.xml", "KeyPrefs.xml"];

const HAND_ADDED: &str = "It was put in the game's Mods folder by hand, so others could not download it.";
const NOT_INSTALLED: &str = "It is not installed.";
const BROKEN: &str = "The game cannot load it.";

/// What a modpack names an installed mod by: the game's own content by package id, the rest by
/// Workshop id.
pub fn row_key(m: &ModRow) -> Option<String> {
    if m.installed_by == InstalledBy::Game {
        Some(format!("{OFFICIAL}:{}", m.key))
    } else {
        m.workshop_id().map(|w| format!("{WORKSHOP}:{w}"))
    }
}

fn is_official(key: &str) -> bool {
    key.strip_prefix(OFFICIAL).is_some_and(|k| k.starts_with(':'))
}

fn installed<'a>(c: &'a Catalog, id: &str) -> Option<&'a ModRow> {
    c.get(id).filter(|m| m.problem.is_none())
}

fn by_key<'a>(c: &'a Catalog, key: &str) -> Option<&'a ModRow> {
    let (kind, id) = key.split_once(':')?;
    match kind {
        WORKSHOP => c.by_workshop_id(id),
        _ => installed(c, id),
    }
}

/// The key of an entry of a profile's list, installed or not.
fn entry_key(e: &ProfileEntry, c: &Catalog) -> String {
    match installed(c, &e.id) {
        Some(m) => row_key(m).unwrap_or_else(|| format!("{LOCAL}{}", m.key)),
        None => match e.id.strip_prefix("steam:").or(e.workshop_id.as_deref()).or_else(|| c.get(&e.id).and_then(ModRow::workshop_id)) {
            Some(ws) => format!("{WORKSHOP}:{ws}"),
            None if game::OFFICIAL_IDS.contains(&e.id.as_str()) => format!("{OFFICIAL}:{}", e.id),
            None => format!("{LOCAL}{}", e.id),
        },
    }
}

/// The game's version for its own content, Steam's update time for Workshop items.
fn version_of(m: &ModRow, game_version: &str) -> Option<String> {
    match m.installed_by {
        InstalledBy::Game => Some(game_version.to_string()),
        _ => m.updated.map(|t| t.to_string()),
    }
}

fn local_mod(m: &ModRow, key: String, enabled: bool, game_version: &str) -> LocalMod {
    LocalMod { from_source: !key.starts_with(LOCAL), key, name: m.name.clone(), label: m.name.clone(), version: version_of(m, game_version).unwrap_or_default(), file: None, enabled }
}

/// The listed mods in load order, then the modpack's installed ones that are not listed, as off.
/// A listed mod that is not installed is not there.
pub fn local_mods(p: &Profile, c: &Catalog, members: &HashSet<String>, game_version: &str) -> Vec<LocalMod> {
    let mut seen = HashSet::new();
    let mut out: Vec<LocalMod> = p.mods.iter().filter_map(|e| Some((installed(c, &e.id)?, entry_key(e, c)))).filter(|(_, k)| seen.insert(k.clone())).map(|(m, k)| local_mod(m, k, true, game_version)).collect();
    for m in c.mods.iter().filter(|m| m.problem.is_none()) {
        if let Some(k) = row_key(m).filter(|k| members.contains(k) && seen.insert(k.clone())) {
            out.push(local_mod(m, k, false, game_version));
        }
    }
    out
}

fn unshareable(e: &ProfileEntry, c: &Catalog) -> Option<&'static str> {
    match c.get(&e.id) {
        None => Some(NOT_INSTALLED),
        Some(m) if m.problem.is_some() => Some(BROKEN),
        Some(m) if row_key(m).is_none() => Some(HAND_ADDED),
        Some(m) if m.installed_by != InstalledBy::Game && m.updated.is_none() => Some(NOT_INSTALLED),
        Some(_) => None,
    }
}

fn label(e: &ProfileEntry, c: &Catalog) -> String {
    c.get(&e.id).map(|m| m.name.clone()).or_else(|| e.name.clone()).unwrap_or_else(|| e.id.clone())
}

pub fn snapshot_mods(p: &Profile, c: &Catalog, game_version: &str) -> SnapshotMods {
    let mut out = SnapshotMods::default();
    for e in &p.mods {
        let shared = installed(c, &e.id).filter(|_| unshareable(e, c).is_none()).and_then(|m| Some((m, version_of(m, game_version)?)));
        match shared {
            Some((m, version)) if m.installed_by == InstalledBy::Game => {
                out.mods.push(PackMod { source: OFFICIAL.into(), id: m.package.clone(), version, enabled: true, name: Some(m.name.clone()), ..Default::default() })
            }
            Some((m, version)) => {
                let id = m.workshop_id().unwrap_or_default().to_string();
                let url = Some(crate::steam::source::item_page(&id));
                out.mods.push(PackMod { source: WORKSHOP.into(), id, version, enabled: true, name: Some(m.name.clone()), url, ..Default::default() })
            }
            None => out.unshareable.push((entry_key(e, c), label(e, c))),
        }
    }
    out
}

/// Each installed mod's dependencies, as the modpack keys of the mods that meet them.
fn needs(c: &Catalog) -> HashMap<String, Vec<String>> {
    let dep_key = |d: &crate::common::mods::Dependency| {
        c.find(&d.key).filter(|m| m.problem.is_none()).and_then(row_key).or_else(|| d.fetch.as_ref().and_then(|f| f.workshop_id()).map(|w| format!("{WORKSHOP}:{w}")))
    };
    c.mods.iter().filter_map(|m| Some((row_key(m)?, m.dependencies.iter().filter_map(dep_key).collect()))).collect()
}

/// The game's own content stays first. An expansion that is not installed was reported when
/// fetched, so it is left out without failing.
pub fn new_list(p: &Profile, c: &Catalog, work: &Commit<()>, out: &mut Outcome) -> Vec<ProfileEntry> {
    let local: Vec<String> = p.mods.iter().map(|e| entry_key(e, c)).collect();
    let can_add = |key: &str| match by_key(c, key) {
        Some(_) => Ok(true),
        None if is_official(key) => Ok(false),
        None => Err(format!("{key}: it is not installed")),
    };
    let keys = list_after(&local, work, is_official, can_add, out);
    let own: HashMap<String, &ProfileEntry> = p.mods.iter().map(|e| (entry_key(e, c), e)).collect();
    keys.iter()
        .filter_map(|k| match own.get(k) {
            Some(e) => Some((*e).clone()),
            None => by_key(c, k).map(|m| ProfileEntry { id: m.key.clone(), workshop_id: m.workshop_id().map(str::to_string), name: Some(m.name.clone()) }),
        })
        .collect()
}

fn steamcmd_content(cx: &Cx<AppState>) -> Option<PathBuf> {
    cx.steamcmd().map(|e| steamcmd::content_dir(&e, APP_ID))
}

fn catalog(cx: &Cx<AppState>) -> Arc<Catalog> {
    commands::catalog(cx.st, steamcmd_content(cx).as_deref())
}

fn game_version(cx: &Cx<AppState>) -> String {
    catalog(cx);
    cx.st.lock().env.version.clone()
}

impl PackGame for RimWorld {
    type State = AppState;
    type Fetched = ();

    fn state<'a>(&self, app: &'a Core) -> &'a AppState {
        app.state::<AppState>()
    }

    fn community(&self) -> &'static str {
        COMMUNITY
    }

    fn title(&self) -> &'static str {
        "RimWorld"
    }

    fn data_dir<'a>(&self, st: &'a AppState) -> &'a Path {
        &st.data_dir
    }

    fn lock<'a>(&self, st: &'a AppState) -> OpsGuard<'a> {
        st.lock_ops()
    }

    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Workshop, Kind::Official]
    }

    fn ordered(&self) -> bool {
        true
    }

    fn config_root(&self) -> &'static str {
        CONFIG
    }

    /// An isolated profile's own data folder; otherwise the game's, which it shares.
    fn files_dir(&self, cx: &Cx<AppState>, profile: &str) -> Res<PathBuf> {
        if profiles::load(&cx.st.data_dir, profile)?.isolated {
            return Ok(profiles::save_data_dir(&cx.st.data_dir, profile));
        }
        catalog(cx);
        cx.st.lock().env.config_dir().ok_or_else(|| "The game's data folder is unknown. Set it in Settings.".to_string())
    }

    /// Mods' own settings. Workshop mods name theirs by Workshop id, so the names match on every
    /// machine.
    fn config_rule(&self, path: &str) -> bool {
        path.strip_prefix(CONFIG).is_some_and(|name| !name.contains('/') && name.starts_with("Mod_") && name.to_ascii_lowercase().ends_with(".xml"))
    }

    fn environment(&self, cx: &Cx<AppState>, _profile: &str) -> Res<BTreeMap<String, String>> {
        Ok(BTreeMap::from([("version".to_string(), game_version(cx))]))
    }

    fn describe_environment(&self, env: &BTreeMap<String, String>) -> String {
        match env.get("version") {
            Some(v) => format!("RimWorld {v}"),
            None => env.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "),
        }
    }

    fn local_mods(&self, cx: &Cx<AppState>, profile: &str, members: &HashSet<String>) -> Res<Vec<LocalMod>> {
        let p = profiles::load(&cx.st.data_dir, profile)?;
        Ok(local_mods(&p, &catalog(cx), members, &game_version(cx)))
    }

    fn needs(&self, cx: &Cx<AppState>, _profile: &str, _remote: &Definition) -> HashMap<String, Vec<String>> {
        needs(&catalog(cx))
    }

    fn leads(&self, key: &str) -> bool {
        is_official(key)
    }

    /// A profile that shares the game's settings folder finds the files of every mod ever used
    /// there. The game names them `Mod_<the mod's folder>_<class>.xml`, and a Workshop mod's folder
    /// is its number.
    fn leftovers(&self, cx: &Cx<AppState>, profile: &str, files: &[(String, String)]) -> Res<HashSet<String>> {
        let p = profiles::load(&cx.st.data_dir, profile)?;
        let c = catalog(cx);
        let listed: HashSet<String> = p.mods.iter().map(|e| entry_key(e, &c)).collect();
        let item = |path: &str| path.strip_prefix(CONFIG)?.strip_prefix("Mod_")?.split_once('_').map(|(folder, _)| folder.to_string()).filter(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
        Ok(files.iter().filter(|(path, _)| item(path).is_some_and(|id| !listed.contains(&format!("{WORKSHOP}:{id}")))).map(|(path, _)| path.clone()).collect())
    }

    fn snapshot_mods(&self, cx: &Cx<AppState>, profile: &str) -> Res<SnapshotMods> {
        let p = profiles::load(&cx.st.data_dir, profile)?;
        Ok(snapshot_mods(&p, &catalog(cx), &game_version(cx)))
    }

    fn share_mods(&self, cx: &Cx<AppState>, profile: &str) -> Res<Vec<ShareMod>> {
        let p = profiles::load(&cx.st.data_dir, profile)?;
        let (c, v) = (catalog(cx), game_version(cx));
        Ok(p.mods.iter().map(|e| ShareMod { key: entry_key(e, &c), name: label(e, &c), version: installed(&c, &e.id).and_then(|m| version_of(m, &v)).unwrap_or_default(), unshareable: unshareable(e, &c), needed_by: vec![] }).collect())
    }

    /// Gets the Workshop items that are not installed; Steam updates the others by itself. The
    /// game's own content cannot be had this way: a missing expansion is only reported.
    fn fetch(&self, cx: &Cx<AppState>, _profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<()> {
        let c = catalog(cx);
        let mut wanted = Vec::new();
        for m in job.installs.iter().filter(|m| by_key(&c, &m.key()).is_none()) {
            match m.kind() {
                Kind::Official => out.problems.push(format!("{} is not installed. Its content is left out of the profile.", m.label())),
                _ => wanted.push((m.id.clone(), m.label().to_string())),
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let failed = workshop_jobs::get(&workshop_jobs::Fetch { app_id: APP_ID, steamcmd: cx.steamcmd(), complete: &super::mods::has_about }, &wanted, progress);
        for (id, why) in failed {
            out.fail(format!("{WORKSHOP}:{id}"), why);
        }
        commands::rescan_with(cx.st, steamcmd_content(cx).as_deref());
        Ok(())
    }

    /// Removing a mod only takes it off the list: every profile shares the installed mods.
    fn commit(&self, cx: &Cx<AppState>, profile: &str, work: Commit<()>, out: &mut Outcome, _progress: ProgressFn) -> Res<()> {
        let st = cx.st;
        let mut p = profiles::load(&st.data_dir, profile)?;
        let c = catalog(cx);
        p.mods = new_list(&p, &c, &work, out);
        profiles::enrich(&mut p.mods, &c);
        profiles::save(&st.data_dir, &mut p)?;
        let settings = st.lock().settings.clone();
        if settings.apply_on_save && settings.active_profile.as_deref() == Some(profile) {
            commands::apply(st, &p)?;
        }
        Ok(())
    }

    fn in_use(&self, cx: &Cx<AppState>, profile: &str) -> Option<String> {
        (cx.st.lock().settings.active_profile.as_deref() == Some(profile) && game::running()).then(|| "RimWorld".into())
    }

    /// An isolated profile, with the player's own game preferences and key bindings.
    fn create_profile(&self, cx: &Cx<AppState>, name: &str, _env: &BTreeMap<String, String>) -> Res<String> {
        catalog(cx);
        let p = profiles::create(&cx.st.data_dir, name, Vec::new(), true)?;
        if let Some(from) = cx.st.lock().env.config_dir().map(|d| d.join("Config")) {
            let to = profiles::save_data_dir(&cx.st.data_dir, &p.header.id).join("Config");
            for file in OWN_SETTINGS.iter().map(|f| from.join(f)).filter(|f| f.is_file()) {
                std::fs::copy(&file, to.join(file.file_name().unwrap_or_default())).map_err(|e| format!("Could not copy {}: {e}", file.display()))?;
            }
        }
        Ok(p.header.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::mods::ModRef;
    use crate::games::rimworld::sorter::tests::{dep, m};

    fn official(id: &str) -> ModRow {
        ModRow { installed_by: InstalledBy::Game, ..m(id, id) }
    }

    fn workshop(id: &str, ws: &str) -> ModRow {
        ModRow { fetch: Some(ModRef::workshop(ws)), updated: Some(100), ..m(id, id) }
    }

    fn entry(id: &str) -> ProfileEntry {
        ProfileEntry { id: id.into(), ..Default::default() }
    }

    fn catalog() -> Catalog {
        let broken = ModRow { problem: Some("twice".into()), ..workshop("broken", "9") };
        let harmony = ModRow { dependencies: vec![dep("ludeon.rimworld")], ..workshop("brrainz.harmony", "2009463077") };
        let ui = ModRow { dependencies: vec![dep("brrainz.harmony")], ..workshop("ui.mod", "3") };
        Catalog::new(vec![official("ludeon.rimworld"), official("ludeon.rimworld.royalty"), harmony, ui, ModRow { installed_by: InstalledBy::User, ..m("my.local", "Mine") }, broken, workshop("off.member", "4")])
    }

    #[test]
    fn a_code_carries_the_load_order_and_the_chosen_settings() {
        use crate::modpack::code::Shared;
        use crate::modpack::share;
        let root = std::env::temp_dir().join(format!("strata-rimworld-code-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let st = AppState::with_mods(root.clone(), catalog());
        let cx = Cx { app: None, st: &st };
        let author = profiles::create(&st.data_dir, "Main", ["ludeon.rimworld", "ui.mod", "my.local", "brrainz.harmony"].map(entry).to_vec(), true).unwrap().header.id;
        let config = |id: &str| profiles::save_data_dir(&st.data_dir, id).join("Config");
        for file in ["Mod_3_UiMod.xml", "Mod_4_Off.xml", "Mod_Mine_Settings.xml", "Prefs.xml"] {
            std::fs::write(config(&author).join(file), format!("<{file}/>")).unwrap();
        }
        let options = share::options(&RimWorld, &cx, &author).unwrap();
        assert_eq!(options.files.iter().map(|f| (f.path.as_str(), f.leftover, f.on)).collect::<Vec<_>>(), [("Config/Mod_3_UiMod.xml", false, false), ("Config/Mod_4_Off.xml", true, false), ("Config/Mod_Mine_Settings.xml", false, false)]);
        let mut req = options.defaults(&author);
        req.files.push("Config/Mod_3_UiMod.xml".into());
        let shared = Shared::from_code(&share::share(&RimWorld, &cx, &req).unwrap().to_code().unwrap()).unwrap();
        let seen = share::preview(&RimWorld, &cx, &shared).unwrap();
        assert_eq!((seen.name.as_str(), seen.environment.as_str(), seen.mods[0].source.as_str(), seen.mods[1].source.as_str()), ("Main 2", "RimWorld 1.6.4518", "RimWorld", "Steam Workshop"));
        let (id, out) = share::import(&RimWorld, &cx, &shared, &seen.name, &|_, _, _, _| {}).unwrap();
        assert!(out.problems.is_empty(), "{:?}", out.problems);
        let p = profiles::load(&st.data_dir, &id).unwrap();
        assert_eq!(p.mods.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["ludeon.rimworld", "ui.mod", "brrainz.harmony"]);
        assert!(p.isolated && config(&id).join("Mod_3_UiMod.xml").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_list_is_what_a_modpack_names() {
        let c = catalog();
        let p = Profile { mods: ["ludeon.rimworld", "brrainz.harmony", "my.local", "steam:77", "broken", "ui.mod"].map(entry).to_vec(), ..Default::default() };
        let snap = snapshot_mods(&p, &c, "1.6");
        let names: Vec<(String, &str)> = snap.mods.iter().map(|m| (m.key(), m.version.as_str())).collect();
        assert_eq!(names, [("official:ludeon.rimworld".to_string(), "1.6"), ("workshop:2009463077".into(), "100"), ("workshop:3".into(), "100")]);
        assert_eq!(snap.unshareable.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["local:my.local", "workshop:77", "workshop:9"]);

        let members = HashSet::from(["workshop:4".to_string(), "official:ludeon.rimworld.royalty".to_string()]);
        let local: Vec<(String, bool, bool)> = local_mods(&p, &c, &members, "1.6").into_iter().map(|m| (m.key, m.enabled, m.from_source)).collect();
        assert_eq!(
            local,
            [
                ("official:ludeon.rimworld".into(), true, true),
                ("workshop:2009463077".into(), true, true),
                ("local:my.local".into(), true, false),
                ("workshop:3".into(), true, true),
                ("official:ludeon.rimworld.royalty".into(), false, true),
                ("workshop:4".into(), false, true),
            ]
        );
        let n = needs(&c);
        assert_eq!(n["workshop:3"], ["workshop:2009463077"]);
        assert_eq!(n["workshop:2009463077"], ["official:ludeon.rimworld"]);
    }

    #[test]
    fn a_new_list_keeps_the_game_first_and_the_subscribers_mods_in_place() {
        let c = catalog();
        let p = Profile { mods: ["ludeon.rimworld", "my.local", "ui.mod", "brrainz.harmony"].map(entry).to_vec(), ..Default::default() };
        let remote: Vec<String> = ["official:ludeon.rimworld", "official:ludeon.rimworld.royalty", "official:ludeon.rimworld.biotech", "workshop:2009463077", "workshop:4", "workshop:3", "workshop:55"].map(String::from).to_vec();
        let toggles: Vec<(String, bool)> = ["official:ludeon.rimworld.royalty", "official:ludeon.rimworld.biotech", "workshop:4", "workshop:55"].map(|k| (k.to_string(), true)).to_vec();
        let mut out = Outcome::default();
        let list = new_list(&p, &c, &Commit { removals: vec![], fetched: (), toggles, order: Some((remote, true)) }, &mut out);
        assert_eq!(list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["ludeon.rimworld", "ludeon.rimworld.royalty", "my.local", "brrainz.harmony", "off.member", "ui.mod"]);
        assert_eq!(out.failed, HashSet::from(["workshop:55".to_string()]), "a missing expansion is reported when fetched, not failed");
    }

    #[test]
    fn only_mod_settings_travel() {
        let g = RimWorld;
        assert!(g.config_rule("Config/Mod_2009463077_HarmonyMod.xml"));
        assert!(g.config_rule("Config/Mod_Caravan Item Selection Enhanced_Settings_CaravanUI.xml"));
        for path in ["Config/ModsConfig.xml", "Config/Prefs.xml", "Config/KeyPrefs.xml", "Config/sub/Mod_1_X.xml", "Saves/Mod_1_X.xml"] {
            assert!(!g.config_rule(path), "{path}");
        }
    }
}
