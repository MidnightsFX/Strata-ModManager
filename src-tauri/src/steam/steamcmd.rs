//! Downloads Workshop items with SteamCMD, without a subscription, then links them into the
//! game's mod folder so the game sees them. Only games that allow anonymous Workshop downloads
//! (RimWorld does) can use it.

use crate::util::{Ctx, Res};
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ZIP_URL: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamCmdInfo {
    pub path: String,
    pub installed: bool,
}

pub fn exe_name() -> &'static str {
    if cfg!(windows) {
        "steamcmd.exe"
    } else {
        "steamcmd.sh"
    }
}

pub fn info(exe: &Path) -> SteamCmdInfo {
    SteamCmdInfo { path: exe.display().to_string(), installed: exe.is_file() }
}

/// Where SteamCMD puts a game's Workshop items.
pub fn content_dir(exe: &Path, app_id: u32) -> PathBuf {
    exe.parent()
        .unwrap_or(Path::new("."))
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join(app_id.to_string())
}

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// Downloads SteamCMD into `dir` and lets it update itself once.
pub fn install(dir: &Path, mut on_line: impl FnMut(&str)) -> Res<PathBuf> {
    if !cfg!(windows) {
        return Err("Installing SteamCMD automatically is only supported on Windows. Install it with your package manager and set its path in Settings.".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let zip = dir.join("steamcmd.zip");
    on_line("Downloading SteamCMD…");
    crate::steam::webapi::download_to(ZIP_URL, &zip)?;
    on_line("Unpacking…");
    let mut tar = Command::new("tar");
    tar.arg("-xf").arg(&zip).arg("-C").arg(dir);
    no_window(&mut tar);
    let status = tar.status().ctx(|| "Could not unpack steamcmd.zip".into())?;
    let _ = fs::remove_file(&zip);
    if !status.success() {
        return Err("Could not unpack steamcmd.zip".into());
    }
    let exe = dir.join(exe_name());
    on_line("SteamCMD is updating itself. The first run takes a minute…");
    run(&exe, &["+quit".to_string()], &mut on_line)?;
    Ok(exe)
}

fn run(exe: &Path, args: &[String], on_line: &mut impl FnMut(&str)) -> Res<Vec<String>> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    no_window(&mut cmd);
    let mut child = cmd.spawn().ctx(|| format!("Could not start {}", exe.display()))?;
    let mut lines = Vec::new();
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            let text = String::from_utf8_lossy(&line).trim().to_string();
            if !text.is_empty() {
                on_line(&text);
                lines.push(text);
            }
        }
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(lines)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadOutcome {
    pub id: String,
    pub ok: bool,
    pub message: String,
}

/// Downloads items and reports each one's result from SteamCMD's output. When SteamCMD reports
/// nothing for an item, `complete` says whether its folder holds a whole mod for the game.
pub fn download(exe: &Path, app_id: u32, ids: &[String], complete: impl Fn(&Path) -> bool, mut on_line: impl FnMut(&str)) -> Res<Vec<DownloadOutcome>> {
    if !exe.is_file() {
        return Err("SteamCMD is not installed. Set it up in Settings.".into());
    }
    let dir = exe.parent().unwrap_or(Path::new("."));
    let mut args = vec!["+force_install_dir".to_string(), dir.display().to_string(), "+login".into(), "anonymous".into()];
    for id in ids {
        args.extend(["+workshop_download_item".into(), app_id.to_string(), id.clone(), "validate".into()]);
    }
    args.push("+quit".into());
    let lines = run(exe, &args, &mut on_line)?;
    let content = content_dir(exe, app_id);
    Ok(ids
        .iter()
        .map(|id| {
            let ok_line = lines.iter().find(|l| l.contains("Success. Downloaded item") && l.contains(id.as_str()));
            let err_line = lines.iter().find(|l| l.contains("ERROR!") && l.contains(id.as_str()));
            let ok = ok_line.is_some() || (err_line.is_none() && complete(&content.join(id)));
            DownloadOutcome {
                id: id.clone(),
                ok,
                message: err_line.or(ok_line).cloned().unwrap_or_else(|| {
                    if ok {
                        "Downloaded".into()
                    } else {
                        "SteamCMD did not report a result".into()
                    }
                }),
            }
        })
        .collect())
}

/// Makes a downloaded item visible to the game as `<mods_dir>/<id>`.
pub fn link_into(mods_dir: &Path, item_dir: &Path, id: &str) -> Res<()> {
    let link = mods_dir.join(id);
    if link.exists() {
        return Ok(());
    }
    fs::create_dir_all(mods_dir).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        junction::create(item_dir, &link).ctx(|| format!("Could not link {} into the Mods folder", item_dir.display()))
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(item_dir, &link).ctx(|| format!("Could not link {} into the Mods folder", item_dir.display()))
    }
}
