//! Putting a profile's mods into the game folder, the only place Skyrim loads them from: each
//! enabled mod's files, later mods winning, hard-linked into Data (and the game folder for files
//! under a mod's `root/`), or copied when the mods folder is on another drive.
//!
//! `deployed.json` records every file put there and what it replaced, so a later deployment
//! changes only what differs, and taking the mods out removes only Strata's files and puts back
//! what was there before. A file someone changed since is theirs and is left alone.

use super::layout::ROOT;
use crate::util::{read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use ts_rs::TS;

/// What a file that was in the way is renamed to while a mod's file takes its place.
const BACKUP: &str = ".strata-original";

/// A file's size and modification time in nanoseconds.
type Stamp = (u64, i64);

fn stamp_of(meta: &fs::Metadata) -> Stamp {
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64);
    (meta.len(), mtime)
}

fn stamp(p: &Path) -> Option<Stamp> {
    fs::symlink_metadata(p).ok().filter(|m| m.is_file()).map(|m| stamp_of(&m))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Placed {
    /// Relative to the game folder, as written.
    path: String,
    /// The mod it came from, and its file.
    owner: String,
    source: String,
    /// The source as it was when it was placed, and the file placed.
    src: Stamp,
    dst: Stamp,
    /// Where the file that was there before was moved, relative to the game folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backup: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    game_dir: String,
    /// By lowercase path relative to the game folder.
    files: BTreeMap<String, Placed>,
    /// Folders Strata made, in their own case (on Linux `data` is not `Data`), to remove once they
    /// are empty again.
    dirs: BTreeSet<String>,
}

/// A file a profile wants in the game folder.
struct Want {
    path: String,
    owner: String,
    source: PathBuf,
    stamp: Stamp,
}

#[derive(Debug, Default, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "SkyrimDeployed")]
pub struct Report {
    pub placed: usize,
    pub removed: usize,
    /// Files in the way that Strata could not move aside, so the mod's file is not there.
    pub blocked: Vec<String>,
    /// Files someone changed after Strata put them there, left in place.
    pub left: Vec<String>,
}

pub fn record_path(data: &Path) -> PathBuf {
    data.join("deployed.json")
}

/// Every file of a mod folder with its stamp, relative to it. Reading the stamps while listing
/// the folder costs nothing extra on Windows.
fn listing(dir: &Path) -> Vec<(String, PathBuf, Stamp)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                stack.push(e.path());
            } else if meta.is_file() {
                let p = e.path();
                out.push((crate::files::rel(dir, &p), p, stamp_of(&meta)));
            }
        }
    }
    out
}

/// The game-folder path of a file of a mod: under `root/` it goes in the game folder, else in Data.
pub fn target_of(rel: &str) -> String {
    match rel.split_once('/') {
        Some((top, rest)) if top.eq_ignore_ascii_case(ROOT) => rest.to_string(),
        _ => format!("Data/{rel}"),
    }
}

/// What the mods want, each path from the last mod that has it.
fn wanted(mods: &[(String, PathBuf)]) -> BTreeMap<String, Want> {
    let mut out = BTreeMap::new();
    for (key, dir) in mods {
        for (rel, source, stamp) in listing(dir) {
            let path = target_of(&rel);
            out.insert(path.to_lowercase(), Want { path, owner: key.clone(), source, stamp });
        }
    }
    out
}

/// Which mods' files win in the game folder: for each mod, the mods it overrides and how many
/// files of theirs, from the mods' folders as they are now.
pub fn conflicts(mods: &[(String, PathBuf)]) -> BTreeMap<String, BTreeMap<String, usize>> {
    let mut owner: BTreeMap<String, &str> = BTreeMap::new();
    let mut out: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for (key, dir) in mods {
        for (rel, _, _) in listing(dir) {
            if let Some(prev) = owner.insert(target_of(&rel).to_lowercase(), key) {
                if prev != key {
                    *out.entry(key.clone()).or_default().entry(prev.to_string()).or_default() += 1;
                }
            }
        }
    }
    out
}

fn place(src: &Path, dst: &Path, links: bool) -> Res<()> {
    if links && fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    fs::copy(src, dst).ctx(|| format!("Could not copy {} into the game folder", src.display()))?;
    Ok(())
}

