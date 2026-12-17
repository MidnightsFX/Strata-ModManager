use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use strata_core::common::ops::CHANGED_FILE;
use strata_core::context::Core;
use tauri::{AppHandle, Emitter, Manager};

/// strata-cli leaves its marker in the game's data folder after each change. Looking every second
/// is soon enough for someone coming back from a terminal, and it costs a handful of file stats.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let core = app.state::<Core>();
        let markers: Vec<(&str, PathBuf)> = core.games().iter().map(|g| (g.def().id, g.data_dir(&core).join(CHANGED_FILE))).collect();
        let stamp = |f: &PathBuf| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        let mut seen: Vec<Option<SystemTime>> = markers.iter().map(|(_, f)| stamp(f)).collect();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            for ((id, file), seen) in markers.iter().zip(seen.iter_mut()) {
                let now = stamp(file);
                if now != *seen {
                    *seen = now;
                    if let Ok(g) = core.games().get(id) {
                        g.reread(&core);
                    }
                    let _ = app.emit("profiles-changed", id);
                }
            }
        }
    });
}
