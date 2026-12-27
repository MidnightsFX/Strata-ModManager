//! The mods Strata installed for one game: a folder each in the mods folder, named by the mod's
//! key, holding the mod's files laid out the way the game's `Hooks::target` places them, and
//! `mods.json`, what Strata knows about each. Profiles name mods by key, so one copy serves them all.

use super::fomod::{self, Choice};
use crate::common::mods::{ModRef, NEXUS};
use crate::modpack::{nexus_key, sha256_hex};
use crate::util::{now, read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredMod {
    pub name: String,
    pub version: String,
    /// The Nexus Mods mod and file; None for an archive the user installed from disk.
    pub fetch: Option<ModRef>,
    /// The Nexus file's own name and category (MAIN, OPTIONAL, ...), which tell a mod's files apart.
    pub file_name: Option<String>,
    pub category: Option<String>,
    pub author: Option<String>,
    pub summary: Option<String>,
    pub page: Option<String>,
    /// The archive it was installed from, kept to run its installer again.
    pub archive: Option<String>,
    /// What its installer was told, by name.
    pub fomod: Option<Vec<Choice>>,
    pub installed_at: i64,
    /// The slot the modpack that brought it knows it by, where that is not the one its name gives.
    pub slot: Option<String>,
}

impl StoredMod {
    pub fn nexus_ids(&self) -> Option<(u64, u64)> {
        let f = self.fetch.as_ref().filter(|f| f.source == NEXUS)?;
        Some((f.id.parse().ok()?, f.version.as_deref()?.parse().ok()?))
    }

    /// Which file of its Nexus page it is, in a modpack: a profile holds one main file of a page,
    /// which needs none, and any number of the others, told apart by name. A slot holds letters
    /// only, so a hash keeps names apart that differ in their digits.
    pub fn pack_slot(&self) -> Option<String> {
        if self.slot.is_some() || self.category.as_deref().is_none_or(|c| c == "MAIN") {
            return self.slot.clone();
        }
        let name = self.file_name.as_deref().unwrap_or_default().trim().to_lowercase();
        let letters = name.chars().filter(char::is_ascii_lowercase).take(20);
        let hash = sha256_hex(name.as_bytes());
        Some(letters.chain(hash.chars().take(10).map(|c| char::from(b'a' + c.to_digit(16).unwrap_or(0) as u8))).collect())
    }

    /// Its key in a modpack; none for an archive from disk.
    pub fn pack_key(&self) -> Option<String> {
        self.nexus_ids().map(|(id, _)| nexus_key(&id.to_string(), self.pack_slot().as_deref()))
    }
}

pub type Catalog = BTreeMap<String, StoredMod>;

fn catalog_path(data: &Path) -> PathBuf {
    data.join("mods.json")
}

pub fn load(data: &Path) -> Catalog {
    read_json(&catalog_path(data)).unwrap_or_default()
}

pub fn save(data: &Path, c: &Catalog) -> Res<()> {
    write_json(&catalog_path(data), c)
}

/// Strata's own folders in the mods folder, which are no mods.
pub const STAGING: &str = ".staging";
pub const DOWNLOADS: &str = ".downloads";

/// `name` as a folder name Windows takes, which may be empty.
pub fn folder_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    clean.trim().trim_matches('.').trim().chars().take(80).collect()
}

/// A folder name for a mod called `name`, not yet taken.
pub fn new_key(name: &str, catalog: &Catalog, mods_dir: &Path) -> String {
    let mut base = folder_name(name);
    if base.is_empty() || base.starts_with('.') {
        base = "Mod".into();
    }
    let taken = |k: &str| catalog.keys().any(|c| c.eq_ignore_ascii_case(k)) || mods_dir.join(k).exists();
    let mut key = base.clone();
    let mut n = 2;
    while taken(&key) {
        key = format!("{base} ({n})");
        n += 1;
    }
    key
}

