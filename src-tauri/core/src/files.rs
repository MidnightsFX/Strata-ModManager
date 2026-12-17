//! File helpers for profiles and the package cache.

use crate::util::{Ctx, Res};
use std::fs;
use std::path::{Path, PathBuf};

/// Every file under `dir` (not folders), depth first. Missing folders give nothing.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

/// `path` relative to `base`, with forward slashes.
pub fn rel(base: &Path, path: &Path) -> String {
    path.strip_prefix(base).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// Puts `src` at `dst`, replacing what is there. DLLs are hard-linked so a mod used by many
/// profiles is stored once; anything else is copied, because mods write their own data files
/// in place and that must not leak into the cache or other profiles.
pub fn place(src: &Path, dst: &Path) -> Res<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    if fs::symlink_metadata(dst).is_ok() {
        fs::remove_file(dst).ctx(|| format!("Could not replace {}", dst.display()))?;
    }
    let is_dll = src.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"));
    if is_dll && fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    fs::copy(src, dst).ctx(|| format!("Could not copy {} to {}", src.display(), dst.display()))?;
    Ok(())
}

/// The drive or share a path is on, to tell whether two folders can hard-link.
fn volume(p: &Path) -> Option<String> {
    match p.components().next()? {
        std::path::Component::Prefix(pre) => Some(pre.as_os_str().to_string_lossy().to_ascii_lowercase()),
        _ => Some(String::new()),
    }
}

pub fn same_volume(a: &Path, b: &Path) -> bool {
    volume(a).is_some_and(|x| Some(x) == volume(b))
}

/// Copies a folder tree (no links, so the copy is independent).
pub fn copy_tree(src: &Path, dst: &Path) -> Res<()> {
    fs::create_dir_all(dst).ctx(|| format!("Could not create {}", dst.display()))?;
    for f in walk(src) {
        let to = dst.join(f.strip_prefix(src).unwrap_or(&f));
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
        }
        fs::copy(&f, &to).ctx(|| format!("Could not copy {}", f.display()))?;
    }
    Ok(())
}

/// Removes folders left empty under `root` (not `root` itself), deepest first.
pub fn prune_empty(root: &Path) {
    fn go(d: &Path) -> bool {
        let Ok(rd) = fs::read_dir(d) else { return false };
        let mut empty = true;
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) && go(&e.path()) {
                let _ = fs::remove_dir(e.path());
            } else {
                empty = false;
            }
        }
        empty
    }
    go(root);
}

/// Moves `path` into `trash` under a name that does not clash, instead of deleting it.
pub fn move_to_trash(path: &Path, trash: &Path) -> Res<PathBuf> {
    fs::create_dir_all(trash).ctx(|| format!("Could not create {}", trash.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
    let mut to = trash.join(format!("{name}-{}", crate::util::now()));
    let mut n = 2;
    while to.exists() {
        to = trash.join(format!("{name}-{}-{n}", crate::util::now()));
        n += 1;
    }
    fs::rename(path, &to).ctx(|| format!("Could not move {} to {}", path.display(), trash.display()))?;
    Ok(to)
}

/// A file disabled the r2modman way: `<name>.old`.
pub fn is_disabled_name(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("old"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn drives_decide_whether_folders_can_be_linked() {
        assert!(same_volume(Path::new(r"C:\Games\Skyrim"), Path::new(r"c:\Users\me\mods")));
        assert!(!same_volume(Path::new(r"D:\Games\Skyrim"), Path::new(r"C:\Users\me\mods")));
    }
}
