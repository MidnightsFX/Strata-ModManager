//! Where a package's files go in a profile: the Thunderstore install rules r2modman and Gale
//! use for BepInEx games, so profiles stay interchangeable with theirs.
//!
//! A mod owns the folder `BepInEx/<route>/<Owner-Name>/` of every route it puts files in, so
//! removing or disabling it also covers files it wrote there at runtime. Config files are
//! copied once and left alone. Only the mod loader puts files elsewhere, and those are listed.

use crate::files::{is_disabled_name, place, prune_empty, rel, walk};
use super::profile::InstalledMod;
use crate::sources::packages::CACHE_MARK;
use crate::sources::resolve::Loader;
use crate::util::{Ctx, Res};
use std::fs;
use std::path::{Path, PathBuf};

/// Packages that are BepInEx itself, in each game's Thunderstore community.
pub const LOADERS: [&str; 3] = ["denikson-BepInExPack_Valheim", "1F31A-BepInEx_Valheim_Full", "BepInEx-BepInExPack_V_Rising"];

/// Routes whose files go into a folder named after the package. `SlimVML` is Valheim's.
pub const SUBDIR_ROUTES: [&str; 5] = ["plugins", "patchers", "core", "monomod", "SlimVML"];

/// Where BepInEx and its mods keep their settings files, in a profile.
pub const CONFIG_DIR: &str = "BepInEx/config/";

/// Files at a package's root that describe it rather than belong to the mod loader.
const PACKAGE_META: [&str; 4] = ["manifest.json", "icon.png", "readme.md", "changelog.md"];

pub fn is_loader(full_name: &str) -> bool {
    LOADERS.iter().any(|l| l.eq_ignore_ascii_case(full_name))
}

#[derive(Debug, PartialEq)]
pub enum Dest {
    /// A file in one of the mod's own folders (relative to the profile).
    Owned(String),
    /// A config file: copied when missing, never overwritten.
    Config(String),
}

/// Where a file of a package goes, by the first folder in its path that names a route. Folders
/// before it are dropped; files under no route go to `plugins/<Owner-Name>/`.
pub fn route(rel_path: &str, full_name: &str) -> Dest {
    let parts: Vec<&str> = rel_path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    for (i, p) in parts.iter().enumerate().take(parts.len().saturating_sub(1)) {
        let rest = parts[i + 1..].join("/");
        if p.eq_ignore_ascii_case("config") {
            return Dest::Config(format!("BepInEx/config/{rest}"));
        }
        if let Some(r) = SUBDIR_ROUTES.iter().find(|r| r.eq_ignore_ascii_case(p)) {
            return Dest::Owned(format!("BepInEx/{r}/{full_name}/{rest}"));
        }
    }
    let file = parts.last().copied().unwrap_or_default();
    if file.to_ascii_lowercase().ends_with(".mm.dll") {
        return Dest::Owned(format!("BepInEx/monomod/{full_name}/{file}"));
    }
    Dest::Owned(format!("BepInEx/plugins/{full_name}/{}", parts.join("/")))
}

/// The mod loader's files and where each goes: the contents of the package's folder that holds
/// `BepInEx/core` (such as `BepInExPack_Valheim/`) are copied into the profile's root.
pub fn loader_files(files: &[String]) -> Vec<(String, String)> {
    let prefix = files
        .iter()
        .find_map(|f| f.to_ascii_lowercase().find("bepinex/core/").map(|i| f[..i].to_string()))
        .unwrap_or_default();
    files
        .iter()
        .filter_map(|f| {
            let dest = f.strip_prefix(&prefix)?;
            let at_root = !dest.contains('/');
            if prefix.is_empty() && at_root && PACKAGE_META.contains(&dest.to_ascii_lowercase().as_str()) {
                return None;
            }
            Some((f.clone(), dest.to_string()))
        })
        .collect()
}

fn package_files(pkg_dir: &Path) -> Vec<String> {
    walk(pkg_dir).iter().map(|f| rel(pkg_dir, f)).filter(|r| r != CACHE_MARK).collect()
}

fn copy_config(src: &Path, dst: &Path) -> Res<()> {
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    fs::copy(src, dst).ctx(|| format!("Could not copy {}", src.display()))?;
    Ok(())
}

