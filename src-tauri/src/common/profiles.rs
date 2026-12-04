//! Profiles of every game: one folder each under `<game data>/profiles/<id>/`, described by its
//! `profile.json`. The folder's name is the profile's id.

use crate::util::{now, read_json, write_json, Ctx, Res};
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// A game's `profile.json`.
pub trait ProfileFile: Serialize + DeserializeOwned + Default {
    fn id(&self) -> &str;
    fn set_id(&mut self, id: String);
    fn name(&self) -> &str;
    fn set_name(&mut self, name: String);
    fn set_created(&mut self, t: i64);
    fn set_modified(&mut self, t: i64);
}

/// Implements [`ProfileFile`] for a struct with `id`, `name`, `created` and `modified` fields.
macro_rules! profile_file {
    ($t:ty) => {
        impl $crate::common::profiles::ProfileFile for $t {
            fn id(&self) -> &str {
                &self.id
            }
            fn set_id(&mut self, id: String) {
                self.id = id;
            }
            fn name(&self) -> &str {
                &self.name
            }
            fn set_name(&mut self, name: String) {
                self.name = name;
            }
            fn set_created(&mut self, t: i64) {
                self.created = t;
            }
            fn set_modified(&mut self, t: i64) {
                self.modified = t;
            }
        }
    };
}
pub(crate) use profile_file;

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
                    p.set_id(e.file_name().to_string_lossy().into_owned());
                    Some(p)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| p.name().to_lowercase());
    out
}

pub fn load<P: ProfileFile>(data: &Path, id: &str) -> Res<P> {
    let mut p: P = read_json(&path(data, id)?.join("profile.json"))?;
    p.set_id(id.to_string());
    Ok(p)
}

pub fn save<P: ProfileFile>(data: &Path, p: &mut P) -> Res<()> {
    p.set_modified(now());
    write_json(&path(data, p.id())?.join("profile.json"), p)
}

fn check_name<P: ProfileFile>(data: &Path, name: &str, except: Option<&str>) -> Res<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    if list::<P>(data).iter().any(|p| p.name().eq_ignore_ascii_case(name) && Some(p.id()) != except) {
        return Err(format!("There is already a profile called \"{name}\"."));
    }
    Ok(name.to_string())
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
    let name = check_name::<P>(data, name, None)?;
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
    p.set_id(id);
    p.set_name(name);
    p.set_created(now());
    fill(&mut p, &folder)?;
    save(data, &mut p)?;
    Ok(p)
}

pub fn rename<P: ProfileFile>(data: &Path, id: &str, name: &str) -> Res<P> {
    let mut p: P = load(data, id)?;
    p.set_name(check_name::<P>(data, name, Some(id))?);
    save(data, &mut p)?;
    Ok(p)
}

/// Moves the profile's folder to `deleted-profiles` instead of erasing it, so a slip of the
/// mouse can be undone by hand.
pub fn delete(data: &Path, id: &str) -> Res<()> {
    let from = path(data, id)?;
    let trash = data.join("deleted-profiles");
    fs::create_dir_all(&trash).ctx(|| format!("Could not create {}", trash.display()))?;
    fs::rename(&from, trash.join(format!("{id}-{}", now()))).ctx(|| format!("Could not remove profile {id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, Serialize, Deserialize)]
    #[serde(default)]
    struct TestProfile {
        id: String,
        name: String,
        created: i64,
        modified: i64,
        extra: u32,
    }
    profile_file!(TestProfile);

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
            p.extra = 7;
            fs::write(folder.join("x.txt"), "x").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(a.id, "main-run");
        assert!(path(&data, "main-run").unwrap().join("x.txt").is_file());
        assert!(create::<TestProfile>(&data, "main run", |_, _| Ok(())).is_err());
        let b: TestProfile = create(&data, "Main Run 2", |_, _| Ok(())).unwrap();
        assert!(rename::<TestProfile>(&data, &b.id, " main RUN ").is_err());
        rename::<TestProfile>(&data, &b.id, "Second").unwrap();
        let all: Vec<TestProfile> = list(&data);
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Main Run", "Second"]);
        assert_eq!(load::<TestProfile>(&data, "main-run").unwrap().extra, 7);
        delete(&data, &b.id).unwrap();
        assert_eq!(list::<TestProfile>(&data).len(), 1);
        assert!(load::<TestProfile>(&data, "../etc").is_err());
        fs::remove_dir_all(&data).unwrap();
    }
}
