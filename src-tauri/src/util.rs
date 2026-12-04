//! Small helpers shared by the backend modules.

use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Res<T> = Result<T, String>;

/// Converts any displayable error into the `String` errors the commands return.
pub trait Ctx<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Res<T>;
}

impl<T, E: std::fmt::Display> Ctx<T> for Result<T, E> {
    fn ctx(self, what: impl FnOnce() -> String) -> Res<T> {
        self.map_err(|e| format!("{}: {e}", what()))
    }
}

/// Runs a command's file and network work off the async runtime's threads.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn mtime(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Res<T> {
    let text = fs::read_to_string(path).ctx(|| format!("Could not read {}", path.display()))?;
    serde_json::from_str(&text).ctx(|| format!("Could not parse {}", path.display()))
}

/// Writes JSON through a temporary file so a crash never leaves a half-written file.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Res<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Res<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp-write");
    fs::write(&tmp, bytes).ctx(|| format!("Could not write {}", tmp.display()))?;
    fs::rename(&tmp, path).ctx(|| format!("Could not replace {}", path.display()))
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Finds a direct child of `dir` by name, ignoring case (mod folders are not consistent).
pub fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        e.file_name()
            .to_str()
            .filter(|n| n.eq_ignore_ascii_case(name))
            .map(|_| e.path())
    })
}

/// Pulls a Workshop item id out of `steam://url/CommunityFilePage/123`,
/// `https://steamcommunity.com/sharedfiles/filedetails/?id=123` or a bare number.
pub fn workshop_id_from(text: &str) -> Option<String> {
    let t = text.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return Some(t.to_string());
    }
    for marker in ["CommunityFilePage/", "id=", "filedetails/"] {
        if let Some(pos) = t.find(marker) {
            let digits: String = t[pos + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }
    }
    None
}

/// Splits a command line the way a user would type it, keeping quoted parts together.
pub fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        args.push(cur);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_ids() {
        assert_eq!(workshop_id_from("steam://url/CommunityFilePage/2009463077").as_deref(), Some("2009463077"));
        assert_eq!(
            workshop_id_from("https://steamcommunity.com/sharedfiles/filedetails/?id=818773962&searchtext=").as_deref(),
            Some("818773962")
        );
        assert_eq!(workshop_id_from(" 123 ").as_deref(), Some("123"));
        assert_eq!(workshop_id_from("https://github.com/x"), None);
    }

    #[test]
    fn args() {
        assert_eq!(split_args(r#"-popupwindow -logfile "C:\a b\log.txt""#), vec!["-popupwindow", "-logfile", r"C:\a b\log.txt"]);
        assert!(split_args("   ").is_empty());
    }
}
