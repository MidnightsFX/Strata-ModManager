//! Downloaded packages, unpacked once into `cache/packages/<source>/<Owner-Name>-<version>/`
//! of the game's data folder and installed into profiles from there.

use crate::files::{rel, walk};
use crate::util::{read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The list of an unpacked package's files, kept beside them.
pub const CACHE_MARK: &str = ".strata-files.json";

#[derive(Serialize, Deserialize)]
struct Mark {
    files: Vec<(String, u64)>,
}

pub fn root(data: &Path) -> PathBuf {
    data.join("cache").join("packages")
}

pub fn dir(data: &Path, source: &str, full_name: &str, version: &str) -> PathBuf {
    root(data).join(source).join(format!("{full_name}-{version}"))
}

fn sibling(dir: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", dir.display()))
}

/// Whether the unpacked package is complete: every file it had is still there at its size.
pub fn is_cached(dir: &Path) -> bool {
    let Ok(mark) = read_json::<Mark>(&dir.join(CACHE_MARK)) else { return false };
    mark.files.iter().all(|(f, size)| fs::metadata(dir.join(f)).is_ok_and(|m| m.len() == *size))
}

/// Unpacks an archive already on disk into the cache folder `dir`.
pub fn unpack_into(archive: &Path, dir: &Path) -> Res<()> {
    let tmp = sibling(dir, ".unpack");
    let _ = fs::remove_dir_all(&tmp);
    crate::archive::extract(archive, &tmp)?;
    let files = walk(&tmp)
        .iter()
        .map(|f| (rel(&tmp, f), fs::metadata(f).map(|m| m.len()).unwrap_or(0)))
        .collect();
    write_json(&tmp.join(CACHE_MARK), &Mark { files })?;
    if dir.exists() {
        fs::remove_dir_all(dir).ctx(|| format!("Could not replace {}", dir.display()))?;
    }
    fs::rename(&tmp, dir).ctx(|| format!("Could not move the package into {}", dir.display()))
}

/// The unpacked package, downloading it first when it is not cached.
pub fn fetch(data: &Path, source: &str, full_name: &str, version: &str, url: &str, progress: impl FnMut(u64, Option<u64>)) -> Res<PathBuf> {
    let dir = dir(data, source, full_name, version);
    if is_cached(&dir) {
        return Ok(dir);
    }
    let zip = sibling(&dir, ".download");
    crate::net::download(url, &zip, progress)?;
    let unpacked = unpack_into(&zip, &dir);
    let _ = fs::remove_file(&zip);
    unpacked?;
    Ok(dir)
}

/// Removes cached packages that no profile uses. Returns (packages removed, bytes freed).
pub fn clean(data: &Path, in_use: &[(String, String, String)]) -> (usize, u64) {
    let keep: Vec<PathBuf> = in_use.iter().map(|(s, n, v)| dir(data, s, n, v)).collect();
    let (mut count, mut bytes) = (0, 0);
    let Ok(sources) = fs::read_dir(root(data)) else { return (0, 0) };
    for s in sources.flatten() {
        let Ok(pkgs) = fs::read_dir(s.path()) else { continue };
        for p in pkgs.flatten() {
            let path = p.path();
            if keep.iter().any(|k| *k == path) {
                continue;
            }
            let size: u64 = walk(&path).iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum();
            let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
            if gone.is_ok() {
                count += 1;
                bytes += size;
            }
        }
    }
    (count, bytes)
}
