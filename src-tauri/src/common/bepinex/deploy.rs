//! Doorstop has to sit in the game's own folder (`winhttp.dll` and friends) to load a profile's
//! BepInEx. Before each launch the profile's copy is put there; every file written is recorded
//! with its hash in `deployed.json`, so restoring the vanilla game removes exactly those, and
//! only while nobody else has replaced them.

use crate::files::{rel, walk};
use crate::util::{read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Prefix of the error returned when files the app did not put there would be replaced.
pub const FOREIGN: &str = "FOREIGN_FILES:";

const DOORSTOP_FILES: [&str; 3] = ["winhttp.dll", "doorstop_config.ini", ".doorstop_version"];
const DOORSTOP_DIRS: [&str; 1] = ["doorstop_libs"];
/// The .NET runtime BepInEx's IL2CPP build runs on. Launches point Doorstop at the profile's copy,
/// but the server a V Rising mod (ServerLaunchFix) starts for single player looks next to the game.
const RUNTIME_DIR: &str = "dotnet";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Entry {
    hash: String,
    /// Where the file that was there before was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backup: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Deployed {
    files: BTreeMap<String, Entry>,
}

fn record_path(data: &Path) -> PathBuf {
    data.join("deployed.json")
}

pub fn hash_file(p: &Path) -> Option<String> {
    let bytes = fs::read(p).ok()?;
    Some(format!("{:x}", Sha256::digest(&bytes)))
}

/// What goes into the game folder: Doorstop's files, plus other DLLs at the profile's root
/// (proxy DLLs some tools use), and with `runtime` the profile's .NET runtime, as (source, path
/// relative to the game folder).
pub fn files_to_deploy(profile_dir: &Path, runtime: bool) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(profile_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            let lower = name.to_ascii_lowercase();
            if is_file && (DOORSTOP_FILES.contains(&lower.as_str()) || lower.ends_with(".dll")) {
                out.push((e.path(), name));
            }
        }
    }
    for d in DOORSTOP_DIRS.iter().chain(runtime.then_some(&RUNTIME_DIR)) {
        for f in walk(&profile_dir.join(d)) {
            out.push((f.clone(), rel(profile_dir, &f)));
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// Copies the profile's Doorstop into `target` (the game or server folder), with its .NET runtime
/// when `runtime`. Files that are already there and were not put there by the app are only
/// replaced with `replace_foreign`, after keeping a copy next to them; otherwise the error lists
/// them after [`FOREIGN`].
pub fn deploy(data: &Path, profile_dir: &Path, target: &Path, runtime: bool, replace_foreign: bool) -> Res<()> {
    let mut rec: Deployed = read_json(&record_path(data)).unwrap_or_default();
    let mut foreign = Vec::new();
    let mut work = Vec::new();
    for (src, rel_path) in files_to_deploy(profile_dir, runtime) {
        let dst = target.join(&rel_path);
        let key = dst.display().to_string();
        let src_hash = hash_file(&src).ok_or_else(|| format!("Could not read {}", src.display()))?;
        if dst.exists() {
            let dst_hash = hash_file(&dst);
            if dst_hash.as_deref() == Some(src_hash.as_str()) {
                continue;
            }
            let ours = rec.files.get(&key).is_some_and(|e| Some(&e.hash) == dst_hash.as_ref());
            if !ours {
                foreign.push(rel_path.clone());
                if !replace_foreign {
                    continue;
                }
            }
        }
        work.push((src, dst, key, src_hash));
    }
    if !foreign.is_empty() && !replace_foreign {
        return Err(format!("{FOREIGN}{}", foreign.join("\n")));
    }
    for (src, dst, key, hash) in work {
        let mut backup = rec.files.get(&key).and_then(|e| e.backup.clone());
        if dst.exists() && !rec.files.contains_key(&key) {
            let b = format!("{}.strata-backup", dst.display());
            if !Path::new(&b).exists() {
                fs::rename(&dst, &b).ctx(|| format!("Could not keep a copy of {}", dst.display()))?;
            }
            backup = Some(b);
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
        }
        fs::copy(&src, &dst).ctx(|| format!("Could not copy {} into the game folder", src.display()))?;
        rec.files.insert(key, Entry { hash, backup });
    }
    write_json(&record_path(data), &rec)
}

/// Removes what [`deploy`] put in game folders, where it is still unchanged, and puts back any
/// file it had replaced. Returns the files removed.
pub fn restore(data: &Path) -> Res<Vec<String>> {
    let mut rec: Deployed = read_json(&record_path(data)).unwrap_or_default();
    let mut removed = Vec::new();
    let mut keep = BTreeMap::new();
    for (key, e) in std::mem::take(&mut rec.files) {
        let p = PathBuf::from(&key);
        if p.exists() && hash_file(&p).as_deref() != Some(e.hash.as_str()) {
            // Someone replaced it since; it is theirs now.
            continue;
        }
        if p.exists() {
            if let Err(err) = fs::remove_file(&p) {
                keep.insert(key.clone(), e);
                return Err(format!("Could not remove {key}: {err}"));
            }
            removed.push(key.clone());
        }
        if let Some(b) = &e.backup {
            if Path::new(b).exists() {
                fs::rename(b, &p).ctx(|| format!("Could not put back {key}"))?;
            }
        }
        let ours = |d: &Path| d.file_name().is_some_and(|n| DOORSTOP_DIRS.iter().chain([&RUNTIME_DIR]).any(|x| n == *x));
        if let Some(top) = p.ancestors().skip(1).find(|d| ours(d)) {
            for d in p.ancestors().skip(1) {
                if fs::remove_dir(d).is_err() || d == top {
                    break;
                }
            }
        }
    }
    rec.files = keep;
    write_json(&record_path(data), &rec)?;
    Ok(removed)
}

/// The game folder has its own BepInEx, which mods could be loaded from instead of the profile's.
pub fn game_has_own_bepinex(target: &Path) -> bool {
    target.join("BepInEx").join("core").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploy_and_restore() {
        let root = std::env::temp_dir().join(format!("strata-deploy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (data, prof, game) = (root.join("data"), root.join("profile"), root.join("game"));
        for (f, body) in [("winhttp.dll", "ds4"), ("doorstop_config.ini", "ini"), ("version.dll", "proxy"), ("profile.json", "{}"), ("doorstop_libs/a.so", "so"), ("dotnet/coreclr.dll", "clr")] {
            let p = prof.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("valheim.exe"), "exe").unwrap();
        fs::write(game.join("winhttp.dll"), "someone else's").unwrap();

        let err = deploy(&data, &prof, &game, true, false).unwrap_err();
        assert!(err.starts_with(FOREIGN) && err.contains("winhttp.dll"));
        assert!(!game.join("doorstop_config.ini").exists());

        deploy(&data, &prof, &game, true, true).unwrap();
        assert_eq!(fs::read_to_string(game.join("winhttp.dll")).unwrap(), "ds4");
        assert!(game.join("version.dll").is_file());
        assert!(game.join("doorstop_libs/a.so").is_file());
        assert!(game.join("dotnet/coreclr.dll").is_file());
        assert!(!game.join("profile.json").exists());
        // A second launch finds its own files and asks nothing.
        deploy(&data, &prof, &game, true, false).unwrap();
        // A server folder gets Doorstop without the runtime.
        let server = root.join("server");
        deploy(&data, &prof, &server, false, false).unwrap();
        assert!(server.join("winhttp.dll").is_file() && !server.join("dotnet").exists());

        // A file changed by someone else after deploying is left alone.
        fs::write(game.join("version.dll"), "changed").unwrap();
        let removed = restore(&data).unwrap();
        assert_eq!(removed.len(), 8);
        assert_eq!(fs::read_to_string(game.join("winhttp.dll")).unwrap(), "someone else's");
        assert_eq!(fs::read_to_string(game.join("version.dll")).unwrap(), "changed");
        assert!(!game.join("doorstop_config.ini").exists());
        assert!(!game.join("doorstop_libs").exists());
        assert!(!game.join("dotnet").exists());
        assert!(!server.join("winhttp.dll").exists());
        assert!(game.join("valheim.exe").is_file());
        fs::remove_dir_all(&root).unwrap();
    }
}
