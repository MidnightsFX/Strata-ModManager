//! Profiles of every game: one folder each under `<game data>/profiles/<id>/`, described by its
//! `profile.json`. The folder's name is the profile's id.

use crate::modpack::{Origin, PackLink};
use crate::util::{now, read_json, write_json, Ctx, Res};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// What every game's `profile.json` holds. Each game's profile flattens it and adds its mod list
/// (always under `mods`) and its own options.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileHeader {
    pub id: String,
    pub name: String,
    pub notes: String,
    pub created: i64,
    pub modified: i64,
    pub last_launched: Option<i64>,
    /// The other mod manager's profile folder it was copied from.
    pub imported_from: Option<String>,
    /// The modpack the profile follows or publishes. A copy of the profile is not linked.
    pub modpack: Option<PackLink>,
    /// Goes up whenever one of `LISTS` changes, so a save based on an older copy can be refused.
    pub revision: u64,
}

/// The lists the window saves whole, rather than one change at a time.
const LISTS: [&str; 2] = ["mods", "plugins"];

/// Why a save based on an older copy of the profile was refused. The window reloads on it.
pub const STALE: &str = "This profile changed outside this window.";

/// Refuses a change to a list loaded at revision `loaded`, when the list changed since.
pub fn check_revision(h: &ProfileHeader, loaded: Option<u64>) -> Res<()> {
    match loaded {
        Some(r) if r != h.revision => Err(STALE.into()),
        _ => Ok(()),
    }
}

/// A game's `profile.json`.
pub trait ProfileFile: Serialize + DeserializeOwned + Default {
    fn header(&self) -> &ProfileHeader;
    fn header_mut(&mut self) -> &mut ProfileHeader;
}

/// Any game's profile, read without knowing the game: the header, and the rest kept as it was.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AnyProfile {
    #[serde(flatten)]
    pub header: ProfileHeader,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl ProfileFile for AnyProfile {
    fn header(&self) -> &ProfileHeader {
        &self.header
    }
    fn header_mut(&mut self) -> &mut ProfileHeader {
        &mut self.header
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileSummary {
    pub id: String,
    pub name: String,
    pub mod_count: usize,
    pub modified: i64,
    pub last_launched: Option<i64>,
    pub modpack: Option<Origin>,
    /// The profile is the one its modpack is published from.
    pub publishes: bool,
    /// The `profile.json` values the game shows on profile cards, such as RimWorld's `isolated`.
    pub extra: Map<String, Value>,
}

impl AnyProfile {
    pub fn summary(&self, fields: &[&str]) -> ProfileSummary {
        let h = &self.header;
        ProfileSummary {
            id: h.id.clone(),
            name: h.name.clone(),
            mod_count: self.rest.get("mods").and_then(Value::as_array).map_or(0, Vec::len),
            modified: h.modified,
            last_launched: h.last_launched,
            modpack: h.modpack.as_ref().map(|l| l.origin.clone()),
            publishes: h.modpack.as_ref().is_some_and(|l| l.author),
            extra: fields.iter().filter_map(|f| Some((f.to_string(), self.rest.get(*f)?.clone()))).collect(),
        }
    }
}

/// What the UI asks for when it makes a profile.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewProfile {
    pub name: String,
    /// The id of a profile to copy.
    #[serde(default)]
    #[ts(optional)]
    pub copy_of: Option<String>,
    /// The game's own choices, such as where a RimWorld profile keeps its saves.
    #[serde(default)]
    pub options: Value,
}

pub fn dir(data: &Path) -> PathBuf {
    data.join("profiles")
}

pub fn check_id(id: &str) -> Res<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("Invalid profile id {id:?}"));
    }
    Ok(())
}

pub fn path(data: &Path, id: &str) -> Res<PathBuf> {
    check_id(id)?;
    Ok(dir(data).join(id))
}

/// Every readable profile, by name.
pub fn list<P: ProfileFile>(data: &Path) -> Vec<P> {
    let mut out: Vec<P> = fs::read_dir(dir(data))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let mut p: P = read_json(&e.path().join("profile.json")).ok()?;
                    p.header_mut().id = e.file_name().to_string_lossy().into_owned();
                    Some(p)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| p.header().name.to_lowercase());
    out
}

pub fn summaries(data: &Path, fields: &[&str]) -> Vec<ProfileSummary> {
    list::<AnyProfile>(data).iter().map(|p| p.summary(fields)).collect()
}

pub fn load<P: ProfileFile>(data: &Path, id: &str) -> Res<P> {
    let mut p: P = read_json(&path(data, id)?.join("profile.json"))?;
    p.header_mut().id = id.to_string();
    Ok(p)
}

pub fn save<P: ProfileFile>(data: &Path, p: &mut P) -> Res<()> {
    let file = path(data, &p.header().id)?.join("profile.json");
    let lists = |v: &Map<String, Value>| LISTS.map(|k| v.get(k).cloned());
    if let Ok(before) = read_json::<AnyProfile>(&file) {
        let now = serde_json::to_value(&*p).ok().and_then(|v| v.as_object().map(lists));
        let changed = now.is_none_or(|n| n != lists(&before.rest));
        p.header_mut().revision = before.header.revision + changed as u64;
    }
    p.header_mut().modified = now();
    write_json(&file, p)
}

fn check_name(data: &Path, name: &str, except: Option<&str>) -> Res<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    if list::<AnyProfile>(data).iter().any(|p| p.header.name.eq_ignore_ascii_case(name) && Some(p.header.id.as_str()) != except) {
        return Err(format!("There is already a profile called \"{name}\"."));
    }
    Ok(name.to_string())
}

