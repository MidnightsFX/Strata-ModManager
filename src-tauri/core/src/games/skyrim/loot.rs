//! LOOT, the load order tool that sorts plugins by its community masterlist. Strata runs it as a
//! program of its own and links none of it: it uses a LOOT the user has, or sets up its own copy
//! from LOOT's releases on GitHub, and starts it with `--auto-sort`, which sorts the game's
//! plugins.txt, saves it and quits.

use super::Edition;
use crate::util::{read_json, write_json, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use ts_rs::TS;

const RELEASES: &str = "https://api.github.com/repos/loot/loot/releases/latest";
const EXE: &str = "LOOT.exe";
const LOG: &str = "LOOTDebugLog.txt";

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "LootInfo")]
pub struct Info {
    pub path: Option<String>,
    pub installed: bool,
    /// The user chose this program, rather than the copy Strata sets up or one it found.
    pub chosen: bool,
    /// Strata set this copy up, so it can update it.
    pub own: bool,
    pub version: Option<String>,
    /// The Visual C++ runtime LOOT needs is on this PC.
    pub runtime: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Config {
    path: Option<String>,
}

fn config_path(root: &Path) -> PathBuf {
    root.join("loot.json")
}

pub fn own_dir(root: &Path) -> PathBuf {
    root.join("loot")
}

fn version_path(dir: &Path) -> PathBuf {
    dir.join(".strata-version")
}

/// A LOOT installed by its own installer.
fn installed_copy() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for key in [r"Software\LOOT", r"Software\WOW6432Node\LOOT"] {
                let loc = winreg::RegKey::predef(hive).open_subkey(key).ok().and_then(|k| k.get_value::<String, _>("Location").ok());
                if let Some(exe) = loc.map(|l| PathBuf::from(l).join(EXE)).filter(|p| p.is_file()) {
                    return Some(exe);
                }
            }
        }
    }
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|base| [PathBuf::from(&base).join("LOOT").join(EXE), PathBuf::from(&base).join("Programs").join("LOOT").join(EXE)])
        .find(|p| p.is_file())
}

/// The LOOT to run: the user's choice, Strata's own copy, or one installed on the PC.
pub fn exe(root: &Path) -> Option<PathBuf> {
    let cfg: Config = read_json(&config_path(root)).unwrap_or_default();
    if let Some(p) = cfg.path.filter(|p| !p.trim().is_empty()) {
        return Some(PathBuf::from(p));
    }
    Some(own_dir(root).join(EXE)).filter(|p| p.is_file()).or_else(installed_copy)
}

/// LOOT is built with Visual C++ 2022 and needs its runtime.
fn runtime_present() -> bool {
    let Some(windir) = std::env::var_os("WINDIR") else { return !cfg!(windows) };
    let sys = PathBuf::from(windir).join("System32");
    ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"].iter().all(|d| sys.join(d).is_file())
}

pub fn info(root: &Path) -> Info {
    let cfg: Config = read_json(&config_path(root)).unwrap_or_default();
    let exe = exe(root);
    let own = exe.as_ref().is_some_and(|e| e.starts_with(own_dir(root)));
    Info {
        installed: exe.as_ref().is_some_and(|e| e.is_file()),
        chosen: cfg.path.is_some_and(|p| !p.trim().is_empty()),
        own,
        version: if own { fs::read_to_string(version_path(&own_dir(root))).ok().map(|v| v.trim().to_string()) } else { None },
        path: exe.map(|e| e.display().to_string()),
        runtime: runtime_present(),
    }
}