/// Installs an unpacked package into a profile. Returns the files it put outside its own
/// folders (only the mod loader does), relative to the profile.
pub fn install(pkg_dir: &Path, profile_dir: &Path, full_name: &str) -> Res<Vec<String>> {
    let files = package_files(pkg_dir);
    if is_loader(full_name) {
        let mut tracked = Vec::new();
        for (src, dest) in loader_files(&files) {
            let to = profile_dir.join(&dest);
            if dest.to_ascii_lowercase().ends_with(".cfg") {
                copy_config(&pkg_dir.join(&src), &to)?;
            } else {
                place(&pkg_dir.join(&src), &to)?;
                tracked.push(dest);
            }
        }
        if tracked.is_empty() {
            return Err(format!("{full_name} does not contain BepInEx"));
        }
        return Ok(tracked);
    }
    for f in &files {
        match route(f, full_name) {
            Dest::Owned(d) => place(&pkg_dir.join(f), &profile_dir.join(d))?,
            Dest::Config(d) => copy_config(&pkg_dir.join(f), &profile_dir.join(d))?,
        }
    }
    Ok(Vec::new())
}

/// The folders a mod owns in a profile, the ones that exist.
pub fn owned_dirs(profile_dir: &Path, full_name: &str) -> Vec<PathBuf> {
    SUBDIR_ROUTES
        .iter()
        .map(|r| profile_dir.join("BepInEx").join(r).join(full_name))
        .filter(|d| d.is_dir())
        .collect()
}

/// Removes a mod's files from a profile. Its config files stay.
pub fn uninstall(profile_dir: &Path, m: &InstalledMod) -> Res<()> {
    for d in owned_dirs(profile_dir, &m.full_name) {
        fs::remove_dir_all(&d).ctx(|| format!("Could not remove {}", d.display()))?;
    }
    for f in &m.files {
        let p = profile_dir.join(f);
        for candidate in [p.clone(), PathBuf::from(format!("{}.old", p.display()))] {
            if candidate.is_file() {
                fs::remove_file(&candidate).ctx(|| format!("Could not remove {}", candidate.display()))?;
            }
        }
    }
    if !m.files.is_empty() {
        for top in ["BepInEx/core", "doorstop_libs", "dotnet"] {
            let d = profile_dir.join(top);
            prune_empty(&d);
            let _ = fs::remove_dir(&d);
        }
    }
    Ok(())
}

/// Renames files to and from `<name>.old`, the way r2modman and Gale disable mods.
pub fn set_files_enabled(files: &[PathBuf], enabled: bool) -> Res<()> {
    for f in files {
        let disabled = is_disabled_name(f);
        let to = match (enabled, disabled) {
            (true, true) => f.with_extension(""),
            (false, false) => PathBuf::from(format!("{}.old", f.display())),
            _ => continue,
        };
        if to.exists() {
            fs::remove_file(&to).ctx(|| format!("Could not replace {}", to.display()))?;
        }
        fs::rename(f, &to).ctx(|| format!("Could not rename {}", f.display()))?;
    }
    Ok(())
}

pub fn set_enabled(profile_dir: &Path, m: &InstalledMod, enabled: bool) -> Res<()> {
    if is_loader(&m.full_name) {
        return if enabled { Ok(()) } else { Err("BepInEx cannot be turned off; use Launch vanilla to start the game without mods.".into()) };
    }
    let files: Vec<PathBuf> = owned_dirs(profile_dir, &m.full_name).iter().flat_map(|d| walk(d)).collect();
    set_files_enabled(&files, enabled)
}

/// The loader as the dependency resolver sees it, present or not.
pub fn loader(present: bool) -> Loader<'static> {
    Loader { names: &LOADERS, present }
}

