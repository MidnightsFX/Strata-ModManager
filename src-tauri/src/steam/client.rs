//! Subscribing, unsubscribing and updating Workshop items through the Steam client.
//!
//! Steamworks makes Steam believe the game is running for as long as it is loaded, so it is
//! never loaded in the app itself. Instead the app starts itself again with `--steam-worker`;
//! that process connects to Steam as the game, does one job, follows the downloads, reports
//! each step as a JSON line on stdout, and exits. Steam shows "playing RimWorld" only for
//! those few seconds.

use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum WorkerEvent {
    Ready,
    Error { message: String },
    /// The answer to a subscribe or unsubscribe request.
    Result { id: String, ok: bool, message: String },
    Progress { id: String, downloaded: u64, total: u64 },
    Installed { id: String, folder: String },
    /// Still downloading when the worker stopped waiting; Steam carries on by itself.
    Pending { id: String },
    /// One subscribed item, for `status`.
    Item { id: String, installed: bool, needs_update: bool, downloading: bool },
    Done,
}

// ---- Worker process ---------------------------------------------------------------------------

#[cfg(windows)]
pub fn worker_main(args: &[String]) -> i32 {
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::thread::sleep;
    use std::time::{Duration, Instant};
    use steamworks::{Client, ItemState, PublishedFileId};

    let emit = |e: WorkerEvent| {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", serde_json::to_string(&e).unwrap_or_default());
        let _ = out.flush();
    };
    let (Some(op), Some(app_id)) = (args.first(), args.get(1).and_then(|a| a.parse::<u32>().ok())) else {
        emit(WorkerEvent::Error { message: "usage: --steam-worker <op> <app id> [item ids]".into() });
        return 2;
    };
    let ids: Vec<u64> = args[2..].iter().filter_map(|a| a.parse().ok()).collect();

    let client = match Client::init_app(app_id) {
        Ok(c) => c,
        Err(e) => {
            emit(WorkerEvent::Error {
                message: format!("Could not connect to Steam ({e}). Make sure Steam is running and you are signed in."),
            });
            return 3;
        }
    };
    emit(WorkerEvent::Ready);
    let ugc = client.ugc();

    let wait_installed = |ids: &[u64]| {
        for &id in ids {
            ugc.download_item(PublishedFileId(id), true);
        }
        let started = Instant::now();
        let deadline = started + Duration::from_secs(20 * 60);
        let mut pending = ids.to_vec();
        let mut last_report = Instant::now();
        while !pending.is_empty() && Instant::now() < deadline {
            client.run_callbacks();
            pending.retain(|&id| {
                let s = ugc.item_state(PublishedFileId(id));
                let busy = s.intersects(ItemState::NEEDS_UPDATE | ItemState::DOWNLOADING | ItemState::DOWNLOAD_PENDING);
                // Give Steam a moment to register the request before trusting "installed".
                if s.contains(ItemState::INSTALLED) && !busy && started.elapsed() > Duration::from_millis(1500) {
                    let folder = ugc.item_install_info(PublishedFileId(id)).map(|i| i.folder).unwrap_or_default();
                    emit(WorkerEvent::Installed { id: id.to_string(), folder });
                    false
                } else {
                    true
                }
            });
            if last_report.elapsed() >= Duration::from_millis(400) {
                for &id in &pending {
                    if let Some((downloaded, total)) = ugc.item_download_info(PublishedFileId(id)) {
                        emit(WorkerEvent::Progress { id: id.to_string(), downloaded, total });
                    }
                }
                last_report = Instant::now();
            }
            sleep(Duration::from_millis(100));
        }
        for id in pending {
            emit(WorkerEvent::Pending { id: id.to_string() });
        }
    };

    match op.as_str() {
        "status" => {
            for id in ugc.subscribed_items(false) {
                let s = ugc.item_state(id);
                emit(WorkerEvent::Item {
                    id: id.0.to_string(),
                    installed: s.contains(ItemState::INSTALLED),
                    needs_update: s.contains(ItemState::NEEDS_UPDATE),
                    downloading: s.intersects(ItemState::DOWNLOADING | ItemState::DOWNLOAD_PENDING),
                });
            }
        }
        "subscribe" | "unsubscribe" => {
            type Answers = Arc<Mutex<Vec<(u64, Result<(), String>)>>>;
            let answers: Answers = Arc::default();
            for &id in &ids {
                let answers = answers.clone();
                let cb = move |r: Result<(), steamworks::SteamError>| {
                    answers.lock().unwrap().push((id, r.map_err(|e| e.to_string())));
                };
                if op == "subscribe" {
                    ugc.subscribe_item(PublishedFileId(id), cb);
                } else {
                    ugc.unsubscribe_item(PublishedFileId(id), cb);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            while answers.lock().unwrap().len() < ids.len() && Instant::now() < deadline {
                client.run_callbacks();
                sleep(Duration::from_millis(50));
            }
            let answers = answers.lock().unwrap().clone();
            let mut accepted = Vec::new();
            for &id in &ids {
                let (ok, message) = match answers.iter().find(|(i, _)| *i == id) {
                    Some((_, Ok(()))) => (true, String::new()),
                    Some((_, Err(e))) => (false, e.clone()),
                    None => (false, "Steam did not answer in time.".into()),
                };
                if ok {
                    accepted.push(id);
                }
                emit(WorkerEvent::Result { id: id.to_string(), ok, message });
            }
            if op == "subscribe" {
                wait_installed(&accepted);
            }
        }
        "update" => wait_installed(&ids),
        other => {
            emit(WorkerEvent::Error { message: format!("Unknown worker job {other}") });
            return 2;
        }
    }
    emit(WorkerEvent::Done);
    0
}

#[cfg(not(windows))]
pub fn worker_main(_args: &[String]) -> i32 {
    println!(
        "{}",
        serde_json::to_string(&WorkerEvent::Error { message: "Steam integration is only available on Windows for now.".into() })
            .unwrap_or_default()
    );
    2
}

// ---- App side ---------------------------------------------------------------------------------

static RUNNING: AtomicBool = AtomicBool::new(false);

struct RunningGuard;
impl Drop for RunningGuard {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Runs one worker job and returns everything it reported. `on_event` sees each event as it
/// arrives, for progress in the UI.
pub fn run(op: &str, app_id: u32, ids: &[String], mut on_event: impl FnMut(&WorkerEvent)) -> Res<Vec<WorkerEvent>> {
    if !cfg!(windows) {
        return Err("Steam integration is only available on Windows for now.".into());
    }
    if ids.iter().any(|id| id.is_empty() || !id.chars().all(|c| c.is_ascii_digit())) {
        return Err("Bad Workshop id".into());
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("Another Steam request is still running. Try again when it finishes.".into());
    }
    let _guard = RunningGuard;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !exe.with_file_name("steam_api64.dll").exists() {
        return Err("steam_api64.dll is missing next to the app, so it cannot talk to Steam. Reinstall the app.".into());
    }
    let mut cmd = Command::new(&exe);
    cmd.arg("--steam-worker").arg(op).arg(app_id.to_string()).args(ids);
    cmd.stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().ctx(|| "Could not start the Steam helper".into())?;
    let mut events = Vec::new();
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(e) = serde_json::from_str::<WorkerEvent>(&line) {
                on_event(&e);
                events.push(e);
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if let Some(WorkerEvent::Error { message }) = events.iter().find(|e| matches!(e, WorkerEvent::Error { .. })) {
        return Err(message.clone());
    }
    if !events.iter().any(|e| matches!(e, WorkerEvent::Done)) {
        return Err(format!("The Steam helper stopped unexpectedly ({status})."));
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_round_trip_as_json_lines() {
        let e = WorkerEvent::Item { id: "1".into(), installed: true, needs_update: false, downloading: false };
        let line = serde_json::to_string(&e).unwrap();
        assert_eq!(line, r#"{"event":"item","id":"1","installed":true,"needsUpdate":false,"downloading":false}"#);
        assert!(matches!(serde_json::from_str::<WorkerEvent>(r#"{"event":"done"}"#).unwrap(), WorkerEvent::Done));
    }

    #[test]
    fn rejects_bad_ids_before_starting_anything() {
        assert!(run("subscribe", 294100, &["12a".into()], |_| {}).is_err());
    }
}
