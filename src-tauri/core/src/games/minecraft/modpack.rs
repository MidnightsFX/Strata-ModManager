//! Minecraft modpacks: Modrinth and CurseForge files at exact versions, the settings files in
//! `config/`, and the Minecraft version and loader they are made for.

use super::commands::{files, guard, load, remember, target, MinecraftState, Profile};
use super::game::{Loader, Setup};
use super::install::{self, Part, Planned};
use super::scan::{path_of, provider, Found, Installed, Slot};
use super::Minecraft;
use crate::common::mods::ProgressFn;
use crate::common::profiles;
use crate::context::Core;
use crate::formats::ini::Dialect;
use crate::modpack::engine::{Commit, Cx, Job, Outcome, PackGame, SnapshotMods};
use crate::modpack::{Kind, LocalMod, PackMod, ShareMod};
use crate::sources::curseforge::CURSEFORGE;
use crate::sources::modrinth::MODRINTH;
use crate::sources::resolve::Request;
use crate::util::Res;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use crate::common::ops::OpsGuard;

const COMMUNITY: &str = "minecraft";
const HAND_ADDED: &str = "It was added by hand, so others could not download it.";

/// What a modpack names an installed file by; None for files from elsewhere.
pub fn record_key(r: &Installed) -> Option<String> {
    (matches!(r.fetch.source.as_str(), MODRINTH | CURSEFORGE) && r.fetch.version.is_some()).then(|| format!("{}:{}", r.fetch.source, r.fetch.id))
}

fn record_of<'a>(records: &'a [Installed], f: &Found) -> Option<&'a Installed> {
    records.iter().find(|r| r.file == f.file)
}

fn key_of(records: &[Installed], f: &Found) -> String {
    record_of(records, f).and_then(record_key).unwrap_or_else(|| f.key.clone())
}

fn label(f: &Found, r: Option<&Installed>) -> String {
    Some(f.info.name.clone()).filter(|n| !n.is_empty()).or_else(|| r.map(|r| r.name.clone())).unwrap_or_else(|| f.file.rsplit('/').next().unwrap_or_default().to_string())
}

pub fn local_mods(found: &[Found], records: &[Installed]) -> Vec<LocalMod> {
    found
        .iter()
        .map(|f| {
            let r = record_of(records, f);
            let name = label(f, r);
            match r.and_then(|r| Some((r, record_key(r)?))) {
                Some((r, key)) => LocalMod { key, label: name.clone(), name, version: r.version.clone(), file: r.fetch.version.clone(), enabled: f.enabled, from_source: true },
                None => LocalMod { key: f.key.clone(), label: name.clone(), name, version: f.info.version.clone(), file: None, enabled: f.enabled, from_source: false },
            }
        })
        .collect()
}

/// Each file's direct dependencies, by the mod ids its jar names.
fn needs(found: &[Found], records: &[Installed]) -> HashMap<String, Vec<String>> {
    found.iter().map(|f| (key_of(records, f), f.info.depends.iter().filter_map(|id| provider(found, id)).map(|p| key_of(records, p)).collect())).collect()
}

pub fn snapshot_mods(found: &[Found], records: &[Installed]) -> SnapshotMods {
    let mut out = SnapshotMods::default();
    for f in found {
        let r = record_of(records, f);
        let Some((r, _)) = r.and_then(|r| Some((r, record_key(r)?))) else {
            out.unshareable.push((f.key.clone(), label(f, r)));
            continue;
        };
        let url = r.page.clone().filter(|p| r.fetch.source == CURSEFORGE && p.starts_with("https://www.curseforge.com/"));
        out.mods.push(PackMod {
            source: r.fetch.source.clone(),
            id: r.fetch.id.clone(),
            version: r.version.clone(),
            enabled: f.enabled,
            file: r.fetch.version.clone(),
            name: Some(r.name.clone()),
            slot: (f.slot != Slot::Mods).then(|| f.slot.dir().to_string()),
            url,
            folder: None,
        });
    }
    out
}

