//! Subscribing, unsubscribing and updating Workshop items through the Steam client, and asking
//! it which items an item requires.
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
use std::time::{Duration, Instant};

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
    /// The items one item requires, for `children`. Items Steam does not know are left out.
    Children { id: String, children: Vec<String> },
    Done,
}

// ---- Worker process ---------------------------------------------------------------------------

#[cfg(windows)]
pub fn worker_main(args: &[String]) -> i32 {
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::thread::sleep;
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
        "voteup" => {
            for &id in &ids {
                let (ok, message) = match cast_vote(id) {
                    Ok(()) => (true, String::new()),
                    Err(e) => (false, e),
                };
                emit(WorkerEvent::Result { id: id.to_string(), ok, message });
            }
        }
        "children" => {
            let answered = Arc::new(Mutex::new(0usize));
            let mut asked = 0;
            // Steam answers at most 50 items a query.
            for chunk in ids.chunks(50) {
                let Ok(query) = ugc.query_items(chunk.iter().map(|&i| PublishedFileId(i)).collect()) else { continue };
                asked += 1;
                let answered = answered.clone();
                query.include_children(true).fetch(move |r| {
                    if let Ok(results) = r {
                        for i in 0..results.returned_results() {
                            if let Some(item) = results.get(i) {
                                let children = results.get_children(i).unwrap_or_default().iter().map(|c| c.0.to_string()).collect();
                                emit(WorkerEvent::Children { id: item.published_file_id.0.to_string(), children });
                            }
                        }
                    }
                    *answered.lock().unwrap() += 1;
                });
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            while *answered.lock().unwrap() < asked && Instant::now() < deadline {
                client.run_callbacks();
                sleep(Duration::from_millis(50));
            }
        }
        other => {
            emit(WorkerEvent::Error { message: format!("Unknown worker job {other}") });
            return 2;
        }
    }
    emit(WorkerEvent::Done);
    0
}

/// The steamworks crate has no vote call, and its `run_callbacks` drops the answer to a call it
/// did not start, so this calls Steam directly and pumps the callbacks itself until the answer
/// comes.
#[cfg(windows)]
fn cast_vote(id: u64) -> Result<(), String> {
    use std::ffi::c_void;
    use std::thread::sleep;
    use steamworks::sys;
    unsafe {
        let pipe = sys::SteamAPI_GetHSteamPipe();
        let call = sys::SteamAPI_ISteamUGC_SetUserItemVote(sys::SteamAPI_SteamUGC_v021(), id, true);
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            sys::SteamAPI_ManualDispatch_RunFrame(pipe);
            let mut cb = std::mem::zeroed();
            let mut answer = None;
            while sys::SteamAPI_ManualDispatch_GetNextCallback(pipe, &mut cb) {
                if cb.m_iCallback == sys::SteamAPICallCompleted_t_k_iCallback as i32 {
                    let done = cb.m_pubParam.cast::<sys::SteamAPICallCompleted_t>().read_unaligned();
                    if { done.m_hAsyncCall } == call {
                        let mut result: sys::SetUserItemVoteResult_t = std::mem::zeroed();
                        let mut failed = false;
                        let got = sys::SteamAPI_ManualDispatch_GetAPICallResult(
                            pipe,
                            call,
                            (&mut result as *mut sys::SetUserItemVoteResult_t).cast::<c_void>(),
                            std::mem::size_of::<sys::SetUserItemVoteResult_t>() as i32,
                            sys::SetUserItemVoteResult_t_k_iCallback as i32,
                            &mut failed,
                        );
                        let code = result.m_eResult;
                        answer = Some(match code {
                            _ if !got || failed => Err("Steam could not be reached.".to_string()),
                            sys::EResult::k_EResultOK => Ok(()),
                            other => Err(format!("Steam refused the vote ({}).", format!("{other:?}").trim_start_matches("k_EResult"))),
                        });
                    }
                }
                sys::SteamAPI_ManualDispatch_FreeLastCallback(pipe);
            }
            if let Some(a) = answer {
                return a;
            }
            sleep(Duration::from_millis(50));
        }
        Err("Steam did not answer in time.".into())
    }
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
/// The program the worker runs in: the app itself. A test binary can't be the worker, so a test
/// uses the app built beside it.
fn worker_exe() -> Res<std::path::PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // A test runs from target/<profile>/deps, and the programs that answer `--steam-worker` sit
    // one folder up.
    #[cfg(test)]
    if let Some(app) = exe.parent().and_then(|d| d.parent()).and_then(|d| ["strata.exe", "strata-cli.exe"].iter().map(|n| d.join(n)).find(|p| p.is_file())) {
        return Ok(app);
    }
    Ok(exe)
}

pub fn run(op: &str, app_id: u32, ids: &[String], on_event: impl FnMut(&WorkerEvent)) -> Res<Vec<WorkerEvent>> {
    run_with(op, app_id, ids, Duration::ZERO, on_event)
}

/// Like [`run`], but waits up to ten minutes for a job already running to finish.
pub fn run_queued(op: &str, app_id: u32, ids: &[String], on_event: impl FnMut(&WorkerEvent)) -> Res<Vec<WorkerEvent>> {
    run_with(op, app_id, ids, Duration::from_secs(600), on_event)
}

fn run_with(op: &str, app_id: u32, ids: &[String], wait: Duration, mut on_event: impl FnMut(&WorkerEvent)) -> Res<Vec<WorkerEvent>> {
    if !cfg!(windows) {
        return Err("Steam integration is only available on Windows for now.".into());
    }
    if ids.iter().any(|id| id.is_empty() || !id.chars().all(|c| c.is_ascii_digit())) {
        return Err("Bad Workshop id".into());
    }
    let deadline = Instant::now() + wait;
    while RUNNING.swap(true, Ordering::SeqCst) {
        if Instant::now() >= deadline {
            return Err("Another Steam request is still running. Try again when it finishes.".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _guard = RunningGuard;

    let exe = worker_exe()?;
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

/// Votes a Workshop item up as the Steam user signed in.
pub fn vote_up(app_id: u32, id: &str) -> Res<()> {
    let events = run("voteup", app_id, &[id.to_string()], |_| {})?;
    match events.iter().find_map(|e| match e {
        WorkerEvent::Result { id: i, ok, message } if i == id => Some((*ok, message)),
        _ => None,
    }) {
        Some((true, _)) => Ok(()),
        Some((false, m)) => Err(m.clone()),
        None => Err("Steam did not answer.".into()),
    }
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
        let c = serde_json::from_str::<WorkerEvent>(r#"{"event":"children","id":"5","children":["6"]}"#).unwrap();
        assert!(matches!(c, WorkerEvent::Children { id, children } if id == "5" && children == ["6"]));
    }

    #[test]
    fn rejects_bad_ids_before_starting_anything() {
        assert!(run("subscribe", 294100, &["12a".into()], |_| {}).is_err());
    }
}