/// `name`, numbered if a profile has it already.
pub fn free_name(data: &Path, name: &str) -> String {
    let taken: Vec<String> = list::<AnyProfile>(data).into_iter().map(|p| p.header.name.to_lowercase()).collect();
    let name = name.trim();
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_string()).chain(numbered).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_default()
}

pub fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() {
        "profile".into()
    } else {
        s.chars().take(40).collect()
    }
}

/// A new profile with an id made from its name and an empty folder. `fill` sets the rest
/// (and may add to the folder) before it is saved.
pub fn create<P: ProfileFile>(data: &Path, name: &str, fill: impl FnOnce(&mut P, &Path) -> Res<()>) -> Res<P> {
    let name = check_name(data, name, None)?;
    let base = slug(&name);
    let mut id = base.clone();
    let mut n = 2;
    while dir(data).join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let folder = path(data, &id)?;
    fs::create_dir_all(&folder).ctx(|| "Could not create the profile folder".to_string())?;
    let mut p = P::default();
    *p.header_mut() = ProfileHeader { id, name, created: now(), ..Default::default() };
    fill(&mut p, &folder)?;
    save(data, &mut p)?;
    Ok(p)
}

pub fn rename(data: &Path, id: &str, name: &str) -> Res<()> {
    let mut p: AnyProfile = load(data, id)?;
    p.header.name = check_name(data, name, Some(id))?;
    save(data, &mut p)
}

/// Moves the profile's folder to `deleted-profiles` instead of erasing it, so a slip of the
/// mouse can be undone by hand.
pub fn delete(data: &Path, id: &str) -> Res<()> {
    let from = path(data, id)?;
    let trash = data.join("deleted-profiles");
    fs::create_dir_all(&trash).ctx(|| format!("Could not create {}", trash.display()))?;
    let stamp = now();
    let to = (0..).map(|n| trash.join(if n == 0 { format!("{id}-{stamp}") } else { format!("{id}-{stamp}-{n}") })).find(|p| !p.exists()).unwrap_or_default();
    fs::rename(&from, to).ctx(|| format!("Could not remove profile {id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, Serialize, Deserialize)]
    #[serde(default)]
    struct TestProfile {
        #[serde(flatten)]
        header: ProfileHeader,
        mods: Vec<String>,
        isolated: bool,
    }

    impl ProfileFile for TestProfile {
        fn header(&self) -> &ProfileHeader {
            &self.header
        }
        fn header_mut(&mut self) -> &mut ProfileHeader {
            &mut self.header
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("My Medieval Run!"), "my-medieval-run");
        assert_eq!(slug("  ***  "), "profile");
    }

    #[test]
    fn create_list_rename_delete() {
        let data = std::env::temp_dir().join(format!("strata-profile-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let a: TestProfile = create(&data, "Main Run", |p: &mut TestProfile, folder| {
            p.mods = vec!["a".into(), "b".into()];
            p.isolated = true;
            fs::write(folder.join("x.txt"), "x").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(a.header.id, "main-run");
        assert!(path(&data, "main-run").unwrap().join("x.txt").is_file());
        assert!(create::<TestProfile>(&data, "main run", |_, _| Ok(())).is_err());
        let b: TestProfile = create(&data, "Main Run 2", |_, _| Ok(())).unwrap();
        assert!(rename(&data, &b.header.id, " main RUN ").is_err());
        rename(&data, &b.header.id, "Second").unwrap();
        let all: Vec<TestProfile> = list(&data);
        assert_eq!(all.iter().map(|p| p.header.name.as_str()).collect::<Vec<_>>(), ["Main Run", "Second"]);
        // Renaming through `AnyProfile` keeps the fields only the game knows.
        rename(&data, "main-run", "First").unwrap();
        let first: TestProfile = load(&data, "main-run").unwrap();
        assert_eq!((first.header.name.as_str(), first.mods.len(), first.isolated), ("First", 2, true));
        let s = summaries(&data, &["isolated"]);
        assert_eq!((s[0].mod_count, s[0].extra.get("isolated")), (2, Some(&Value::Bool(true))));
        delete(&data, &b.header.id).unwrap();
        assert_eq!(list::<TestProfile>(&data).len(), 1);
        // The same profile made and deleted again within a second.
        for _ in 0..2 {
            let again: TestProfile = create(&data, "Again", |_, folder| fs::write(folder.join("x.txt"), "x").map_err(|e| e.to_string())).unwrap();
            delete(&data, &again.header.id).unwrap();
        }
        assert!(load::<TestProfile>(&data, "../etc").is_err());
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn the_revision_counts_changes_to_the_lists() {
        let data = std::env::temp_dir().join(format!("strata-profile-revision-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let mut p: TestProfile = create(&data, "Main", |p: &mut TestProfile, _| {
            p.mods = vec!["a".into()];
            Ok(())
        })
        .unwrap();
        assert_eq!(p.header.revision, 0);
        p.isolated = true;
        p.header.last_launched = Some(5);
        save(&data, &mut p).unwrap();
        assert_eq!(p.header.revision, 0, "only the lists count");
        let mut stale: TestProfile = load(&data, "main").unwrap();
        p.mods.push("b".into());
        save(&data, &mut p).unwrap();
        assert_eq!(load::<TestProfile>(&data, "main").unwrap().header.revision, 1);

        // A copy loaded before keeps its old revision, but the disk's is the one that counts.
        stale.mods = vec!["c".into()];
        save(&data, &mut stale).unwrap();
        let now: TestProfile = load(&data, "main").unwrap();
        assert_eq!(now.header.revision, 2);
        assert!(check_revision(&now.header, Some(1)).is_err_and(|e| e == STALE));
        assert!(check_revision(&now.header, Some(2)).is_ok() && check_revision(&now.header, None).is_ok());
        fs::remove_dir_all(&data).unwrap();
    }
}
