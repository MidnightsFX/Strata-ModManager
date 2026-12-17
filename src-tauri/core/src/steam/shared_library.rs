use super::client::{self, WorkerEvent};
use super::webapi::{self, WorkshopItem};
use super::{source::item_page, workshop_jobs};
use crate::common::mods::{emitter, InstallResult, Issue, ModRow, ModsOps, Scan, WORKSHOP};
use crate::common::ops::OpsGuard;
use crate::context::Core;
use crate::sources::resolve::{Plan, PlanItem, Reason, Request};
use crate::util::Res;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub trait SharedLibrary: Send + Sync {
    fn app_id(&self) -> u32;
    /// Held while the library or a profile's list changes.
    fn lock<'a>(&self, app: &'a Core) -> OpsGuard<'a>;
    /// The installed mods, found first if nothing has looked yet.
    fn mods(&self, app: &Core) -> Vec<ModRow>;
    fn rescan(&self, app: &Core);
    /// Whether a folder SteamCMD downloaded holds a whole mod.
    fn complete(&self, dir: &Path) -> bool;
    fn listed(&self, app: &Core, profile: &str) -> Res<Vec<String>>;
    /// Adds `add` at the end of the list and takes `drop` off it, then saves the profile and
    /// writes its list for the game when it is in use. Called with `lock` held.
    fn change_list(&self, app: &Core, profile: &str, add: &[String], drop: &[String]) -> Res<()>;
    fn issues(&self, app: &Core, keys: &[String]) -> Vec<Issue>;
}

/// The items each item requires, as far as Steam can say: through the Web API with the user's
/// key, else through the Steam client when it runs. Empty when neither can answer.
fn requirements(app: &Core, app_id: u32, ids: &[String]) -> HashMap<String, Vec<String>> {
    if ids.is_empty() {
        return HashMap::new();
    }
    if let Some(found) = webapi::load_key(app.root_dir()).and_then(|key| webapi::item_children(&key, ids).ok()) {
        return found;
    }
    if !workshop_jobs::steam_running() {
        return HashMap::new();
    }
    let events = client::run("children", app_id, ids, |_| {}).unwrap_or_default();
    events
        .into_iter()
        .filter_map(|e| match e {
            WorkerEvent::Children { id, children } => Some((id, children)),
            _ => None,
        })
        .collect()
}

/// Steam's update times of an item on disk and in the Workshop differ by a few seconds.
fn newer(remote: Option<i64>, local: Option<i64>) -> bool {
    remote.is_some_and(|t| local.is_none_or(|l| t > l + 60))
}

/// What `seeds` bring along, with what they require. An item is in the plan when it is not on
/// disk, Steam has a newer one, or the list lacks it; an `Update` only when Steam has a newer one.
fn resolve<L: SharedLibrary + ?Sized>(lib: &L, app: &Core, profile: &str, seeds: Vec<(String, Reason)>) -> Res<Plan> {
    let rows = lib.mods(app);
    let on_disk: HashMap<&str, &ModRow> = rows.iter().filter(|m| m.problem.is_none()).filter_map(|m| Some((m.workshop_id()?, m))).collect();
    let listed: HashSet<String> = lib.listed(app, profile)?.into_iter().collect();
    let mut plan = Plan::default();
    let mut seen = HashSet::new();
    let mut level: Vec<(String, Reason)> = seeds.into_iter().filter(|(id, _)| seen.insert(id.clone())).collect();
    while !level.is_empty() {
        let ids: Vec<String> = level.iter().map(|(id, _)| id.clone()).collect();
        let details: HashMap<String, WorkshopItem> = webapi::item_details(&ids)?.into_iter().map(|d| (d.id.clone(), d)).collect();
        let mut taken = Vec::new();
        for (id, reason) in level {
            let Some(d) = details.get(&id).filter(|d| d.found) else {
                plan.missing.push(format!("Workshop item {id}"));
                continue;
            };
            if d.app_id.is_some_and(|a| a != lib.app_id()) {
                plan.missing.push(format!("{} (a Workshop item for another game)", d.title));
                continue;
            }
            let have = on_disk.get(id.as_str());
            let local = have.and_then(|m| m.updated);
            let download = have.is_none() || newer(d.time_updated, local);
            let wanted = match reason {
                Reason::Update => have.is_some() && download,
                _ => download || !have.is_some_and(|m| listed.contains(&m.key)),
            };
            if !wanted {
                continue;
            }
            plan.items.push(PlanItem {
                full_name: id.clone(),
                name: Some(d.title.clone()),
                version: d.time_updated.map(|t| t.to_string()).unwrap_or_default(),
                source: WORKSHOP.into(),
                url: item_page(&id),
                size: if download { d.file_size.unwrap_or(0) } else { 0 },
                reason,
                replaces: local.map(|t| t.to_string()),
            });
            taken.push(id);
        }
        let needs = requirements(app, lib.app_id(), &taken);
        level = taken.iter().flat_map(|id| needs.get(id).cloned().unwrap_or_default()).filter(|c| seen.insert(c.clone())).map(|c| (c, Reason::Dependency)).collect();
    }
    Ok(plan)
}

