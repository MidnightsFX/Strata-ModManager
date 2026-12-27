//! Which of a game's processes are running. A running game holds its mods' DLLs open, and Steam
//! only brings a running game to the front instead of starting it with new arguments.

use super::loader::ModLoader;
use super::Def;
pub use crate::common::process::running;

pub fn game_running(def: &Def) -> bool {
    !running(&[def.exe]).is_empty()
}

pub fn server_running(def: &Def) -> bool {
    def.server.as_ref().is_some_and(|s| !running(&[s.exe]).is_empty())
}

/// Whether a game or server is running with this profile: the loader keeps the profile's log open
/// for as long as it runs, which is what this looks for.
pub fn profile_in_use(l: &ModLoader, profile_dir: &std::path::Path) -> bool {
    let log = profile_dir.join(l.root).join("LogOutput.log");
    if !log.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        match std::fs::OpenOptions::new().write(true).share_mode(0).open(&log) {
            Ok(_) => false,
            Err(e) => e.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Refuses to change a profile's files while a game or server runs with it.
pub fn ensure_profile_free(l: &ModLoader, profile_dir: &std::path::Path) -> crate::util::Res<()> {
    if profile_in_use(l, profile_dir) {
        return Err("The game is running with this profile. Close it first: the game keeps its mods' files open.".into());
    }
    Ok(())
}
