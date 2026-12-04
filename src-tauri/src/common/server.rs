//! A game's dedicated server, run from a profile.

use crate::util::Res;
use serde::Serialize;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tauri::AppHandle;
use ts_rs::TS;

pub trait ServerOps: Send + Sync {
    fn status(&self, app: &AppHandle) -> Res<ServerStatus>;
    /// The command line the server would start with for the profile.
    fn command(&self, app: &AppHandle, profile: &str) -> Res<String>;
    /// `replace_foreign` replaces loader files in the server folder that something other than
    /// Strata put there.
    fn start(&self, app: &AppHandle, profile: &str, replace_foreign: bool) -> Res<ServerStatus>;
    /// Asks the server to save and quit, or with `force` kills it.
    fn stop(&self, app: &AppHandle, force: bool) -> Res<ServerStatus>;
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ServerStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub profile: Option<String>,
    pub started: Option<i64>,
    /// The log of the running server, or of the last one.
    pub log: Option<String>,
    /// Where the server is installed, if it is.
    pub server_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogChunk {
    pub text: String,
    /// Where the next read starts.
    pub next: u64,
}

/// The log from byte `from` on, at most its last 512 KiB; from the start when the log was replaced.
pub fn read_log(path: &Path, from: u64) -> Res<LogChunk> {
    let Ok(mut f) = fs::File::open(path) else { return Ok(LogChunk { text: String::new(), next: 0 }) };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = if from > size { 0 } else { from.max(size.saturating_sub(512 * 1024)) };
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(LogChunk { text: String::from_utf8_lossy(&buf).into_owned(), next: start + buf.len() as u64 })
}