/// Uses the LOOT at `path`, or with None the one Strata sets up or finds.
pub fn set_path(root: &Path, path: Option<String>) -> Res<Info> {
    let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    if let Some(p) = &path {
        if !Path::new(p).is_file() {
            return Err(format!("{p} is not a file."));
        }
    }
    write_json(&config_path(root), &Config { path })?;
    Ok(info(root))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Downloads LOOT's newest Windows release into Strata's own folder for it, replacing an older one.
pub fn setup(root: &Path, progress: impl FnMut(u64, Option<u64>)) -> Res<Info> {
    let release: Release = crate::net::get_json(RELEASES)?;
    let asset = release.assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with("-win64.7z")).ok_or_else(|| format!("LOOT {} has no Windows download.", release.tag_name))?;
    let archive = root.join("loot-download.7z");
    let unpacked = root.join("loot-unpack");
    let _ = fs::remove_dir_all(&unpacked);
    let result = (|| {
        crate::net::download(&asset.browser_download_url, &archive, progress)?;
        crate::archive::extract(&archive, &unpacked)?;
        let exe = crate::files::walk(&unpacked).into_iter().find(|f| f.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE))).ok_or("The LOOT download holds no LOOT.exe.")?;
        let folder = exe.parent().ok_or("The LOOT download holds no LOOT.exe.")?;
        fs::write(version_path(folder), &release.tag_name).ctx(|| "Could not note LOOT's version".to_string())?;
        let dest = own_dir(root);
        if dest.exists() {
            fs::remove_dir_all(&dest).ctx(|| format!("Could not replace {} (is LOOT running?)", dest.display()))?;
        }
        fs::rename(folder, &dest).ctx(|| format!("Could not move LOOT into {}", dest.display()))
    })();
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&unpacked);
    result?;
    Ok(info(root))
}

/// Windows' "a DLL was not found" exit status, which a missing Visual C++ runtime gives.
const DLL_NOT_FOUND: i32 = 0xC000_0135_u32 as i32;

