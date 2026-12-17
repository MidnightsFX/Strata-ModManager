//! The Windows installer runs `strata-cli --add-to-path` after installing and
//! `--remove-from-path` before uninstalling, so `strata-cli` works in any new terminal. NSIS cuts
//! strings at 1024 characters, which corrupts a long PATH, so the edit happens here instead.

use std::io;
use std::process::ExitCode;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ};
use winreg::{RegKey, RegValue};

pub fn run(add: bool) -> ExitCode {
    let done = std::env::current_exe().and_then(|exe| {
        let dir = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let env = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)?;
        edit(&env, &dir, add)
    });
    match done {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Could not change your PATH: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Adds `dir` to the `Path` value under `key`, or takes it out. The value keeps its type and the
/// %VARIABLES% in it, which reading it through the environment would expand for good.
fn edit(key: &RegKey, dir: &str, add: bool) -> io::Result<bool> {
    let (path, vtype) = match key.get_raw_value("Path") {
        Ok(v) if v.vtype == REG_SZ || v.vtype == REG_EXPAND_SZ => (decode(&v.bytes), v.vtype),
        Ok(_) => return Err(io::Error::other("Path is not text")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), REG_EXPAND_SZ),
        Err(e) => return Err(e),
    };
    let next = if add { with_dir(&path, dir) } else { without_dir(&path, dir) };
    match next {
        None => Ok(false),
        Some(p) if p.is_empty() => key.delete_value("Path").map(|_| true),
        Some(p) => key.set_raw_value("Path", &RegValue { bytes: encode(&p), vtype }).map(|_| true),
    }
}

fn same(entry: &str, dir: &str) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches('\\').to_lowercase();
    norm(entry) == norm(dir)
}

/// The PATH with `dir` at the end, or None when it is already there.
fn with_dir(path: &str, dir: &str) -> Option<String> {
    if path.split(';').any(|e| same(e, dir)) {
        return None;
    }
    let rest = path.trim_end_matches(';');
    Some(if rest.is_empty() { dir.to_string() } else { format!("{rest};{dir}") })
}

/// The PATH without `dir`, or None when it was not there.
fn without_dir(path: &str, dir: &str) -> Option<String> {
    let kept: Vec<&str> = path.split(';').filter(|e| !same(e, dir)).collect();
    (kept.len() != path.split(';').count()).then(|| kept.join(";"))
}

fn decode(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

fn encode(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = r"C:\Users\Someone\AppData\Local\Strata";

    #[test]
    fn adds_once_and_removes() {
        assert_eq!(with_dir("", DIR).as_deref(), Some(DIR));
        assert_eq!(with_dir(r"C:\a;", DIR), Some(format!(r"C:\a;{DIR}")));
        assert_eq!(with_dir(&format!(r"C:\a;{}\", DIR.to_uppercase()), DIR), None);
        assert_eq!(without_dir(&format!(r"%USERPROFILE%\bin;{DIR};C:\b"), DIR).as_deref(), Some(r"%USERPROFILE%\bin;C:\b"));
        assert_eq!(without_dir(r"C:\a;C:\b", DIR), None);
        assert_eq!(without_dir(DIR, DIR).as_deref(), Some(""));
    }

    #[test]
    fn keeps_the_value_type_and_variables() {
        let name = format!(r"Software\strata-cli-test-{}", std::process::id());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(&name).unwrap();
        let before = r"%USERPROFILE%\bin;C:\tools";
        key.set_raw_value("Path", &RegValue { bytes: encode(before), vtype: REG_EXPAND_SZ }).unwrap();

        assert!(edit(&key, DIR, true).unwrap());
        assert!(!edit(&key, DIR, true).unwrap(), "added once");
        let v = key.get_raw_value("Path").unwrap();
        assert_eq!(v.vtype, REG_EXPAND_SZ);
        assert_eq!(decode(&v.bytes), format!("{before};{DIR}"));
        assert!(edit(&key, DIR, false).unwrap());
        assert_eq!(decode(&key.get_raw_value("Path").unwrap().bytes), before);

        key.delete_value("Path").unwrap();
        assert!(edit(&key, DIR, true).unwrap());
        assert_eq!(key.get_raw_value("Path").unwrap().vtype, REG_EXPAND_SZ);
        assert!(edit(&key, DIR, false).unwrap());
        assert!(key.get_raw_value("Path").is_err(), "a Path made only for Strata goes again");
        hkcu.delete_subkey_all(&name).unwrap();
    }
}