impl<L: SharedLibrary> ModsOps for L {
    /// The listed mods in load order, then the rest of the library, off.
    fn scan(&self, app: &Core, profile: &str) -> Res<Scan> {
        let rows = self.mods(app);
        let listed = self.listed(app, profile)?;
        let issues = self.issues(app, &listed);
        let by_key: HashMap<&str, &ModRow> = rows.iter().map(|m| (m.key.as_str(), m)).collect();
        let mut mods: Vec<ModRow> = listed.iter().filter_map(|k| by_key.get(k.as_str())).map(|m| ModRow { enabled: true, ..(*m).clone() }).collect();
        let on: HashSet<&str> = listed.iter().map(String::as_str).collect();
        let mut rest: Vec<ModRow> = rows.iter().filter(|m| !on.contains(m.key.as_str())).map(|m| ModRow { enabled: false, ..m.clone() }).collect();
        rest.sort_by_key(|m| m.name.to_lowercase());
        mods.extend(rest);
        Ok(Scan { mods, loader: None, issues, hidden: Vec::new() })
    }

    fn set_enabled(&self, app: &Core, profile: &str, keys: &[String], enabled: bool) -> Res<Scan> {
        {
            let _ops = self.lock(app);
            match enabled {
                true => self.change_list(app, profile, keys, &[])?,
                false => self.change_list(app, profile, &[], keys)?,
            }
        }
        self.scan(app, profile)
    }

    /// Takes the mods off the list: the library is every profile's.
    fn remove(&self, app: &Core, profile: &str, keys: &[String]) -> Res<Scan> {
        self.set_enabled(app, profile, keys, false)
    }

    fn plan(&self, app: &Core, profile: &str, requests: &[Request]) -> Res<Plan> {
        let mut missing = Vec::new();
        let mut seeds = Vec::new();
        for r in requests {
            match r.source == WORKSHOP && !r.full_name.is_empty() && r.full_name.bytes().all(|b| b.is_ascii_digit()) {
                true => seeds.push((r.full_name.clone(), Reason::Requested)),
                false => missing.push(r.full_name.clone()),
            }
        }
        let mut plan = resolve(self, app, profile, seeds)?;
        missing.append(&mut plan.missing);
        plan.missing = missing;
        Ok(plan)
    }

    fn plan_updates(&self, app: &Core, profile: &str, keys: Option<&[String]>) -> Res<Plan> {
        let wanted: HashSet<String> = match keys {
            Some(k) => k.iter().cloned().collect(),
            None => self.listed(app, profile)?.into_iter().collect(),
        };
        let seeds = self.mods(app).iter().filter(|m| wanted.contains(&m.key)).filter_map(|m| Some((m.workshop_id()?.to_string(), Reason::Update))).collect();
        resolve(self, app, profile, seeds)
    }

