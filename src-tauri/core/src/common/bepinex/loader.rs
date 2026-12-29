//! What sets a mod loader apart: its folders in a profile, how a game is told to load them, and
//! what its log says.

use super::game::{doorstop_args, doorstop_major, preloader};
use super::logs;
use crate::common::trouble::Parser;
use crate::sources::resolve;
use std::path::Path;

pub struct ModLoader {
    pub name: &'static str,
    /// The packages that are the loader itself, in each game's Thunderstore community.
    pub packages: &'static [&'static str],
    /// A path in such a package: what is next to its first folder or file goes to a profile's root.
    pub marker: &'static str,
    /// The loader's folder in a profile.
    pub root: &'static str,
    /// Folders in `root` where every mod has a folder named after its package.
    pub routes: &'static [&'static str],
    /// The ones that hold the mods themselves, where mods put there by hand are looked for.
    pub mod_routes: &'static [&'static str],
    /// Folders in those that the loader makes itself.
    pub own_mods: &'static [&'static str],
    /// A route, and a folder in a mod's folder there that stays when the mod is removed.
    pub keep: Option<(&'static str, &'static str)>,
    /// Where the loader and its mods keep their settings files, in a profile.
    pub config_dir: &'static str,
    pub mods: Mods,
    /// What an import of another manager's profile does not copy: caches (rebuilt on the next
    /// start, often hundreds of MB) and old logs, as lowercase starts of paths in `root`.
    pub leftovers: &'static [&'static str],
    /// The setting that shows the loader's console window: file in `config_dir`, section, key.
    pub console: (&'static str, &'static str, &'static str),
    pub log_label: &'static str,
    /// What the name of a second copy's log has before its number.
    pub second_log: &'static str,
    pub parse: Parser,
    /// Whether a profile has a working loader (by its files, so profiles copied from other
    /// managers count too).
    pub present: fn(&Path) -> bool,
    /// More about a profile's loader, for the Mods page.
    pub detail: fn(&Path) -> Option<String>,
    /// The switches that start the game with the mods of a profile's folder, or with none.
    pub args: fn(&Path, bool) -> Vec<String>,
    /// What the game's folder has when the loader was also installed there by hand.
    pub own: &'static str,
}

/// What a loader loads as a mod.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mods {
    /// Every DLL, whatever its folder is called.
    Dlls,
    /// A folder's `main.lua`, and only if the folder is named `Owner-Name`.
    Lua,
}

impl Mods {
    /// Whether a file (by its lowercase name) makes the folder it is in a mod.
    pub fn is_mod(self, name: &str) -> bool {
        match self {
            Mods::Dlls => name.ends_with(".dll"),
            Mods::Lua => name == "main.lua",
        }
    }

    /// What a settings file has before the id of the mod that made it: for DLLs the GUID in the
    /// DLL, for Lua the mod's folder.
    pub fn owner_line(self) -> &'static str {
        match self {
            Mods::Dlls => "## Plugin GUID:",
            Mods::Lua => "## Settings file was created by plugin",
        }
    }
}

impl ModLoader {
    pub fn is_loader(&self, full_name: &str) -> bool {
        self.packages.iter().any(|l| l.eq_ignore_ascii_case(full_name))
    }

    /// The loader as the dependency resolver sees it, present or not.
    pub fn resolver(&self, present: bool) -> resolve::Loader<'static> {
        resolve::Loader { names: self.packages, present }
    }

    pub fn missing(&self) -> String {
        format!("{} is not installed in this profile. Install it on the Mods page first.", self.name)
    }
}

pub static BEPINEX: ModLoader = ModLoader {
    name: "BepInEx",
    packages: &["denikson-BepInExPack_Valheim", "1F31A-BepInEx_Valheim_Full", "BepInEx-BepInExPack_V_Rising"],
    marker: "bepinex/core/",
    root: "BepInEx",
    // `SlimVML` is Valheim's.
    routes: &["plugins", "patchers", "core", "monomod", "SlimVML"],
    mod_routes: &["plugins", "patchers"],
    own_mods: &[],
    keep: None,
    config_dir: "BepInEx/config/",
    mods: Mods::Dlls,
    leftovers: &["cache/", "dumpedassemblies/", "logoutput", "errorlog"],
    console: ("BepInEx.cfg", "Logging.Console", "Enabled"),
    log_label: "BepInEx log",
    second_log: "LogOutput.log.",
    parse: logs::parse,
    present: |dir| {
        let doorstop = !cfg!(windows) || dir.join("winhttp.dll").is_file();
        doorstop && preloader(dir).is_file() && dir.join("doorstop_config.ini").is_file()
    },
    detail: |dir| Some(format!("Doorstop {}", doorstop_major(dir))),
    args: |dir, load| doorstop_args(doorstop_major(dir), load.then_some(dir)),
    own: "BepInEx/core",
};
