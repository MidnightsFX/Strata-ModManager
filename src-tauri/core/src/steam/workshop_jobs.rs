//! Getting Workshop items onto disk for a modpack: through the Steam client when it runs, else
//! with SteamCMD. Each item that cannot be had fails on its own.

use super::client::{self, WorkerEvent};
use super::{steamcmd, webapi};
use crate::common::mods::ProgressFn;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Fetch<'a> {
    pub app_id: u32,
    /// SteamCMD, used when Steam is not running and it is set up.
    pub steamcmd: Option<PathBuf>,
    /// Whether a folder SteamCMD downloaded holds a whole mod.
    pub complete: &'a dyn Fn(&Path) -> bool,
}

pub(crate) fn steam_running() -> bool {
    !crate::common::process::running(&["steam.exe"]).is_empty()
}

/// Gets `items` (id, name) onto disk. Returns why each item that did not arrive failed, by id.
pub fn get(f: &Fetch, items: &[(String, String)], progress: ProgressFn) -> HashMap<String, String> {
    let name: HashMap<&str, &str> = items.iter().map(|(i, n)| (i.as_str(), n.as_str())).collect();
    let mut failed = HashMap::new();
    let mut ids: Vec<String> = items.iter().map(|(i, _)| i.clone()).collect();
    if let Ok(details) = webapi::item_details(&ids) {
        for d in details {
            let why = match (d.found, d.app_id) {
                (false, _) => "it was removed from the Workshop or made private",
                (true, Some(a)) if a != f.app_id => "it is a Workshop item for another game",
                _ => continue,
            };
            failed.insert(d.id.clone(), why.to_string());
        }
        ids.retain(|i| !failed.contains_key(i));
    }
    if ids.is_empty() {
        return named(failed, &name);
    }
    let steamcmd = f.steamcmd.as_deref().filter(|e| e.is_file());
    let outcome = match (steam_running(), steamcmd) {
        (true, _) => through_steam(f.app_id, &ids, &name, progress),
        (false, Some(exe)) => through_steamcmd(f, exe, &ids, progress),
        (false, None) => Err("Steam is not running, and SteamCMD is not set up in Settings".to_string()),
    };
    match outcome {
        Ok(more) => failed.extend(more),
        Err(e) => failed.extend(ids.into_iter().map(|i| (i, e.clone()))),
    }
    named(failed, &name)
}

fn named(failed: HashMap<String, String>, name: &HashMap<&str, &str>) -> HashMap<String, String> {
    failed.into_iter().map(|(id, why)| (id.clone(), format!("{}: {why}", name.get(id.as_str()).copied().unwrap_or(&id)))).collect()
}

/// Subscribes and waits for Steam to download the items.
fn through_steam(app_id: u32, ids: &[String], name: &HashMap<&str, &str>, progress: ProgressFn) -> Result<HashMap<String, String>, String> {
    let events = client::run_queued("subscribe", app_id, ids, |e| {
        if let WorkerEvent::Progress { id, downloaded, total } = e {
            progress(name.get(id.as_str()).copied().unwrap_or(id), "download", *downloaded, Some(*total));
        }
    })?;
    Ok(ids.iter().filter_map(|id| Some((id.clone(), steam_failure(id, &events)?))).collect())
}

fn steam_failure(id: &str, events: &[WorkerEvent]) -> Option<String> {
    let mut answered = false;
    for e in events {
        match e {
            WorkerEvent::Result { id: i, ok: false, message } if i == id => return Some(format!("Steam refused it ({message})")),
            WorkerEvent::Result { id: i, .. } if i == id => answered = true,
            WorkerEvent::Installed { id: i, .. } if i == id => return None,
            WorkerEvent::Pending { id: i } if i == id => return Some("Steam is still downloading it".into()),
            _ => {}
        }
    }
    Some(if answered { "Steam did not download it" } else { "Steam did not answer" }.into())
}

fn through_steamcmd(f: &Fetch, exe: &Path, ids: &[String], progress: ProgressFn) -> Result<HashMap<String, String>, String> {
    progress("SteamCMD", "download", 0, None);
    let outcomes = steamcmd::download(exe, f.app_id, ids, f.complete, |_| {})?;
    let mut failed: HashMap<String, String> = ids.iter().map(|i| (i.clone(), "SteamCMD did not download it".to_string())).collect();
    for o in outcomes {
        if o.ok {
            failed.remove(&o.id);
        } else if let Some(why) = failed.get_mut(&o.id) {
            *why = format!("SteamCMD could not download it ({})", o.message);
        }
    }
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_item_fails_on_its_own() {
        let ev = |s: &str| serde_json::from_str::<WorkerEvent>(s).unwrap();
        let events = [
            ev(r#"{"event":"result","id":"1","ok":true,"message":""}"#),
            ev(r#"{"event":"result","id":"2","ok":false,"message":"Access denied"}"#),
            ev(r#"{"event":"result","id":"3","ok":true,"message":""}"#),
            ev(r#"{"event":"result","id":"4","ok":true,"message":""}"#),
            ev(r#"{"event":"installed","id":"1","folder":"x"}"#),
            ev(r#"{"event":"pending","id":"3"}"#),
            ev(r#"{"event":"done"}"#),
        ];
        let why: Vec<Option<String>> = ["1", "2", "3", "4", "5"].iter().map(|id| steam_failure(id, &events)).collect();
        assert_eq!(why[0], None);
        assert_eq!(why[1].as_deref(), Some("Steam refused it (Access denied)"));
        assert_eq!(why[2].as_deref(), Some("Steam is still downloading it"));
        assert_eq!(why[3].as_deref(), Some("Steam did not download it"));
        assert_eq!(why[4].as_deref(), Some("Steam did not answer"));
    }
}
