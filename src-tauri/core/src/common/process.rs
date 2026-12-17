//! Starting and finding the programs of games and their servers.

use crate::util::Res;
use std::path::PathBuf;
use std::process::Command;

/// A program to start, with its arguments, folder and environment.
#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

impl LaunchPlan {
    pub fn command_line(&self) -> String {
        std::iter::once(self.program.display().to_string()).chain(self.args.iter().cloned()).map(|a| quote(&a)).collect::<Vec<_>>().join(" ")
    }

    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args).current_dir(&self.cwd);
        for (k, v) in &self.env {
            c.env(k, v);
        }
        c
    }

    /// Starts the program with its window hidden and returns its process id. Hidden rather than
    /// only windowless: a GUI program that opens a console of its own (an Unreal server with
    /// `-log`) then gets a hidden one, and that console is where Ctrl+C goes on stop.
    #[cfg(windows)]
    pub fn spawn_hidden(&self) -> Res<u32> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        use windows_sys::Win32::System::Threading::{CreateProcessW, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW};
        let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
        let program = wide(self.program.as_os_str());
        let mut line = wide(self.command_line().as_ref());
        let cwd = wide(self.cwd.as_os_str());
        let mut vars: std::collections::BTreeMap<String, (std::ffi::OsString, std::ffi::OsString)> =
            std::env::vars_os().map(|(k, v)| (k.to_string_lossy().to_uppercase(), (k, v))).collect();
        for (k, v) in &self.env {
            vars.insert(k.to_uppercase(), (k.into(), v.into()));
        }
        let mut env: Vec<u16> = vars.values().flat_map(|(k, v)| k.encode_wide().chain(['=' as u16]).chain(v.encode_wide()).chain([0])).collect();
        env.push(0);
        // SAFETY: every pointer is to a buffer that outlives the call, the structs are zeroed
        // with their size set as the API requires, and both returned handles are closed here.
        unsafe {
            // Ignoring Ctrl+C is inherited: if whatever started the app turned it off, the server
            // would ignore the Ctrl+C that stops it cleanly (a V Rising server did).
            SetConsoleCtrlHandler(None, 0);
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.dwFlags = STARTF_USESHOWWINDOW;
            si.wShowWindow = 0; // SW_HIDE
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let flags = CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
            if CreateProcessW(program.as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, flags, env.as_ptr().cast(), cwd.as_ptr(), &si, &mut pi) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            Ok(pi.dwProcessId)
        }
    }

    #[cfg(not(windows))]
    pub fn spawn_hidden(&self) -> Res<u32> {
        use std::process::Stdio;
        let mut c = self.command();
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Ok(c.spawn().map_err(|e| e.to_string())?.id())
    }
}

/// An argument quoted the way Windows programs split their command line back up.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
        } else {
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
            }
            slashes = 0;
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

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

/// On macOS a name can also be an app bundle (`RimWorldMac.app`): its program runs from inside it.
#[cfg(target_os = "macos")]
pub fn running(names: &[&str]) -> Vec<u32> {
    // There is no /proc; `ps` gives each process's program as a full path.
    let Ok(out) = Command::new("ps").args(["-axo", "pid=,comm="]).output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, program) = line.trim_start().split_once(' ')?;
            let path = std::path::Path::new(program.trim());
            let bundles = path.components().map(|c| c.as_os_str()).filter(|c| c.to_string_lossy().ends_with(".app"));
            let matches = path.file_name().into_iter().chain(bundles).any(|c| names.iter().any(|n| c.to_string_lossy().eq_ignore_ascii_case(n)));
            matches.then(|| pid.parse().ok()).flatten()
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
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

/// Whether the process `pid` still runs.
#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    // SAFETY: the handle is checked and closed here.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        running
    }
}

#[cfg(target_os = "macos")]
pub fn alive(pid: u32) -> bool {
    Command::new("kill").arg("-0").arg(pid.to_string()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// Ends a process at once (a server that would not stop when asked).
#[cfg(windows)]
pub fn kill(pid: u32) -> Res<()> {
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
pub fn kill(pid: u32) -> Res<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_arguments_as_windows_splits_them() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote(""), r#""""#);
        assert_eq!(quote("a b"), r#""a b""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(quote(r#"a\"b"#), r#""a\\\"b""#);
    }

    #[cfg(windows)]
    #[test]
    fn starts_hidden_with_its_arguments_and_environment() {
        let out = std::env::temp_dir().join(format!("strata-spawn-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let cmd = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
        let args = ["/d", "/c", "echo", "%STRATA_SPAWN_TEST%", "a b", ">"].map(String::from);
        let plan = LaunchPlan {
            program: cmd.into(),
            args: args.into_iter().chain([out.display().to_string()]).collect(),
            cwd: std::env::temp_dir(),
            env: vec![("STRATA_SPAWN_TEST".into(), "from Strata".into())],
        };
        assert!(plan.spawn_hidden().unwrap() > 0);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let text = loop {
            let text = std::fs::read_to_string(&out).unwrap_or_default();
            if !text.is_empty() || std::time::Instant::now() > until {
                break text;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let _ = std::fs::remove_file(&out);
        assert_eq!(text.trim_end(), r#"from Strata "a b""#);
    }
}
