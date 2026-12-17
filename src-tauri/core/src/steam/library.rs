//! Finds Steam, its library folders, a game's install folder and its Workshop content.

use super::vdf;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The Steam client's install folder.
pub fn steam_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        let from_reg = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .and_then(|k| k.get_value::<String, _>("SteamPath"))
            .or_else(|_| {
                RegKey::predef(HKEY_LOCAL_MACHINE)
                    .open_subkey(r"SOFTWARE\WOW6432Node\Valve\Steam")
                    .and_then(|k| k.get_value::<String, _>("InstallPath"))
            });
        if let Ok(p) = from_reg {
            let p = PathBuf::from(p.replace('/', "\\"));
            if p.exists() {
                return Some(p);
            }
        }
        let fallback = PathBuf::from(r"C:\Program Files (x86)\Steam");
        fallback.exists().then_some(fallback)
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "Library/Application Support/Steam",
        ]
        .iter()
        .map(|p| home.join(p))
        .find(|p| p.join("steamapps").exists())
    }
}

/// Every Steam library folder, the main one first.
pub fn library_folders(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
    if let Some(doc) = fs::read_to_string(&vdf_path).ok().and_then(|t| vdf::parse(&t).ok()) {
        if let Some(lf) = doc.get("libraryfolders") {
            for (_, entry) in lf.entries() {
                if let Some(p) = entry.str("path") {
                    let p = PathBuf::from(p);
                    if !libs.iter().any(|l| same_path(l, &p)) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    libs
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

pub struct AppLocation {
    pub library: PathBuf,
    pub install_dir: PathBuf,
}

/// Finds where a Steam app is installed by reading each library's app manifest.
pub fn find_app(app_id: u32, fallback_dir_name: &str) -> Option<AppLocation> {
    let root = steam_root()?;
    for lib in library_folders(&root) {
        let steamapps = lib.join("steamapps");
        let manifest = steamapps.join(format!("appmanifest_{app_id}.acf"));
        if let Some(doc) = fs::read_to_string(&manifest).ok().and_then(|t| vdf::parse(&t).ok()) {
            let dir_name = doc
                .get("AppState")
                .and_then(|s| s.str("installdir"))
                .unwrap_or(fallback_dir_name)
                .to_string();
            let install_dir = steamapps.join("common").join(dir_name);
            if install_dir.exists() {
                return Some(AppLocation { library: lib, install_dir });
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct InstalledItem {
    pub size: Option<u64>,
    pub time_updated: Option<i64>,
}

/// Reads `appworkshop_<appid>.acf`: what Steam has downloaded and when each item was last updated.
pub fn workshop_manifest(library: &Path, app_id: u32) -> HashMap<String, InstalledItem> {
    let path = library.join("steamapps").join("workshop").join(format!("appworkshop_{app_id}.acf"));
    let mut out = HashMap::new();
    let Some(doc) = fs::read_to_string(&path).ok().and_then(|t| vdf::parse(&t).ok()) else {
        return out;
    };
    if let Some(items) = doc.get("AppWorkshop").and_then(|a| a.get("WorkshopItemsInstalled")) {
        for (id, item) in items.entries() {
            out.insert(
                id.clone(),
                InstalledItem {
                    size: item.str("size").and_then(|s| s.parse().ok()),
                    time_updated: item.str("timeupdated").and_then(|s| s.parse().ok()),
                },
            );
        }
    }
    out
}