/// Removes a placed file if it is still Strata's: as placed, or the same as its source (a hard
/// link changes with it). Returns false when someone changed it.
fn remove_ours(game: &Path, p: &Placed) -> Res<bool> {
    let target = game.join(&p.path);
    let Some(now) = stamp(&target) else { return Ok(true) };
    if now != p.dst && Some(now) != stamp(Path::new(&p.source)) {
        return Ok(false);
    }
    fs::remove_file(&target).ctx(|| format!("Could not remove {} (is the game running?)", target.display()))?;
    Ok(true)
}

fn restore_backup(game: &Path, p: &Placed) -> Res<()> {
    if let Some(b) = &p.backup {
        let (from, to) = (game.join(b), game.join(&p.path));
        if from.exists() && !to.exists() {
            fs::rename(&from, &to).ctx(|| format!("Could not put back {}", to.display()))?;
        }
    }
    Ok(())
}

/// Makes the folders above `rel` that are missing, noting each.
fn make_dirs(game: &Path, rel: &str, made: &mut BTreeSet<String>) -> Res<()> {
    let parts: Vec<&str> = rel.split('/').collect();
    for i in 1..parts.len() {
        let sub = parts[..i].join("/");
        let dir = game.join(&sub);
        if !dir.is_dir() {
            fs::create_dir(&dir).ctx(|| format!("Could not create {}", dir.display()))?;
            made.insert(sub);
        }
    }
    Ok(())
}

/// Removes the folders Strata made that are empty now, deepest first.
fn prune(game: &Path, made: &mut BTreeSet<String>) {
    let mut list: Vec<String> = made.iter().cloned().collect();
    list.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for d in list {
        let dir = game.join(&d);
        let empty = fs::read_dir(&dir).map(|mut r| r.next().is_none()).unwrap_or(true);
        if empty {
            let _ = fs::remove_dir(&dir);
            made.remove(&d);
        }
    }
}

/// Makes the game folder hold exactly the files of `mods` (key and folder, lowest priority first)
/// besides its own. An empty list takes every mod out.
pub fn deploy(record: &Path, game: &Path, mods: &[(String, PathBuf)], links: bool) -> Res<Report> {
    let mut m: Manifest = read_json(record).unwrap_or_default();
    let mut report = Report::default();
    if !m.game_dir.is_empty() && m.game_dir.to_lowercase() != game.display().to_string().to_lowercase() {
        // The game folder moved: take the mods out of the old one first.
        let old = PathBuf::from(&m.game_dir);
        let r = sync(&mut m, &old, BTreeMap::new(), links, &mut report);
        write_json(record, &m)?;
        r?;
        m = Manifest::default();
    }
    m.game_dir = game.display().to_string();
    let r = sync(&mut m, game, wanted(mods), links, &mut report);
    // The record is kept whatever happened, so the files already moved stay known.
    write_json(record, &m)?;
    r.map(|_| report)
}

fn sync(m: &mut Manifest, game: &Path, want: BTreeMap<String, Want>, links: bool, report: &mut Report) -> Res<()> {
    // What was placed and stays as it is needs no look at the game folder.
    let mut carried: BTreeMap<String, String> = BTreeMap::new();
    let keys: Vec<String> = m.files.keys().cloned().collect();
    for k in keys {
        let p = m.files[&k].clone();
        if let Some(w) = want.get(&k) {
            if w.owner == p.owner && w.source.display().to_string() == p.source && w.stamp == p.src {
                continue;
            }
        }
        if remove_ours(game, &p)? {
            report.removed += 1;
            match (want.contains_key(&k), &p.backup) {
                (true, Some(b)) => {
                    carried.insert(k.clone(), b.clone());
                }
                (false, _) => restore_backup(game, &p)?,
                _ => {}
            }
        } else {
            report.left.push(p.path.clone());
        }
        m.files.remove(&k);
    }
    for (k, w) in want {
        if m.files.contains_key(&k) {
            continue;
        }
        let target = game.join(&w.path);
        let mut backup = carried.remove(&k);
        if fs::symlink_metadata(&target).is_ok() {
            let b = format!("{}{BACKUP}", w.path);
            if backup.is_some() || !target.is_file() || game.join(&b).exists() {
                report.blocked.push(w.path.clone());
                continue;
            }
            fs::rename(&target, game.join(&b)).ctx(|| format!("Could not move {} aside", target.display()))?;
            backup = Some(b);
        }
        make_dirs(game, &w.path, &mut m.dirs)?;
        place(&w.source, &target, links)?;
        let dst = stamp(&target).unwrap_or(w.stamp);
        m.files.insert(k, Placed { path: w.path, owner: w.owner, source: w.source.display().to_string(), src: w.stamp, dst, backup });
        report.placed += 1;
    }
    prune(game, &mut m.dirs);
    Ok(())
}