/// A fresh folder under the mods folder's staging area.
pub fn staging_dir(mods_dir: &Path, label: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    mods_dir.join(STAGING).join(format!("{label}-{}-{}-{}", now(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

/// Moves the chosen files of a staged archive into `out`, each to its place in the mod. A file
/// named twice is copied the second time.
pub fn gather(files: &[(PathBuf, String)], out: &Path) -> Res<usize> {
    let mut moved: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut count = 0;
    for (src, dest) in fomod::sorted_files(files.to_vec()) {
        let to = crate::archive::safe_join(out, &dest).ok_or_else(|| format!("The mod names an unsafe path: {dest}"))?;
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
        }
        if to.exists() {
            fs::remove_file(&to).ctx(|| format!("Could not replace {}", to.display()))?;
        }
        match moved.get(&src) {
            Some(first) => drop(fs::copy(first, &to).ctx(|| format!("Could not copy {}", first.display()))?),
            None => {
                if fs::rename(&src, &to).is_err() {
                    fs::copy(&src, &to).ctx(|| format!("Could not copy {}", src.display()))?;
                }
                moved.insert(src, to);
            }
        }
        count += 1;
    }
    Ok(count)
}

/// Puts a finished mod folder at its key, replacing the old one.
pub fn commit(out: &Path, mods_dir: &Path, key: &str) -> Res<PathBuf> {
    let dest = mods_dir.join(key);
    if dest.exists() {
        let trash = mods_dir.join(STAGING).join(format!("old-{}-{}", now(), std::process::id()));
        fs::rename(&dest, &trash).ctx(|| format!("Could not replace {} (is the game running?)", dest.display()))?;
        let _ = fs::remove_dir_all(&trash);
    }
    fs::rename(out, &dest).ctx(|| format!("Could not move the mod into {}", dest.display()))?;
    Ok(dest)
}

/// Removes mod folders and kept downloads no profile uses any more. `used` are the keys every
/// profile names.
pub fn collect(data: &Path, mods_dir: &Path, used: &HashSet<String>) -> Res<Vec<String>> {
    let mut c = load(data);
    let gone: Vec<String> = c.keys().filter(|k| !used.contains(*k)).cloned().collect();
    let mut archives = Vec::new();
    for k in &gone {
        let dir = mods_dir.join(k);
        if dir.exists() {
            fs::remove_dir_all(&dir).ctx(|| format!("Could not remove {} (is the game running?)", dir.display()))?;
        }
        archives.extend(c.remove(k).and_then(|m| m.archive));
    }
    for a in archives {
        if Path::new(&a).starts_with(mods_dir.join(DOWNLOADS)) && !c.values().any(|m| m.archive.as_deref() == Some(a.as_str())) {
            let _ = fs::remove_file(&a);
        }
    }
    save(data, &c)?;
    Ok(gone)
}

/// Where a Nexus file's download is kept.
pub fn download_path(mods_dir: &Path, mod_id: u64, file_id: u64, file_name: &str) -> PathBuf {
    let safe: String = file_name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    mods_dir.join(DOWNLOADS).join(format!("{mod_id}-{file_id}-{}", if safe.is_empty() { "download".into() } else { safe }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_folder_names_not_taken() {
        let dir = std::env::temp_dir().join(format!("strata-store-keys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Taken")).unwrap();
        let mut c = Catalog::new();
        c.insert("SkyUI".into(), StoredMod::default());
        assert_eq!(new_key("SkyUI", &c, &dir), "SkyUI (2)");
        assert_eq!(new_key("Taken", &c, &dir), "Taken (2)");
        assert_eq!(new_key("A: B / C?", &c, &dir), "A B  C");
        assert_eq!(new_key("..", &c, &dir), "Mod");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gathering_moves_files_and_copies_repeats() {
        let dir = std::env::temp_dir().join(format!("strata-store-gather-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("staged/a.esp");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, "a").unwrap();
        let out = dir.join("out");
        let n = gather(&[(src.clone(), "a.esp".into()), (src.clone(), "Optional/a.esp".into())], &out).unwrap();
        assert_eq!(n, 2);
        assert!(out.join("a.esp").is_file() && out.join("Optional/a.esp").is_file() && !src.exists());
        assert!(gather(&[(out.join("a.esp"), "../escape.esp".into())], &out).is_err());
        let moved = commit(&out, &dir, "Mod").unwrap();
        assert!(moved.join("a.esp").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }
}