    /// Gets what is not on disk or is older than Steam's, then lists everything that arrived,
    /// what it requires first.
    fn install(&self, app: &Core, profile: &str, items: &[PlanItem]) -> Res<InstallResult> {
        let mut errors = Vec::new();
        {
            let _ops = self.lock(app);
            let label = |i: &PlanItem| i.name.clone().unwrap_or_else(|| i.full_name.clone());
            let local: HashMap<String, Option<i64>> = self.mods(app).iter().filter(|m| m.problem.is_none()).filter_map(|m| Some((m.workshop_id()?.to_string(), m.updated))).collect();
            let get: Vec<(String, String)> = items
                .iter()
                .filter(|i| i.source == WORKSHOP)
                .filter(|i| local.get(&i.full_name).is_none_or(|l| newer(i.version.parse().ok(), *l)))
                .map(|i| (i.full_name.clone(), label(i)))
                .collect();
            let failed = match get.is_empty() {
                true => HashMap::new(),
                false => {
                    let steamcmd = Some(app.state::<crate::settings::Shared>().steamcmd_exe());
                    let failed = workshop_jobs::get(&workshop_jobs::Fetch { app_id: self.app_id(), steamcmd, complete: &|d| self.complete(d) }, &get, &emitter(app));
                    self.rescan(app);
                    failed
                }
            };
            let rows = self.mods(app);
            let mut add = Vec::new();
            for i in items.iter().rev() {
                if i.source != WORKSHOP {
                    errors.push(format!("{}: only Workshop items can be installed for this game", label(i)));
                } else if let Some(why) = failed.get(&i.full_name) {
                    errors.push(why.clone());
                } else {
                    match rows.iter().find(|m| m.workshop_id() == Some(i.full_name.as_str()) && m.problem.is_none()) {
                        Some(m) if !add.contains(&m.key) => add.push(m.key.clone()),
                        Some(_) => {}
                        None => errors.push(format!("{}: it was downloaded, but the game cannot load it", label(i))),
                    }
                }
            }
            errors.reverse();
            self.change_list(app, profile, &add, &[])?;
        }
        Ok(InstallResult { scan: self.scan(app, profile)?, errors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::game::Games;
    use crate::common::mods::ModRef;
    use crate::common::ops::Ops;
    use crate::common::trouble::tests::row;
    use crate::context::tests::Quiet;
    use std::sync::Mutex;

    struct Fake {
        rows: Vec<ModRow>,
        list: Mutex<Vec<String>>,
        ops: &'static Ops,
    }

    impl SharedLibrary for Fake {
        fn app_id(&self) -> u32 {
            294100
        }
        fn lock<'a>(&self, _app: &'a Core) -> OpsGuard<'a> {
            self.ops.lock()
        }
        fn mods(&self, _app: &Core) -> Vec<ModRow> {
            self.rows.clone()
        }
        fn rescan(&self, _app: &Core) {}
        fn complete(&self, _dir: &Path) -> bool {
            true
        }
        fn listed(&self, _app: &Core, _profile: &str) -> Res<Vec<String>> {
            Ok(self.list.lock().unwrap().clone())
        }
        fn change_list(&self, _app: &Core, _profile: &str, add: &[String], drop: &[String]) -> Res<()> {
            let mut list = self.list.lock().unwrap();
            list.retain(|k| !drop.contains(k));
            let new: Vec<String> = add.iter().filter(|k| !list.contains(k)).cloned().collect();
            list.extend(new);
            Ok(())
        }
        fn issues(&self, _app: &Core, _keys: &[String]) -> Vec<Issue> {
            Vec::new()
        }
    }

    fn workshop(key: &str, id: &str) -> ModRow {
        ModRow { fetch: Some(ModRef::workshop(id)), updated: Some(1000), ..row(key, key, &[], &[]) }
    }

    fn item(id: &str, version: &str, reason: Reason) -> PlanItem {
        PlanItem { full_name: id.into(), name: None, version: version.into(), source: WORKSHOP.into(), url: String::new(), size: 0, reason, replaces: Some("1000".into()) }
    }

    #[test]
    fn steam_times_a_minute_apart_are_the_same_version() {
        assert!(newer(Some(1000), None));
        assert!(!newer(Some(1030), Some(1000)));
        assert!(newer(Some(1100), Some(1000)));
        assert!(!newer(None, None));
    }

    #[test]
    fn a_profile_lists_part_of_the_library() {
        let root = std::env::temp_dir().join(format!("strata-shared-library-{}", std::process::id()));
        let app = Core::new(root.clone(), Games::new(Vec::new()), Quiet::default());
        let lib = Fake {
            rows: vec![workshop("zeta", "1"), workshop("alpha", "2"), workshop("harmony", "3"), row("local:x", "Local", &[], &[])],
            list: Mutex::new(vec!["harmony".into(), "zeta".into(), "gone".into()]),
            ops: Box::leak(Box::new(Ops::new(&root))),
        };
        let keys = |s: &Scan| s.mods.iter().map(|m| (m.key.clone(), m.enabled)).collect::<Vec<_>>();
        let on = |k: &str| (k.to_string(), true);
        let off = |k: &str| (k.to_string(), false);

        let s = lib.scan(&app, "p").unwrap();
        assert_eq!(keys(&s), [on("harmony"), on("zeta"), off("alpha"), off("local:x")], "listed in order, then the rest by name");

        let s = lib.set_enabled(&app, "p", &["local:x".into(), "zeta".into()], true).unwrap();
        assert_eq!(keys(&s), [on("harmony"), on("zeta"), on("local:x"), off("alpha")]);
        let s = lib.remove(&app, "p", &["zeta".into()]).unwrap();
        assert_eq!(keys(&s)[..2], [on("harmony"), on("local:x")]);
        assert_eq!(lib.rows.len(), 4, "removing leaves the library alone");

        // On disk and as new as Steam's: nothing to download, only to list, what it needs first.
        let done = lib.install(&app, "p", &[item("2", "1030", Reason::Requested), item("1", "1000", Reason::Dependency)]).unwrap();
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!(*lib.list.lock().unwrap(), ["harmony", "gone", "local:x", "zeta", "alpha"]);

        let other = PlanItem { source: "nexus".into(), ..item("9", "1", Reason::Requested) };
        let done = lib.install(&app, "p", &[other]).unwrap();
        assert_eq!(done.errors.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
