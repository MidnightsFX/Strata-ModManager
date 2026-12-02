//! Which game processes are running. A running game holds its mods' DLLs open, and Steam only
//! brings a running game to the front instead of starting it with new arguments.

/// Process ids of running programs whose file name is one of `names` (case-insensitive).
#[cfg(windows)]
pub fn running(names: &[&str]) -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls on a snapshot handle owned and closed here; the entry struct is
    // initialised with its size as the API requires.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if names.iter().any(|n| n.eq_ignore_ascii_case(&exe)) {
                out.push(entry.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn running(names: &[&str]) -> Vec<u32> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            if let Ok(comm) = std::fs::read_to_string(e.path().join("comm")) {
                if names.iter().any(|n| n.eq_ignore_ascii_case(comm.trim())) {
                    out.push(pid);
                }
            }
        }
    }
    out
}

pub fn game_running() -> bool {
    !running(&[super::game::EXE]).is_empty()
}

pub fn server_running() -> bool {
    !running(&[super::game::SERVER_EXE]).is_empty()
}

/// Whether a game or server is running with this profile: BepInEx keeps the profile's log open
/// for as long as it runs, which is what this looks for.
pub fn profile_in_use(profile_dir: &std::path::Path) -> bool {
    let log = profile_dir.join("BepInEx").join("LogOutput.log");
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
pub fn ensure_profile_free(profile_dir: &std::path::Path) -> crate::util::Res<()> {
    if profile_in_use(profile_dir) {
        return Err("Valheim is running with this profile. Close it first: the game keeps its mods' files open.".into());
    }
    Ok(())
}

/// Ends a process at once (a server that would not stop when asked).
#[cfg(windows)]
pub fn kill(pid: u32) -> crate::util::Res<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: the handle is checked and closed here.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return Err(format!("Could not open process {pid}"));
        }
        let ok = TerminateProcess(h, 1);
        CloseHandle(h);
        if ok == 0 {
            return Err(format!("Could not stop process {pid}"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn kill(pid: u32) -> crate::util::Res<()> {
    let ok = std::process::Command::new("kill").arg("-9").arg(pid.to_string()).status().map_err(|e| e.to_string())?.success();
    ok.then_some(()).ok_or_else(|| format!("Could not stop process {pid}"))
}

/// The `--send-ctrl-c <pid>` helper: a process can only send Ctrl+C to a console it is attached
/// to, so the app starts itself to attach to the server's hidden console. Exit code 0 on success.
#[cfg(windows)]
pub fn send_ctrl_c(pid: u32) -> i32 {
    use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_C_EVENT};
    // SAFETY: plain console calls; this short-lived process ignores the Ctrl+C it sends itself.
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return 2;
        }
        SetConsoleCtrlHandler(None, 1);
        let ok = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        FreeConsole();
        if ok == 0 {
            3
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
pub fn send_ctrl_c(pid: u32) -> i32 {
    match std::process::Command::new("kill").arg("-INT").arg(pid.to_string()).status() {
        Ok(s) if s.success() => 0,
        _ => 3,
    }
}
