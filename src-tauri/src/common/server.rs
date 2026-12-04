//! A game's dedicated server, run from a profile. Strata finds it where the user or Steam put it,
//! or installs a copy of its own with SteamCMD.

use super::game::Game;
use super::process::{self, LaunchPlan};
use crate::steam::steamcmd;
use crate::util::{now, read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use ts_rs::TS;

pub trait ServerOps: Send + Sync {
    /// The server's program, in the folder it is installed in.
    fn exe(&self) -> &'static str;
    /// The Steam app SteamCMD can install it from without signing in.
    fn steam_app(&self) -> Option<u32>;
    /// Where the user's settings or Steam have it installed.
    fn installed_dir(&self, app: &AppHandle) -> Option<PathBuf>;
    /// How it starts with a profile, and the log it then writes.
    fn plan(&self, app: &AppHandle, profile: &str, server_dir: &Path) -> Res<(LaunchPlan, PathBuf)>;
    /// Readies the server folder for the profile. `replace_foreign` replaces loader files there
    /// that something other than Strata put there.
    fn prepare(&self, _app: &AppHandle, _profile: &str, _server_dir: &Path, _replace_foreign: bool) -> Res<()> {
        Ok(())
    }
    /// The profile's server options, as the game's form edits them.
    fn options(&self, app: &AppHandle, profile: &str) -> Res<Value>;
    fn set_options(&self, app: &AppHandle, profile: &str, options: Value) -> Res<()>;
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
    /// It is the copy Strata installed with SteamCMD, which Strata also updates.
    pub own_copy: bool,
    /// SteamCMD can install it.
    pub installable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogChunk {
    pub text: String,
    /// Where the next read starts.
    pub next: u64,
}

/// The server Strata started, kept on disk so it is found again after the app restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    pid: u32,
    profile: String,
    started: i64,
    log: String,
}

fn record_path(app: &AppHandle, g: &dyn Game) -> PathBuf {
    g.data_dir(app).join("server.json")
}

fn own_dir(app: &AppHandle, g: &dyn Game) -> PathBuf {
    g.data_dir(app).join("dedicated-server")
}

/// Where the server is, and whether it is Strata's own copy.
fn server_dir(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps) -> Option<(PathBuf, bool)> {
    if let Some(dir) = ops.installed_dir(app) {
        return Some((dir, false));
    }
    let own = own_dir(app, g);
    own.join(ops.exe()).is_file().then_some((own, true))
}

fn live_record(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps) -> Option<Record> {
    let r: Record = read_json(&record_path(app, g)).ok()?;
    process::running(&[ops.exe()]).contains(&r.pid).then_some(r)
}

pub fn status(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps) -> ServerStatus {
    let last: Option<Record> = read_json(&record_path(app, g)).ok();
    let live = last.as_ref().filter(|r| process::running(&[ops.exe()]).contains(&r.pid));
    let dir = server_dir(app, g, ops);
    ServerStatus {
        running: live.is_some(),
        pid: live.map(|r| r.pid),
        profile: live.map(|r| r.profile.clone()),
        started: live.map(|r| r.started),
        log: last.as_ref().map(|r| r.log.clone()),
        server_dir: dir.as_ref().map(|(d, _)| d.display().to_string()),
        own_copy: dir.is_some_and(|(_, own)| own),
        installable: ops.steam_app().is_some(),
    }
}

fn plan(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps, profile: &str) -> Res<(LaunchPlan, PathBuf, PathBuf)> {
    let (dir, _) = server_dir(app, g, ops).ok_or_else(|| format!("The {} dedicated server is not installed. Install it on the Server page, or set its folder in Settings.", g.def().name))?;
    let (plan, log) = ops.plan(app, profile, &dir)?;
    Ok((plan, log, dir))
}

/// The command line the server would start with for the profile.
pub fn command(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps, profile: &str) -> Res<String> {
    Ok(plan(app, g, ops, profile)?.0.command_line())
}

pub fn start(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps, profile: &str, replace_foreign: bool) -> Res<ServerStatus> {
    if !process::running(&[ops.exe()]).is_empty() {
        return Err(format!("A {} server is already running on this machine.", g.def().name));
    }
    let (plan, log, dir) = plan(app, g, ops, profile)?;
    ops.prepare(app, profile, &dir, replace_foreign)?;
    let _ = fs::remove_file(&log);
    let mut cmd = plan.command();
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A hidden console: Ctrl+C can still be sent to it so the world is saved on stop.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().map_err(|e| format!("Could not start the server: {e}"))?;
    let record = Record { pid: child.id(), profile: profile.to_string(), started: now(), log: log.display().to_string() };
    write_json(&record_path(app, g), &record)?;
    Ok(status(app, g, ops))
}

/// Ctrl+C first, so the server saves the world, or with `force` by killing it.
pub fn stop(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps, force: bool) -> Res<ServerStatus> {
    let Some(r) = live_record(app, g, ops) else { return Ok(status(app, g, ops)) };
    if force {
        process::kill(r.pid)?;
    } else {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut helper = std::process::Command::new(exe);
        helper.arg("--send-ctrl-c").arg(r.pid.to_string());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            helper.creation_flags(0x0800_0000);
        }
        let ok = helper.status().map_err(|e| format!("Could not signal the server: {e}"))?.success();
        if !ok {
            return Err("The server could not be asked to stop. Stop it by force?".into());
        }
        let until = Instant::now() + Duration::from_secs(60);
        while process::running(&[ops.exe()]).contains(&r.pid) {
            if Instant::now() > until {
                return Err("The server is still saving or did not stop after a minute. Stop it by force?".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    Ok(status(app, g, ops))
}

/// Installs Strata's own copy of the server with SteamCMD, or updates it.
pub fn install(app: &AppHandle, g: &dyn Game, ops: &dyn ServerOps, steamcmd_exe: &Path, on_line: impl FnMut(&str)) -> Res<ServerStatus> {
    let id = ops.steam_app().ok_or_else(|| format!("SteamCMD cannot install the {} server.", g.def().name))?;
    if server_dir(app, g, ops).is_some_and(|(_, own)| own) && !process::running(&[ops.exe()]).is_empty() {
        return Err("Stop the server first: it runs from the files the update replaces.".into());
    }
    steamcmd::app_update(steamcmd_exe, id, &own_dir(app, g), on_line)?;
    Ok(status(app, g, ops))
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