/// Where Strata's own LOOT keeps its settings, masterlists and log, apart from any LOOT the user
/// runs themselves.
fn data_dir(root: &Path) -> PathBuf {
    root.join("loot-data")
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// LOOT's settings for Strata's own copy. The game's folders are the ones Strata found, so LOOT
/// sorts the plugins.txt Strata wrote, for any store's install. Both other keys keep LOOT from
/// waiting on a dialog: without `lastVersion` at its own version it opens its first-run tips, and
/// a sort that changes nothing says so in a message box.
fn own_settings(version: Option<&str>, edition: Edition, game_dir: &Path, local_dir: &Path) -> String {
    let mut s = String::from("useNoSortingChangesDialog = false\n");
    if let Some(v) = version {
        s.push_str(&format!("lastVersion = {}\n", toml_string(v)));
    }
    s.push('\n');
    let game = edition.loot_game();
    s.push_str(&format!(
        "[[games]]\nname = {}\ntype = {}\nfolder = {}\npath = {}\nlocal_path = {}\n",
        toml_string(&format!("TES V: {game}")),
        toml_string(game),
        toml_string(game),
        toml_string(&game_dir.display().to_string()),
        toml_string(&local_dir.display().to_string()),
    ));
    s
}

/// What stopped a run of LOOT from sorting, from the log it wrote since `since`: None when it
/// sorted, or when there is no such log to tell. LOOT exits normally either way, since with an
/// error showing it cancels the sort and waits for its window to be closed.
fn stopped_by(log: &Path, since: SystemTime) -> Option<String> {
    let fresh = fs::metadata(log).and_then(|m| m.modified()).is_ok_and(|t| t + Duration::from_secs(2) >= since);
    let text = fs::read_to_string(log).ok().filter(|_| fresh)?;
    if text.contains("Sorting operation complete") {
        return None;
    }
    let errors: Vec<&str> = text.lines().filter_map(|l| l.split_once("[error]: ").map(|(_, e)| e.trim())).take(3).collect();
    Some(if errors.is_empty() { "LOOT was closed before it sorted the plugins.".into() } else { format!("LOOT did not sort the plugins: {}", errors.join(" ")) })
}

/// Runs LOOT on the game folder: it reads the plugins in Data and the order in plugins.txt,
/// writes its sorted order back and quits. On an error it stays open to show it.
pub fn sort(root: &Path, exe: &Path, edition: Edition, game_dir: &Path, local_dir: &Path) -> Res<()> {
    if !exe.is_file() {
        return Err(format!("LOOT is not at {}. Set it up again in Settings.", exe.display()));
    }
    let mut cmd = std::process::Command::new(exe);
    let log = if exe.starts_with(own_dir(root)) {
        let data = data_dir(root);
        let version = fs::read_to_string(version_path(&own_dir(root))).ok();
        fs::create_dir_all(&data).ctx(|| format!("Could not create {}", data.display()))?;
        fs::write(data.join("settings.toml"), own_settings(version.as_deref().map(str::trim), edition, game_dir, local_dir)).ctx(|| "Could not write LOOT's settings".to_string())?;
        cmd.arg(format!("--loot-data-path={}", data.display()));
        Some(data.join(LOG))
    } else {
        std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("LOOT").join(LOG))
    };
    let since = SystemTime::now();
    let status = cmd
        .arg(format!("--game={}", edition.loot_game()))
        .arg(format!("--game-path={}", game_dir.display()))
        .arg("--auto-sort")
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .status()
        .map_err(|e| format!("LOOT could not be started: {e}"))?;
    match status.code() {
        Some(0) => log.and_then(|l| stopped_by(&l, since)).map_or(Ok(()), Err),
        Some(DLL_NOT_FOUND) => Err("LOOT could not start: it needs the Microsoft Visual C++ 2015–2022 Redistributable (x64). Install it from Microsoft and sort again.".into()),
        Some(code) => Err(format!("LOOT did not sort the plugins (it quit with code {code}). Its window or its log says why.")),
        None => Err("LOOT was stopped before it sorted the plugins.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_path_wins_and_must_exist() {
        let root = std::env::temp_dir().join(format!("strata-loot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(own_dir(&root)).unwrap();
        fs::write(own_dir(&root).join(EXE), "exe").unwrap();
        fs::write(version_path(&own_dir(&root)), "0.29.2").unwrap();
        let i = info(&root);
        assert!(i.installed && i.own && !i.chosen);
        assert_eq!(i.version.as_deref(), Some("0.29.2"));
        assert!(set_path(&root, Some(root.join("missing.exe").display().to_string())).is_err());
        let mine = root.join("mine.exe");
        fs::write(&mine, "exe").unwrap();
        let i = set_path(&root, Some(mine.display().to_string())).unwrap();
        assert!(i.chosen && !i.own && i.path.as_deref() == Some(&*mine.display().to_string()));
        assert!(set_path(&root, None).unwrap().own);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn own_settings_name_the_folders_strata_found() {
        let s = own_settings(Some("0.29.2"), Edition::Se, Path::new(r"D:\Games\Skyrim SE"), Path::new(r#"C:\Users\a"b\AppData\Local\Skyrim Special Edition"#));
        assert!(s.starts_with("useNoSortingChangesDialog = false\nlastVersion = \"0.29.2\"\n"));
        assert!(s.contains("type = \"Skyrim Special Edition\"\nfolder = \"Skyrim Special Edition\"\n"));
        assert!(s.contains(r#"path = "D:\\Games\\Skyrim SE""#));
        assert!(s.contains(r#"local_path = "C:\\Users\\a\"b\\AppData\\Local\\Skyrim Special Edition""#));
        assert!(!own_settings(None, Edition::Le, Path::new("g"), Path::new("l")).contains("lastVersion"));
    }

    #[test]
    fn the_log_tells_a_sort_from_one_an_error_stopped() {
        let dir = std::env::temp_dir().join(format!("strata-loot-log-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join(LOG);
        let since = SystemTime::now();
        assert_eq!(stopped_by(&log, since), None);
        fs::write(&log, "[10:14:11.681613] [info]: Initialising\n[10:14:11.909814] [error]: \"A.esp\" requires \"B.esm\", but it is missing.\n").unwrap();
        assert_eq!(stopped_by(&log, since).as_deref(), Some("LOOT did not sort the plugins: \"A.esp\" requires \"B.esm\", but it is missing."));
        fs::write(&log, "[info]: Beginning sorting operation.\n[info]: Sorting operation complete.\n").unwrap();
        assert_eq!(stopped_by(&log, since), None);
        fs::write(&log, "[info]: Initialising\n").unwrap();
        assert!(stopped_by(&log, since).unwrap().contains("closed before"));
        assert_eq!(stopped_by(&log, since + Duration::from_secs(60)), None, "a log from an earlier run says nothing");
        fs::remove_dir_all(&dir).unwrap();
    }
}
