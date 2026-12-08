//! Downloads only the user can start: a Nexus Mods file without Premium, or a CurseForge file
//! whose author turned off downloads by other apps. The user downloads it on its page; it comes
//! back through a link (Nexus Mods' "Mod Manager Download"), or Strata finds it in the Downloads
//! folder by its name and checks its hash.

use crate::common::mods::ModRef;
use crate::util::Res;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Pending {
    #[serde(rename = "ref")]
    pub mod_ref: ModRef,
    pub name: String,
    pub page_url: String,
    /// The file's name, to find it among the downloads; none when it comes back through a link.
    pub file_name: Option<String>,
    /// To be sure a found file is the one: `sha256:<hex>` or `murmur2:<number>` (CurseForge's
    /// fingerprint).
    pub hash: Option<String>,
}

pub fn downloads_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Downloads"))
}

/// Whether `found` is `want`, or a browser's renamed copy of it such as `want (1).zip`.
fn same_name(want: &str, found: &str) -> bool {
    let (want, found) = (want.to_lowercase(), found.to_lowercase());
    if want == found {
        return true;
    }
    let (stem, ext) = want.rsplit_once('.').map_or((want.as_str(), ""), |(s, e)| (s, e));
    let Some(rest) = found.strip_prefix(stem).and_then(|r| r.strip_suffix(ext)) else { return false };
    let rest = rest.trim_end_matches('.');
    rest.starts_with(" (") && rest.ends_with(')') && rest[2..rest.len() - 1].bytes().all(|b| b.is_ascii_digit())
}

fn hash_matches(hash: &str, path: &Path) -> Res<bool> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Ok(match hash.split_once(':') {
        Some(("sha256", hex)) => format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(hex),
        Some(("murmur2", n)) => n.parse::<u32>().is_ok_and(|n| super::curseforge::fingerprint(&bytes) == n),
        _ => return Err(format!("Strata cannot check a hash of the kind {hash}.")),
    })
}

/// For each item, the newest file in `dir` that is it, if there is one.
pub fn find(dir: &Path, items: &[Pending]) -> Vec<Option<PathBuf>> {
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH))).collect())
        .unwrap_or_default();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    items
        .iter()
        .map(|p| {
            let want = p.file_name.as_deref()?;
            files
                .iter()
                .filter(|(f, _)| f.file_name().is_some_and(|n| same_name(want, &n.to_string_lossy())))
                .find(|(f, _)| p.hash.as_deref().is_none_or(|h| hash_matches(h, f).unwrap_or(false)))
                .map(|(f, _)| f.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_renamed_downloads_by_name_and_hash() {
        assert!(same_name("Mod-1.2.zip", "mod-1.2 (2).zip"));
        assert!(!same_name("Mod-1.2.zip", "Mod-1.2.zip.part"));
        assert!(!same_name("Mod.zip", "Mod (x).zip"));

        let dir = std::env::temp_dir().join(format!("strata-pending-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Good (1).jar"), b"right bytes").unwrap();
        fs::write(dir.join("Other.jar"), b"wrong bytes").unwrap();
        let item = |file: &str, hash: Option<String>| Pending {
            mod_ref: ModRef::new("curseforge", "1", Some("2".into())),
            name: "x".into(),
            page_url: String::new(),
            file_name: Some(file.into()),
            hash,
        };
        let sha = format!("sha256:{:x}", Sha256::digest(b"right bytes"));
        let murmur = format!("murmur2:{}", super::super::curseforge::fingerprint(b"wrong bytes"));
        let found = find(&dir, &[item("Good.jar", Some(sha.clone())), item("Other.jar", Some(sha)), item("Other.jar", Some(murmur)), item("Missing.jar", None)]);
        assert_eq!(found[0].as_deref(), Some(dir.join("Good (1).jar").as_path()));
        assert_eq!(found[1], None, "a file of that name with the wrong hash is not it");
        assert_eq!(found[2].as_deref(), Some(dir.join("Other.jar").as_path()));
        assert_eq!(found[3], None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
