//! Keeps changes to one game's profiles apart: within this program with a mutex, and between the
//! window and strata-cli with a lock on `<game data>/strata.lock`. strata-cli also leaves
//! `<game data>/changed` behind after each change, which an open window watches to reload.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const LOCK_FILE: &str = "strata.lock";
pub const CHANGED_FILE: &str = "changed";

type Waiting = Box<dyn Fn(&str, Duration) + Send + Sync>;

static WAITING: OnceLock<Waiting> = OnceLock::new();

/// Tells an open window that this program changed the game whose data folder is `dir`.
pub fn mark_changed(dir: &Path) {
    let _ = fs::write(dir.join(CHANGED_FILE), crate::util::now().to_string());
}

/// Called while another program holds a game's lock, with the game's id and how long this one
/// has waited, a few times a second until the lock is free.
pub fn on_waiting(f: impl Fn(&str, Duration) + Send + Sync + 'static) {
    let _ = WAITING.set(Box::new(f));
}

pub struct Ops {
    dir: PathBuf,
    held: Mutex<()>,
}

pub struct OpsGuard<'a> {
    _file: Option<File>,
    _held: MutexGuard<'a, ()>,
}

impl Ops {
    /// `dir` is the game's data folder.
    pub fn new(dir: &Path) -> Self {
        Ops { dir: dir.to_path_buf(), held: Mutex::new(()) }
    }

    /// Waits for every other change to the game, here and in other programs. Without a lock file
    /// (a read-only data folder) only this program's changes are kept apart.
    pub fn lock(&self) -> OpsGuard<'_> {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let _ = fs::create_dir_all(&self.dir);
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join(LOCK_FILE)).ok();
        if let Some(f) = &file {
            let start = Instant::now();
            while let Err(TryLockError::WouldBlock) = f.try_lock() {
                if let Some(tell) = WAITING.get() {
                    tell(&self.dir.file_name().unwrap_or_default().to_string_lossy(), start.elapsed());
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        OpsGuard { _file: file, _held: held }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const CHILD: &str = "STRATA_OPS_TEST_DIR";

    /// Run by `another_program_waits_for_the_lock` as the other program: holds the lock until
    /// told to stop.
    #[test]
    fn hold_the_lock_for_another_test() {
        let Ok(dir) = std::env::var(CHILD) else { return };
        let ops = Ops::new(Path::new(&dir));
        let _g = ops.lock();
        println!("LOCKED");
        while !Path::new(&dir).join("stop").exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn another_program_waits_for_the_lock() {
        let dir = std::env::temp_dir().join(format!("strata-ops-{}", std::process::id())).join("valheim");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "common::ops::tests::hold_the_lock_for_another_test", "--nocapture", "--test-threads=1"])
            .env(CHILD, &dir)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("LOCKED") {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "the other program ended without locking");
        }

        let waited: &'static Mutex<Vec<String>> = Box::leak(Box::default());
        on_waiting(|game, _| waited.lock().unwrap().push(game.to_string()));
        let stopper = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                fs::write(dir.join("stop"), "").unwrap();
            })
        };
        let start = Instant::now();
        let ops = Ops::new(&dir);
        drop(ops.lock());
        assert!(start.elapsed() >= Duration::from_millis(250), "the lock was taken while the other program held it");
        let waited = waited.lock().unwrap();
        assert!(!waited.is_empty() && waited.iter().all(|g| g == "valheim"), "{waited:?}");
        stopper.join().unwrap();
        assert!(child.wait().unwrap().success());
        assert!(!dir.join(CHANGED_FILE).exists(), "only strata-cli marks its changes");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }
}