/// Whether a profile has a working BepInEx (by its files, so profiles copied from other
/// managers count too).
pub fn loader_present(profile_dir: &Path) -> bool {
    let core = super::game::preloader(profile_dir).is_file();
    let doorstop = if cfg!(windows) { profile_dir.join("winhttp.dll").is_file() } else { true };
    core && doorstop && profile_dir.join("doorstop_config.ini").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FN: &str = "Owner-Mod";

    #[test]
    fn routes_follow_the_thunderstore_rules() {
        let o = |s: &str| Dest::Owned(s.to_string());
        assert_eq!(route("Mod.dll", FN), o("BepInEx/plugins/Owner-Mod/Mod.dll"));
        assert_eq!(route("manifest.json", FN), o("BepInEx/plugins/Owner-Mod/manifest.json"));
        assert_eq!(route("plugins/Mod.dll", FN), o("BepInEx/plugins/Owner-Mod/Mod.dll"));
        assert_eq!(route("BepInEx/plugins/Sub/Mod.dll", FN), o("BepInEx/plugins/Owner-Mod/Sub/Mod.dll"));
        assert_eq!(route("Wrapper/Plugins/a/b.txt", FN), o("BepInEx/plugins/Owner-Mod/a/b.txt"));
        assert_eq!(route("patchers/P.dll", FN), o("BepInEx/patchers/Owner-Mod/P.dll"));
        assert_eq!(route("BepInEx/monomod/X.mm.dll", FN), o("BepInEx/monomod/Owner-Mod/X.mm.dll"));
        assert_eq!(route("Assembly-CSharp.X.mm.dll", FN), o("BepInEx/monomod/Owner-Mod/Assembly-CSharp.X.mm.dll"));
        assert_eq!(route("config/my.cfg", FN), Dest::Config("BepInEx/config/my.cfg".into()));
        assert_eq!(route("BepInEx/config/sub/my.cfg", FN), Dest::Config("BepInEx/config/sub/my.cfg".into()));
        // A file named like a route is a file, not a route.
        assert_eq!(route("plugins", FN), o("BepInEx/plugins/Owner-Mod/plugins"));
        assert_eq!(route("plugins/config/x.cfg", FN), o("BepInEx/plugins/Owner-Mod/config/x.cfg"));
    }

    #[test]
    fn loader_layout() {
        let files: Vec<String> = [
            "manifest.json",
            "icon.png",
            "README.md",
            "BepInExPack_Valheim/winhttp.dll",
            "BepInExPack_Valheim/.doorstop_version",
            "BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll",
            "BepInExPack_Valheim/BepInEx/config/BepInEx.cfg",
        ]
        .map(String::from)
        .to_vec();
        let dests: Vec<String> = loader_files(&files).into_iter().map(|(_, d)| d).collect();
        assert_eq!(dests, ["winhttp.dll", ".doorstop_version", "BepInEx/core/BepInEx.Preloader.dll", "BepInEx/config/BepInEx.cfg"]);
    }

    fn mk(dir: &Path, files: &[&str]) {
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, f.as_bytes()).unwrap();
        }
    }

    fn installed(full_name: &str, files: Vec<String>) -> InstalledMod {
        InstalledMod {
            full_name: full_name.into(),
            version: "1.0.0".into(),
            source: "thunderstore".into(),
            enabled: true,
            installed_at: 0,
            files,
            ..Default::default()
        }
    }

    #[test]
    fn install_disable_uninstall_round_trip() {
        let root = std::env::temp_dir().join(format!("strata-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (pkg, loader, prof) = (root.join("pkg"), root.join("loader"), root.join("profile"));
        mk(&pkg, &["manifest.json", "icon.png", "plugins/Mod.dll", "plugins/data/a.json", "config/mod.cfg", "patchers/P.dll"]);
        mk(&loader, &["manifest.json", "BepInExPack_Valheim/winhttp.dll", "BepInExPack_Valheim/doorstop_config.ini", "BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll", "BepInExPack_Valheim/BepInEx/config/BepInEx.cfg", "BepInExPack_Valheim/doorstop_libs/x.so"]);

        let lf = install(&loader, &prof, LOADERS[0]).unwrap();
        assert!(loader_present(&prof));
        assert!(!lf.contains(&"BepInEx/config/BepInEx.cfg".to_string()));
        assert!(prof.join("BepInEx/config/BepInEx.cfg").is_file());

        // An edited config survives reinstalling.
        fs::create_dir_all(prof.join("BepInEx/config")).unwrap();
        fs::write(prof.join("BepInEx/config/mod.cfg"), "mine").unwrap();
        assert!(install(&pkg, &prof, FN).unwrap().is_empty());
        assert_eq!(fs::read_to_string(prof.join("BepInEx/config/mod.cfg")).unwrap(), "mine");
        assert!(prof.join("BepInEx/plugins/Owner-Mod/Mod.dll").is_file());
        assert!(prof.join("BepInEx/plugins/Owner-Mod/manifest.json").is_file());
        assert!(prof.join("BepInEx/patchers/Owner-Mod/P.dll").is_file());

        let m = installed(FN, vec![]);
        set_enabled(&prof, &m, false).unwrap();
        assert!(prof.join("BepInEx/plugins/Owner-Mod/Mod.dll.old").is_file());
        assert!(prof.join("BepInEx/patchers/Owner-Mod/P.dll.old").is_file());
        set_enabled(&prof, &m, true).unwrap();
        assert!(prof.join("BepInEx/plugins/Owner-Mod/Mod.dll").is_file());

        // Files the mod wrote at runtime go with it.
        fs::write(prof.join("BepInEx/plugins/Owner-Mod/runtime.dat"), "x").unwrap();
        uninstall(&prof, &m).unwrap();
        assert!(!prof.join("BepInEx/plugins/Owner-Mod").exists());
        assert!(!prof.join("BepInEx/patchers/Owner-Mod").exists());
        assert!(prof.join("BepInEx/config/mod.cfg").is_file());

        let l = installed(LOADERS[0], lf);
        assert!(set_enabled(&prof, &l, false).is_err());
        uninstall(&prof, &l).unwrap();
        assert!(!loader_present(&prof));
        assert!(!prof.join("doorstop_libs").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
