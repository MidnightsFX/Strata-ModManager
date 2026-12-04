//! Where Valheim and its dedicated server live, and the command lines that start them with a
//! profile's BepInEx.

use super::settings::VSettings;
use crate::steam::library;
use crate::util::{split_args, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const APP_ID: u32 = 892970;
pub const SERVER_APP_ID: u32 = 896660;
/// Valheim on Nexus Mods.
pub const NEXUS_DOMAIN: &str = "valheim";
pub const NEXUS_GAME_ID: u64 = 3667;

#[cfg(windows)]
pub const EXE: &str = "valheim.exe";
#[cfg(not(windows))]
pub const EXE: &str = "valheim.x86_64";
#[cfg(windows)]
pub const SERVER_EXE: &str = "valheim_server.exe";
#[cfg(not(windows))]
pub const SERVER_EXE: &str = "valheim_server.x86_64";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VEnv {
    pub steam_root: Option<String>,
    pub game_dir: Option<String>,
    pub exe: Option<String>,
    pub server_dir: Option<String>,
    pub server_exe: Option<String>,
    /// Things the user should fix in Settings.
    pub problems: Vec<String>,
}

fn configured(dir: &Option<String>) -> Option<PathBuf> {
    dir.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()).map(PathBuf::from)
}

pub fn detect(s: &VSettings) -> VEnv {
    let mut env = VEnv { steam_root: library::steam_root().map(|p| p.display().to_string()), ..Default::default() };
    let game = configured(&s.game_dir).or_else(|| library::find_app(APP_ID, "Valheim").map(|a| a.install_dir));
    match game {
        Some(dir) if dir.join(EXE).is_file() => {
            env.exe = Some(dir.join(EXE).display().to_string());
            env.game_dir = Some(dir.display().to_string());
        }
        Some(dir) => env.problems.push(format!("{} has no {EXE}. Check the game folder in Settings.", dir.display())),
        None => env.problems.push("Valheim was not found. Set its folder in Settings.".into()),
    }
    let server = configured(&s.server_dir).or_else(|| library::find_app(SERVER_APP_ID, "Valheim dedicated server").map(|a| a.install_dir));
    if let Some(dir) = server.filter(|d| d.join(SERVER_EXE).is_file()) {
        env.server_exe = Some(dir.join(SERVER_EXE).display().to_string());
        env.server_dir = Some(dir.display().to_string());
    }
    env
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LaunchMode {
    /// Through `steam.exe -applaunch`, like starting it from the library.
    Steam,
    /// The game's own exe, started by the app.
    Direct,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WindowMode {
    /// Whatever the game last used.
    Default,
    Fullscreen,
    Borderless,
    Windowed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Graphics {
    Default,
    Vulkan,
    D3d11,
    D3d12,
}

/// Launch options. In a profile, a field left out inherits the game's default from Settings;
/// `extraArgs` of both are used, the defaults first.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchOptions {
    pub mode: Option<LaunchMode>,
    pub console: Option<bool>,
    pub window_mode: Option<WindowMode>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub monitor: Option<u32>,
    pub graphics: Option<Graphics>,
    /// `ip:port` to join right away.
    pub connect: Option<String>,
    pub password: Option<String>,
    pub extra_args: Option<String>,
}

impl LaunchOptions {
    /// This profile's options on top of the game's defaults.
    pub fn over(&self, d: &LaunchOptions) -> LaunchOptions {
        let extra = [d.extra_args.as_deref(), self.extra_args.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        LaunchOptions {
            mode: self.mode.or(d.mode),
            console: self.console.or(d.console),
            window_mode: self.window_mode.or(d.window_mode),
            width: self.width.or(d.width),
            height: self.height.or(d.height),
            monitor: self.monitor.or(d.monitor),
            graphics: self.graphics.or(d.graphics),
            connect: self.connect.clone().or_else(|| d.connect.clone()),
            password: self.password.clone().or_else(|| d.password.clone()),
            extra_args: (!extra.is_empty()).then_some(extra),
        }
    }

    /// Direct unless chosen otherwise. A game Steam starts runs in Steam's view of the disk, not
    /// the app's: when the app runs inside an app package (started from an MSIX app such as
    /// Claude's desktop app), its AppData is virtualized, so Steam passes the Doorstop arguments
    /// but the game cannot see the profile they point at and starts without mods.
    pub fn mode(&self) -> LaunchMode {
        self.mode.unwrap_or(LaunchMode::Direct)
    }

    /// The game's own arguments (Valheim's and Unity's).
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        let mut push = |v: &[&str]| a.extend(v.iter().map(|s| s.to_string()));
        if self.console == Some(true) {
            push(&["-console"]);
        }
        match self.window_mode {
            Some(WindowMode::Fullscreen) => push(&["-screen-fullscreen", "1", "-window-mode", "exclusive"]),
            Some(WindowMode::Borderless) => push(&["-screen-fullscreen", "1", "-window-mode", "borderless"]),
            Some(WindowMode::Windowed) => push(&["-screen-fullscreen", "0"]),
            Some(WindowMode::Default) | None => {}
        }
        match self.graphics {
            Some(Graphics::Vulkan) => push(&["-force-vulkan"]),
            Some(Graphics::D3d11) => push(&["-force-d3d11"]),
            Some(Graphics::D3d12) => push(&["-force-d3d12"]),
            Some(Graphics::Default) | None => {}
        }
        for (flag, v) in [("-screen-width", self.width), ("-screen-height", self.height), ("-monitor", self.monitor)] {
            if let Some(v) = v.filter(|v| *v > 0) {
                a.push(flag.into());
                a.push(v.to_string());
            }
        }
        if let Some(c) = self.connect.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            a.push("+connect".into());
            a.push(c.into());
            if let Some(p) = self.password.as_deref().filter(|p| !p.is_empty()) {
                a.push("-password".into());
                a.push(p.into());
            }
        }
        if let Some(x) = &self.extra_args {
            a.extend(split_args(x));
        }
        a
    }
}

/// The Doorstop major version of a profile's BepInEx: `.doorstop_version` holds it, older packs
/// only have a `doorstop_config.ini` whose section name tells.
pub fn doorstop_major(profile_dir: &Path) -> u32 {
    if let Ok(v) = fs::read_to_string(profile_dir.join(".doorstop_version")) {
        if let Some(n) = v.trim_start_matches('\u{feff}').trim().split('.').next().and_then(|n| n.parse().ok()) {
            return n;
        }
    }
    match fs::read_to_string(profile_dir.join("doorstop_config.ini")) {
        Ok(ini) if ini.contains("[UnityDoorstop]") => 3,
        _ => 4,
    }
}

/// The preloader a profile's BepInEx starts from.
pub fn preloader(profile_dir: &Path) -> PathBuf {
    profile_dir.join("BepInEx").join("core").join("BepInEx.Preloader.dll")
}

/// Doorstop's command-line switches: load BepInEx from `preloader`, or (None) do not load it.
pub fn doorstop_args(major: u32, preloader: Option<&Path>) -> Vec<String> {
    let (enable, target) = if major >= 4 {
        ("--doorstop-enabled", "--doorstop-target-assembly")
    } else {
        ("--doorstop-enable", "--doorstop-target")
    };
    match preloader {
        Some(p) => vec![enable.into(), "true".into(), target.into(), p.display().to_string()],
        None => vec![enable.into(), "false".into()],
    }
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

impl LaunchPlan {
    /// Starts the game through Steam (`mode` Steam) or directly.
    pub fn client(mode: LaunchMode, steam_root: Option<&Path>, game_dir: &Path, doorstop: Vec<String>, args: Vec<String>) -> Res<LaunchPlan> {
        match mode {
            LaunchMode::Steam => {
                let root = steam_root.ok_or("Steam was not found, so the game can only be started directly (Launch options → Mode).")?;
                let steam = root.join(if cfg!(windows) { "steam.exe" } else { "steam" });
                let mut all = vec!["-applaunch".to_string(), APP_ID.to_string()];
                all.extend(doorstop);
                all.extend(args);
                Ok(LaunchPlan { program: steam, args: all, cwd: root.to_path_buf(), env: vec![] })
            }
            LaunchMode::Direct => {
                let mut all = doorstop;
                all.extend(args);
                Ok(LaunchPlan {
                    program: game_dir.join(EXE),
                    args: all,
                    cwd: game_dir.to_path_buf(),
                    // Without it, the game restarts itself through Steam and loses the arguments.
                    env: vec![("SteamAppId".into(), APP_ID.to_string())],
                })
            }
        }
    }

    pub fn command_line(&self) -> String {
        let quote = |s: &str| if s.is_empty() || s.contains(' ') { format!("\"{s}\"") } else { s.to_string() };
        std::iter::once(quote(&self.program.display().to_string()))
            .chain(self.args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args).current_dir(&self.cwd);
        for (k, v) in &self.env {
            c.env(k, v);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doorstop_switches_match_each_version() {
        let p = Path::new(r"C:\p\BepInEx\core\BepInEx.Preloader.dll");
        assert_eq!(doorstop_args(4, Some(p)), ["--doorstop-enabled", "true", "--doorstop-target-assembly", r"C:\p\BepInEx\core\BepInEx.Preloader.dll"]);
        assert_eq!(doorstop_args(3, Some(p)), ["--doorstop-enable", "true", "--doorstop-target", r"C:\p\BepInEx\core\BepInEx.Preloader.dll"]);
        assert_eq!(doorstop_args(4, None), ["--doorstop-enabled", "false"]);
        assert_eq!(doorstop_args(3, None), ["--doorstop-enable", "false"]);
    }

    #[test]
    fn doorstop_version_from_files() {
        let dir = std::env::temp_dir().join(format!("strata-doorstop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("doorstop_config.ini"), "[UnityDoorstop]\nenabled=true\n").unwrap();
        assert_eq!(doorstop_major(&dir), 3);
        fs::write(dir.join(".doorstop_version"), "4.6.0").unwrap();
        assert_eq!(doorstop_major(&dir), 4);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn profile_options_override_defaults_field_by_field() {
        let d = LaunchOptions { console: Some(true), width: Some(1920), extra_args: Some("-a".into()), ..Default::default() };
        let p = LaunchOptions { console: Some(false), window_mode: Some(WindowMode::Windowed), extra_args: Some("-b \"x y\"".into()), ..Default::default() };
        let o = p.over(&d);
        assert_eq!(o.mode(), LaunchMode::Direct);
        assert_eq!(o.console, Some(false));
        assert_eq!(o.width, Some(1920));
        assert_eq!(o.args(), ["-screen-fullscreen", "0", "-screen-width", "1920", "-a", "-b", "x y"]);
    }

    #[test]
    fn join_arguments() {
        let o = LaunchOptions { connect: Some("127.0.0.1:2456".into()), password: Some("secret1".into()), ..Default::default() };
        assert_eq!(o.args(), ["+connect", "127.0.0.1:2456", "-password", "secret1"]);
        let o = LaunchOptions { password: Some("secret1".into()), ..Default::default() };
        assert!(o.args().is_empty());
    }

    #[test]
    fn steam_and_direct_plans() {
        let ds = doorstop_args(4, Some(Path::new(r"C:\p\pre.dll")));
        let plan = LaunchPlan::client(LaunchMode::Steam, Some(Path::new(r"C:\Steam")), Path::new(r"C:\G"), ds.clone(), vec!["-console".into()]).unwrap();
        assert_eq!(plan.args[..2], ["-applaunch", "892970"]);
        assert_eq!(plan.args.last().unwrap(), "-console");
        let plan = LaunchPlan::client(LaunchMode::Direct, None, Path::new(r"C:\G"), ds, vec![]).unwrap();
        assert!(plan.program.ends_with(EXE));
        assert_eq!(plan.env, [("SteamAppId".to_string(), "892970".to_string())]);
        assert!(LaunchPlan::client(LaunchMode::Steam, None, Path::new(r"C:\G"), vec![], vec![]).is_err());
    }
}