/// The files Strata put in the game folder, by lowercase path, with the mod each came from.
pub fn placed(record: &Path) -> BTreeMap<String, String> {
    read_json::<Manifest>(record).map(|m| m.files.into_iter().map(|(k, p)| (k, p.owner)).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, body: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }

    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap_or_else(|_| "<none>".into())
    }

    #[test]
    fn deploys_changes_and_takes_everything_out_again() {
        let root = std::env::temp_dir().join(format!("strata-skyrim-deploy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (game, mods, record) = (root.join("game"), root.join("mods"), root.join("data/deployed.json"));
        write(&game.join("SkyrimSE.exe"), "exe");
        write(&game.join("Data/Skyrim.esm"), "vanilla");
        write(&game.join("Data/meshes/vanilla.nif"), "game's own loose file");
        write(&mods.join("A/meshes/vanilla.nif"), "A's");
        write(&mods.join("A/meshes/a.nif"), "A");
        write(&mods.join("A/A.esp"), "A plugin");
        write(&mods.join("B/meshes/a.nif"), "B wins");
        write(&mods.join("B/root/skse64_loader.exe"), "loader");
        let list = |keys: &[&str]| keys.iter().map(|k| (k.to_string(), mods.join(k))).collect::<Vec<_>>();

        let r = deploy(&record, &game, &list(&["A", "B"]), true).unwrap();
        assert_eq!((r.placed, r.blocked.len()), (4, 0));
        assert_eq!(read(&game.join("Data/meshes/a.nif")), "B wins");
        assert_eq!(read(&game.join("Data/meshes/vanilla.nif")), "A's");
        assert_eq!(read(&game.join("Data/meshes/vanilla.nif.strata-original")), "game's own loose file");
        assert_eq!(read(&game.join("skse64_loader.exe")), "loader");
        assert_eq!(placed(&record).get("skse64_loader.exe").map(String::as_str), Some("B"));
        assert_eq!(conflicts(&list(&["A", "B"]))["B"]["A"], 1);

        // Nothing changed: nothing is touched.
        let r = deploy(&record, &game, &list(&["A", "B"]), true).unwrap();
        assert_eq!((r.placed, r.removed), (0, 0));

        // B off: A's file comes back, B's loader goes.
        let r = deploy(&record, &game, &list(&["A"]), false).unwrap();
        assert_eq!((r.placed, r.removed), (1, 2));
        assert_eq!(read(&game.join("Data/meshes/a.nif")), "A");
        assert!(!game.join("skse64_loader.exe").exists());

        // A file someone changed stays theirs.
        fs::remove_file(game.join("Data/A.esp")).unwrap();
        write(&game.join("Data/A.esp"), "edited by hand");
        let r = deploy(&record, &game, &[], true).unwrap();
        assert_eq!(r.left, ["Data/A.esp"]);
        assert_eq!(read(&game.join("Data/A.esp")), "edited by hand");
        assert_eq!(read(&game.join("Data/meshes/vanilla.nif")), "game's own loose file");
        assert!(!game.join("Data/meshes/a.nif").exists());
        assert!(game.join("Data/meshes").is_dir(), "the game's own folder stays");
        assert!(game.join("Data/Skyrim.esm").is_file());
        assert!(placed(&record).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn folders_strata_made_go_when_empty() {
        let root = std::env::temp_dir().join(format!("strata-skyrim-dirs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (game, mods, record) = (root.join("game"), root.join("mods"), root.join("deployed.json"));
        fs::create_dir_all(game.join("Data")).unwrap();
        write(&mods.join("M/textures/deep/x.dds"), "x");
        deploy(&record, &game, &[("M".into(), mods.join("M"))], true).unwrap();
        assert!(game.join("Data/textures/deep/x.dds").is_file());
        // Someone else's file in a folder Strata made keeps the folder.
        write(&game.join("Data/textures/mine.dds"), "mine");
        deploy(&record, &game, &[], true).unwrap();
        assert!(!game.join("Data/textures/deep").exists());
        assert!(game.join("Data/textures/mine.dds").is_file());
        assert_eq!(target_of("root/enbseries.ini"), "enbseries.ini");
        assert_eq!(target_of("Root.esp"), "Data/Root.esp");
        fs::remove_dir_all(&root).unwrap();
    }
}
