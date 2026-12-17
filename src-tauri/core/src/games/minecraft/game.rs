//! Where Minecraft and its launcher are, and what a profile runs: a Minecraft version and a mod
//! loader.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const CURSEFORGE_GAME: u32 = 432;
/// The Minecraft Launcher from the Microsoft Store or the Xbox app.
#[cfg(windows)]
const STORE_PACKAGE: &str = "Microsoft.4297127D64EC6_8wekyb3d8bbwe";
/// What the Store launcher, the older stand-alone launcher, the Mac launcher and a launcher the
/// user chose run as.
const LAUNCHER_PROCESSES: [&str; 4] = ["Minecraft.exe", "gamelaunchhelper.exe", "MinecraftLauncher.exe", "Minecraft.app"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "MinecraftSettings")]
pub struct Settings {
    /// Overrides the detected `.minecraft` folder. Empty means "detect".
    pub minecraft_dir: String,
    /// A launcher program to open instead of the one found. Empty means "detect".
    pub launcher_path: String,
    #[ts(optional = nullable)]
    pub active_profile: Option<String>,
    pub disabled_sources: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, rename = "MinecraftLoader")]
pub enum Loader {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    NeoForge,
    Forge,
}

impl Loader {
    pub fn name(self) -> &'static str {
        match self {
            Loader::Vanilla => "no mod loader",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::NeoForge => "NeoForge",
            Loader::Forge => "Forge",
        }
    }

    /// Modrinth's names of the loaders whose mods this one loads. Quilt loads Fabric mods.
    pub fn modrinth(self) -> &'static [&'static str] {
        match self {
            Loader::Vanilla => &[],
            Loader::Fabric => &["fabric"],
            Loader::Quilt => &["quilt", "fabric"],
            Loader::NeoForge => &["neoforge"],
            Loader::Forge => &["forge"],
        }
    }

    /// CurseForge's `modLoaderType`s of the loaders whose mods this one loads.
    pub fn curseforge(self) -> &'static [u8] {
        match self {
            Loader::Vanilla => &[],
            Loader::Forge => &[1],
            Loader::Fabric => &[4],
            Loader::Quilt => &[5, 4],
            Loader::NeoForge => &[6],
        }
    }

    /// Whether a mod made for `made_for` loads with this loader.
    pub fn loads(self, made_for: Loader) -> bool {
        self == made_for || (self == Loader::Quilt && made_for == Loader::Fabric)
    }
}

/// What a profile runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "MinecraftSetup")]
pub struct Setup {
    /// The Minecraft version, such as `1.21.4`.
    pub version: String,
    pub loader: Loader,
    /// None for the newest stable one.
    #[ts(optional = nullable)]
    pub loader_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "MinecraftLauncher")]
pub enum Launcher {
    /// The Microsoft Store or Xbox app launcher.
    Store,
    Program(String),
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "MinecraftEnv")]
pub struct Env {
    /// The launcher's `.minecraft` folder, with its installations and game versions.
    pub minecraft_dir: Option<String>,
    pub launcher: Option<Launcher>,
    /// What stops Strata from launching, in plain words.
    pub problems: Vec<String>,
}

impl Env {
    pub fn minecraft_dir(&self) -> Option<PathBuf> {
        self.minecraft_dir.as_deref().map(PathBuf::from)
    }
}

fn default_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(".minecraft"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/minecraft"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".minecraft"))
    }
}

fn find_launcher(s: &Settings) -> Option<Launcher> {
    if !s.launcher_path.trim().is_empty() {
        let p = Path::new(s.launcher_path.trim());
        return (p.is_file() || is_app(p)).then(|| Launcher::Program(p.display().to_string()));
    }
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        if local.as_ref().is_some_and(|l| l.join("Packages").join(STORE_PACKAGE).is_dir()) {
            return Some(Launcher::Store);
        }
        let classic = std::env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Minecraft Launcher").join("MinecraftLauncher.exe"));
        classic.filter(|p| p.is_file()).map(|p| Launcher::Program(p.display().to_string()))
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
        [Some(PathBuf::from("/Applications")), home].into_iter().flatten().map(|d| d.join("Minecraft.app")).find(|p| p.is_dir()).map(|p| Launcher::Program(p.display().to_string()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        None
    }
}

/// A macOS app bundle, which is a folder and is started with `open`.
fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "app") && p.is_dir()
}

pub fn detect(s: &Settings) -> Env {
    let chosen = Some(s.minecraft_dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = chosen.clone().or_else(default_dir);
    let launcher = find_launcher(s);
    let mut problems = Vec::new();
    match &dir {
        Some(d) if !d.is_dir() && chosen.is_some() => problems.push(format!("{} does not exist.", d.display())),
        Some(d) if !d.is_dir() => problems.push("The Minecraft Launcher has not been run yet: start it once and sign in.".into()),
        None => problems.push("Set the .minecraft folder in Settings.".into()),
        _ => {}
    }
    if launcher.is_none() {
        problems.push(if s.launcher_path.trim().is_empty() { "The Minecraft Launcher is not installed.".into() } else { format!("{} does not exist.", s.launcher_path.trim()) });
    }
    Env { minecraft_dir: dir.filter(|d| d.is_dir()).map(|d| d.display().to_string()), launcher, problems }
}

/// Whether a launcher is open, which would write over the installations Strata changes.
pub fn launcher_running(s: &Settings) -> bool {
    let chosen = Path::new(s.launcher_path.trim()).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let mut names: Vec<&str> = LAUNCHER_PROCESSES.to_vec();
    if !chosen.is_empty() {
        names.push(&chosen);
    }
    !crate::common::process::running(&names).is_empty()
}

/// Opens the launcher; the user picks the installation and presses Play there.
pub fn open_launcher(l: &Launcher) -> crate::util::Res<()> {
    match l {
        #[cfg(windows)]
        Launcher::Store => std::process::Command::new("explorer.exe").arg(format!(r"shell:AppsFolder\{STORE_PACKAGE}!Minecraft")).spawn().map(|_| ()),
        #[cfg(not(windows))]
        Launcher::Store => return Err("The Store launcher only runs on Windows.".into()),
        Launcher::Program(p) if is_app(Path::new(p)) => std::process::Command::new("open").arg("-a").arg(p).spawn().map(|_| ()),
        Launcher::Program(p) => std::process::Command::new(p).current_dir(Path::new(p).parent().unwrap_or(Path::new("."))).spawn().map(|_| ()),
    }
    .map_err(|e| format!("Could not open the Minecraft Launcher: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quilt_loads_fabric_mods_but_not_the_other_way() {
        assert!(Loader::Quilt.loads(Loader::Fabric));
        assert!(!Loader::Fabric.loads(Loader::Quilt));
        assert!(!Loader::NeoForge.loads(Loader::Forge));
        assert_eq!(serde_json::to_string(&Loader::NeoForge).unwrap(), "\"neoforge\"");
    }
}