/// What a profile's setup is, as a modpack's environment.
pub fn environment_of(s: &Setup) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if !s.version.is_empty() {
        env.insert("minecraft".into(), s.version.clone());
    }
    if s.loader != Loader::Vanilla {
        let name = serde_json::to_value(s.loader).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        env.insert("loader".into(), name);
        if let Some(v) = &s.loader_version {
            env.insert("loader_version".into(), v.clone());
        }
    }
    env
}

pub fn setup_of(env: &BTreeMap<String, String>) -> Res<Setup> {
    let loader = match env.get("loader") {
        None => Loader::Vanilla,
        Some(l) => serde_json::from_value(serde_json::Value::String(l.clone())).map_err(|_| format!("The modpack needs the mod loader {l}, which Strata does not know."))?,
    };
    let version = env.get("minecraft").cloned().unwrap_or_default();
    Ok(Setup { version, loader, loader_version: env.get("loader_version").filter(|_| loader != Loader::Vanilla).cloned() })
}

/// The files a revision installs, downloaded.
pub struct Fetched {
    /// (key, file, download)
    parts: Vec<(String, Planned, Part)>,
}

impl PackGame for Minecraft {
    type State = MinecraftState;
    type Fetched = Fetched;

    fn state<'a>(&self, app: &'a Core) -> &'a MinecraftState {
        app.state::<MinecraftState>()
    }

    fn community(&self) -> &'static str {
        COMMUNITY
    }

    fn title(&self) -> &'static str {
        "Minecraft"
    }

    fn data_dir<'a>(&self, st: &'a MinecraftState) -> &'a Path {
        &st.data_dir
    }

    fn lock<'a>(&self, st: &'a MinecraftState) -> OpsGuard<'a> {
        st.lock_ops()
    }

    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Modrinth, Kind::CurseForge]
    }

    fn config_root(&self) -> &'static str {
        "config/"
    }

    fn files_dir(&self, cx: &Cx<MinecraftState>, profile: &str) -> Res<PathBuf> {
        cx.st.dir(profile)
    }

    /// Forge's own `.cfg` files look like BepInEx's but are not, so only `.ini` files merge
    /// setting by setting.
    fn dialect(&self, path: &str) -> Option<Dialect> {
        Dialect::of(path).filter(|d| *d == Dialect::Ini)
    }

    fn environment(&self, cx: &Cx<MinecraftState>, profile: &str) -> Res<BTreeMap<String, String>> {
        Ok(environment_of(&load(cx.st, profile)?.setup))
    }

    fn describe_environment(&self, env: &BTreeMap<String, String>) -> String {
        let Ok(s) = setup_of(env) else { return env.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ") };
        let game = if s.version.is_empty() { "Minecraft".to_string() } else { format!("Minecraft {}", s.version) };
        match (s.loader, &s.loader_version) {
            (Loader::Vanilla, _) => format!("{game} with no mod loader"),
            (l, Some(v)) => format!("{game} · {} {v}", l.name()),
            (l, None) => format!("{game} · {}", l.name()),
        }
    }

    fn adopts_environment(&self) -> bool {
        true
    }

    fn adopt_environment(&self, cx: &Cx<MinecraftState>, profile: &str, env: &BTreeMap<String, String>) -> Res<()> {
        let setup = setup_of(env)?;
        let _ops = cx.st.lock_ops();
        let mut p = load(cx.st, profile)?;
        p.setup = setup;
        profiles::save(&cx.st.data_dir, &mut p)?;
        guard(&cx.st.latest).remove(profile);
        Ok(())
    }

    fn local_mods(&self, cx: &Cx<MinecraftState>, profile: &str, _members: &HashSet<String>) -> Res<Vec<LocalMod>> {
        Ok(local_mods(&files(cx.st, profile)?, &load(cx.st, profile)?.mods))
    }

    fn needs(&self, cx: &Cx<MinecraftState>, profile: &str, _remote: &crate::modpack::Definition) -> HashMap<String, Vec<String>> {
        match (files(cx.st, profile), load(cx.st, profile)) {
            (Ok(found), Ok(p)) => needs(&found, &p.mods),
            _ => HashMap::new(),
        }
    }

    fn snapshot_mods(&self, cx: &Cx<MinecraftState>, profile: &str) -> Res<SnapshotMods> {
        Ok(snapshot_mods(&files(cx.st, profile)?, &load(cx.st, profile)?.mods))
    }

    fn share_mods(&self, cx: &Cx<MinecraftState>, profile: &str) -> Res<Vec<ShareMod>> {
        let p = load(cx.st, profile)?;
        Ok(local_mods(&files(cx.st, profile)?, &p.mods).into_iter().map(|m| ShareMod { key: m.key, name: m.label, version: m.version, unshareable: (!m.from_source).then_some(HAND_ADDED), needed_by: vec![] }).collect())
    }

    fn fetch(&self, cx: &Cx<MinecraftState>, profile: &str, job: &Job, out: &mut Outcome, progress: ProgressFn) -> Res<Fetched> {
        let st = cx.st;
        let p = load(st, profile)?;
        let dir = st.dir(profile)?;
        let found = files(st, profile)?;
        let records: Vec<Installed> = p.mods.iter().filter(|r| !record_key(r).is_some_and(|k| job.removals.contains(&k))).cloned().collect();
        let requests: Vec<Request> = job.installs.iter().map(|m| Request { source: m.source.clone(), full_name: m.id.clone(), version: m.file.clone() }).collect();
        let (plan, files, failed) = install::plan_each(&target(st, &p.setup, &found), &records, &requests)?;
        let named: HashMap<String, &PackMod> = job.installs.iter().map(|m| (m.key(), m)).collect();
        for (req, e) in failed {
            let key = format!("{}:{}", req.source, req.full_name);
            let name = named.get(&key).map_or(req.full_name.clone(), |m| m.label().to_string());
            out.fail(key, format!("{name}: {e}"));
        }
        out.problems.extend(plan.missing.iter().map(|m| format!("A mod it needs could not be found: {m}")));
        for pending in &plan.pending {
            out.failed.insert(format!("{}:{}", pending.mod_ref.source, pending.mod_ref.id));
        }
        out.pending.extend(plan.pending);
        let mut parts = Vec::new();
        for it in &plan.items {
            let Some(planned) = files.iter().find(|(u, _)| u == &it.url).map(|(_, p)| p.clone()) else { continue };
            let key = format!("{}:{}", planned.record.fetch.source, planned.record.fetch.id);
            match install::download(&dir, &planned, &it.url, progress) {
                Ok(part) => parts.push((key, planned, part)),
                Err(e) => out.fail(key, format!("{}: {e}", planned.record.name)),
            }
        }
        remember(st, files);
        Ok(Fetched { parts })
    }

    fn commit(&self, cx: &Cx<MinecraftState>, profile: &str, work: Commit<Fetched>, out: &mut Outcome, progress: ProgressFn) -> Res<()> {
        let st = cx.st;
        let dir = st.dir(profile)?;
        let mut p: Profile = load(st, profile)?;
        let found = files(st, profile)?;
        for key in work.removals {
            let Some(r) = p.mods.iter().find(|r| record_key(r).as_ref() == Some(&key)).cloned() else { continue };
            let gone = found.iter().filter(|f| f.file == r.file).try_for_each(|f| crate::files::move_to_trash(&f.path, &dir.join(".trash")).map(|_| ()));
            match gone {
                Ok(()) => p.mods.retain(|x| x.file != r.file),
                Err(e) => out.fail(key, format!("{}: {e}. Close Minecraft first if it is running.", r.name)),
            }
        }
        profiles::save(&st.data_dir, &mut p)?;
        for (key, planned, part) in work.fetched.parts {
            if let Err(e) = install::install_part(&dir, &mut p.mods, &planned, part, progress) {
                out.fail(key, format!("{}: {e}", planned.record.name));
            }
        }
        profiles::save(&st.data_dir, &mut p)?;
        for (key, on) in work.toggles {
            if out.failed.contains(&key) {
                continue;
            }
            let Some(r) = p.mods.iter().find(|r| record_key(r).as_ref() == Some(&key)) else { continue };
            let from = path_of(&dir, &r.file, !on);
            if from.is_file() {
                if let Err(e) = std::fs::rename(&from, path_of(&dir, &r.file, on)) {
                    out.fail(key, format!("{}: could not turn it {}: {e}. Close Minecraft first if it is running.", r.name, if on { "on" } else { "off" }));
                }
            }
        }
        guard(&st.latest).remove(profile);
        Ok(())
    }

    /// Minecraft keeps no list of a profile's mods: the files are the list, so a running game
    /// shows up as files that cannot be changed, each reported on its own.
    fn in_use(&self, _cx: &Cx<MinecraftState>, _profile: &str) -> Option<String> {
        None
    }

    fn create_profile(&self, cx: &Cx<MinecraftState>, name: &str, env: &BTreeMap<String, String>) -> Res<String> {
        let setup = setup_of(env)?;
        let p: Profile = profiles::create(&cx.st.data_dir, name, |p: &mut Profile, _| {
            p.setup = setup;
            Ok(())
        })?;
        Ok(p.header.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::mods::ModRef;
    use super::super::jar::Info;

    fn found(file: &str, id: &str, enabled: bool, depends: &[&str]) -> Found {
        let info = Info { id: id.into(), name: id.into(), version: "1".into(), depends: depends.iter().map(|d| d.to_string()).collect(), ..Default::default() };
        let slot = Slot::ALL.into_iter().find(|s| file.starts_with(s.dir())).unwrap();
        Found { slot, file: file.into(), path: PathBuf::from(file), enabled, size: 1, key: if id.is_empty() { file.into() } else { id.into() }, info }
    }

    fn record(file: &str, source: &str, id: &str, version: &str) -> Installed {
        Installed { file: file.into(), fetch: ModRef::new(source, id, Some(format!("{version}-file"))), name: id.into(), version: version.into(), page: Some(format!("https://www.curseforge.com/minecraft/mc-mods/{id}")), ..Default::default() }
    }

    #[test]
    fn installed_files_become_entries_and_hand_added_ones_stay_out() {
        let found = [found("mods/api.jar", "fabric-api", true, &[]), found("mods/sodium.jar", "sodium", false, &["fabric-api"]), found("mods/mine.jar", "mine", true, &[]), found("shaderpacks/bsl.zip", "", true, &[])];
        let records = [record("mods/api.jar", MODRINTH, "P7dR8mSH", "0.100"), record("mods/sodium.jar", CURSEFORGE, "394468", "0.6"), record("shaderpacks/bsl.zip", MODRINTH, "Q1vvjJYV", "8.2")];
        let snap = snapshot_mods(&found, &records);
        let entries: Vec<(String, bool, Option<&str>, Option<&str>)> = snap.mods.iter().map(|m| (m.key(), m.enabled, m.slot.as_deref(), m.url.as_deref())).collect();
        assert_eq!(
            entries,
            [
                ("modrinth:P7dR8mSH".to_string(), true, None, None),
                ("curseforge:394468".to_string(), false, None, Some("https://www.curseforge.com/minecraft/mc-mods/394468")),
                ("modrinth:Q1vvjJYV".to_string(), true, Some("shaderpacks"), None),
            ]
        );
        assert_eq!(snap.mods[0].file.as_deref(), Some("0.100-file"));
        assert_eq!(snap.unshareable, [("mine".to_string(), "mine".to_string())]);

        let local = local_mods(&found, &records);
        assert_eq!(local.iter().map(|m| (m.key.as_str(), m.from_source)).collect::<Vec<_>>(), [("modrinth:P7dR8mSH", true), ("curseforge:394468", true), ("mine", false), ("modrinth:Q1vvjJYV", true)]);
        assert_eq!(needs(&found, &records)["curseforge:394468"], ["modrinth:P7dR8mSH"]);
    }

    #[test]
    fn the_setup_travels_as_the_environment() {
        let neo = Setup { version: "1.21.1".into(), loader: Loader::NeoForge, loader_version: Some("21.1.268".into()) };
        let env = environment_of(&neo);
        assert_eq!(env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(), ["loader=neoforge", "loader_version=21.1.268", "minecraft=1.21.1"]);
        assert_eq!(setup_of(&env).unwrap(), neo);
        assert_eq!(Minecraft.describe_environment(&env), "Minecraft 1.21.1 · NeoForge 21.1.268");

        let vanilla = Setup { version: "1.21.4".into(), loader: Loader::Vanilla, loader_version: Some("ignored".into()) };
        let env = environment_of(&vanilla);
        assert_eq!(env.len(), 1);
        assert_eq!(setup_of(&env).unwrap(), Setup { loader_version: None, ..vanilla });
        assert!(setup_of(&BTreeMap::from([("loader".to_string(), "rift".to_string())])).unwrap_err().contains("rift"));
    }

    /// A profile following a Mod Host modpack whose revision 2 is already on disk, so nothing
    /// goes to the network. Both sources are off, so any download fails at once.
    fn following(dir: &Path) -> (MinecraftState, String, crate::modpack::engine::Remote) {
        use crate::modpack::{engine, sha256_hex, store_blob, ConfigRef, Definition, Origin, PackLink};
        use crate::sources::modhost::PackRef;
        let _ = std::fs::remove_dir_all(dir);
        let data = dir.join("minecraft");
        crate::util::write_json(&data.join("settings.json"), &serde_json::json!({"disabledSources": [MODRINTH, CURSEFORGE]})).unwrap();
        let st = MinecraftState::new(data.clone());
        let old = Setup { version: "1.20.1".into(), loader: Loader::Fabric, loader_version: None };
        let entry = |id: &str, version: &str, enabled: bool| PackMod { source: MODRINTH.into(), id: id.into(), version: version.into(), enabled, file: Some(format!("{id}{version}")), name: Some(id.into()), ..Default::default() };
        let mut p: Profile = profiles::create(&data, "P", |p: &mut Profile, folder| {
            p.setup = old.clone();
            p.mods = vec![Installed { file: "mods/a.jar".into(), fetch: crate::common::mods::ModRef::new(MODRINTH, "AAA", Some("AAA1".into())), name: "AAA".into(), version: "1".into(), ..Default::default() }];
            std::fs::create_dir_all(folder.join("mods")).unwrap();
            std::fs::write(folder.join("mods/a.jar"), b"jar").map_err(|e| e.to_string())
        })
        .unwrap();
        let r = PackRef { server: "http://127.0.0.1:9".into(), community: COMMUNITY.into(), owner: "Me".into(), name: "Pack".into() };
        let base = Definition { community: COMMUNITY.into(), environment: environment_of(&old), mods: vec![entry("AAA", "1", true)], ..Default::default() };
        let ini = b"[x]\nspeed=2\n";
        store_blob(&data, &sha256_hex(ini), ini).unwrap();
        let new = Setup { version: "1.21.1".into(), ..old };
        let remote = Definition {
            environment: environment_of(&new),
            mods: vec![entry("AAA", "2", true), entry("BBB", "1", true)],
            config: vec![ConfigRef { path: "config/x.ini".into(), sha256: sha256_hex(ini), size: ini.len() as u64 }],
            ..base.clone()
        };
        let id = sha256_hex(format!("{}|{}|{}|{}", r.server, r.community, "me", "pack").as_bytes());
        crate::util::write_json(&data.join("modpacks/revisions").join(format!("{}-2.json", &id[..16])), &remote).unwrap();
        p.header.modpack = Some(PackLink { origin: Origin::Modhost(r.clone()), author: false, applied: "1".into(), base, auto: false, mirror: false, exclude_mods: vec![], exclude_files: vec![], exclude_settings: vec![] });
        profiles::save(&data, &mut p).unwrap();
        let remote = engine::fetch_remote(&Minecraft, &Cx { app: None, st: &st }, &Origin::Modhost(r), "2").unwrap();
        (st, p.header.id, remote)
    }

    #[test]
    fn a_code_carries_the_version_and_keeps_what_could_not_be_downloaded_on_offer() {
        use crate::modpack::code::Shared;
        use crate::modpack::{engine, share};
        let dir = std::env::temp_dir().join(format!("strata-mc-code-{}", std::process::id()));
        let (st, id, _) = following(&dir);
        let cx = Cx { app: None, st: &st };
        let config = |id: &str| st.dir(id).unwrap().join("config/x.ini");
        std::fs::create_dir_all(config(&id).parent().unwrap()).unwrap();
        std::fs::write(config(&id), "[x]\nspeed=3\n").unwrap();
        let options = share::options(&Minecraft, &cx, &id).unwrap();
        assert_eq!(options.files.iter().map(|f| (f.path.as_str(), f.settings, f.on)).collect::<Vec<_>>(), [("config/x.ini", None, false)]);
        let mut req = options.defaults(&id);
        req.files.push("config/x.ini".into());
        let shared = Shared::from_code(&share::share(&Minecraft, &cx, &req).unwrap().to_code().unwrap()).unwrap();
        let seen = share::preview(&Minecraft, &cx, &shared).unwrap();
        assert_eq!((seen.name.as_str(), seen.environment.as_str(), seen.mods[0].source.as_str()), ("P 2", "Minecraft 1.20.1 · Fabric", "Modrinth"));

        let (copy, out) = share::import(&Minecraft, &cx, &shared, &seen.name, &|_, _, _, _| {}).unwrap();
        assert_eq!(out.failed, HashSet::from(["modrinth:AAA".to_string()]), "{:?}", out.problems);
        let p = load(&st, &copy).unwrap();
        assert_eq!((p.setup.version.as_str(), p.setup.loader), ("1.20.1", Loader::Fabric));
        assert_eq!(std::fs::read_to_string(config(&copy)).unwrap(), "[x]\nspeed=3\n");
        let s = engine::status(&Minecraft, &cx, &copy, &p.header.modpack.unwrap());
        assert_eq!((s.error, s.plan.files.len(), s.plan.mods.iter().map(|m| m.key.as_str()).collect::<Vec<_>>()), (None, 0, vec!["modrinth:AAA"]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn declining_the_new_minecraft_version_holds_the_revisions_installs() {
        use crate::modpack::{engine, ENVIRONMENT};
        let dir = std::env::temp_dir().join(format!("strata-mc-pack-{}", std::process::id()));
        let (st, id, remote) = following(&dir);
        let cx = Cx { app: None, st: &st };
        let link = load(&st, &id).unwrap().header.modpack.unwrap();
        let plan = engine::plan_for(&Minecraft, &cx, &id, &link, &remote.definition).unwrap();
        let env = plan.environment.as_ref().unwrap();
        assert_eq!((env.from.as_str(), env.to.as_str(), env.choice), ("Minecraft 1.20.1 · Fabric", "Minecraft 1.21.1 · Fabric", true));

        let mut choices = plan.defaults();
        choices.insert(ENVIRONMENT.into(), false);
        let out = engine::apply(&Minecraft, &cx, &id, &remote, Some(&choices), &|_, _, _, _| {}).unwrap();
        assert_eq!(out.failed, HashSet::from(["modrinth:AAA".to_string(), "modrinth:BBB".to_string()]));
        let p = load(&st, &id).unwrap();
        assert_eq!(p.setup.version, "1.20.1");
        assert_eq!(std::fs::read_to_string(st.dir(&id).unwrap().join("config/x.ini")).unwrap(), "[x]\nspeed=2\n");
        let link = p.header.modpack.unwrap();
        assert_eq!((link.applied.as_str(), link.base.mods.iter().map(|m| m.key()).collect::<Vec<_>>()), ("2", vec!["modrinth:AAA".to_string()]));
        assert_eq!(link.base.environment.get("minecraft").map(String::as_str), Some("1.20.1"));

        let again = engine::plan_for(&Minecraft, &cx, &id, &link, &remote.definition).unwrap();
        assert!(again.environment.is_some() && again.mods.len() == 2 && again.files.is_empty());
        let out = engine::apply(&Minecraft, &cx, &id, &remote, None, &|_, _, _, _| {}).unwrap();
        assert_eq!(load(&st, &id).unwrap().setup.version, "1.21.1");
        assert_eq!(out.failed.len(), 2, "{:?}", out.problems);
        assert!(out.problems.iter().all(|p| p.contains("turned off")), "{:?}", out.problems);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
