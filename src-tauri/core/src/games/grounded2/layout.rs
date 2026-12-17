//! Where the files of an unpacked Grounded 2 mod archive go. A mod's folder mirrors the game
//! folder, so an archive laid out like the game folder keeps that layout, and the rest go by what
//! they are: .pak files into `Paks/~mods`, which the game loads by itself; UE4SS (its `ue4ss`
//! folder and dwmapi.dll) beside the game's program; a UE4SS mod (`<Name>/Scripts` or
//! `<Name>/dlls`) into UE4SS's Mods folder; Blueprint mods in `LogicMods`, which UE4SS loads.

use crate::common::deploy::store;
use crate::util::{child_ci, Ctx, Res};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const BINARIES: &str = "Augusta/Binaries/Win64";
pub const UE4SS_MODS: &str = "Augusta/Binaries/Win64/ue4ss/Mods";
pub const LOGIC_MODS: &str = "Augusta/Content/Paks/LogicMods";
const PAKS: &str = "Augusta/Content/Paks";
const MODS: &str = "Augusta/Content/Paks/~mods";

const PAK_EXTS: &[&str] = &["pak", "utoc", "ucas", "sig"];
/// Files an archive carries for people rather than the game.
const DOC_EXTS: &[&str] = &["txt", "md", "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "url", "html", "htm", "rtf"];
/// The game's settings files, which it keeps under %LOCALAPPDATA%, outside the game folder.
const SETTINGS: &[&str] = &["engine.ini", "input.ini", "game.ini", "gameusersettings.ini", "scalability.ini"];
const SKIP: &[&str] = &["__macosx", ".ds_store", "thumbs.db"];
/// What UE4SS starts a mod for when its folder has it, whether or not mods.txt lists the mod.
const ENABLED: &str = "enabled.txt";

fn has_ext(name: &str, list: &[&str]) -> bool {
    Path::new(name).extension().is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// A folder named `ue4ss` that is UE4SS's own, not one an archive wraps UE4SS in.
fn is_ue4ss_dir(dir: &Path) -> bool {
    child_ci(dir, "UE4SS.dll").is_some_and(|p| p.is_file()) || child_ci(dir, "Mods").is_some_and(|p| p.is_dir())
}

/// Where a file goes by a folder on its path that names a place in the game folder. `dir` is the
/// folder `parts` start in.
fn by_folders(dir: &Path, parts: &[&str]) -> Option<String> {
    let folders = &parts[..parts.len() - 1];
    let low: Vec<String> = folders.iter().map(|p| p.to_lowercase()).collect();
    let at = |name: &str| low.iter().position(|p| p == name);
    let after = |i: usize| parts[i + 1..].join("/");
    if let Some(i) = at("augusta") {
        let rest = &parts[i + 1..];
        return Some(by_folders(&dir.join(folders[..=i].join("/")), rest).unwrap_or_else(|| format!("Augusta/{}", rest.join("/"))));
    }
    if let Some(i) = at("binaries") {
        let skip = if matches!(low.get(i + 1).map(String::as_str), Some("win64" | "wingrts")) { i + 2 } else { i + 1 };
        return Some(format!("{BINARIES}/{}", parts[skip..].join("/")));
    }
    if let Some(i) = at("paks") {
        return Some(format!("{PAKS}/{}", after(i)));
    }
    if let Some(i) = at("~mods") {
        return Some(format!("{MODS}/{}", after(i)));
    }
    if let Some(i) = at("logicmods") {
        return Some(format!("{LOGIC_MODS}/{}", after(i)));
    }
    if let Some(i) = low.iter().position(|p| p == "win64" || p == "wingrts") {
        return Some(format!("{BINARIES}/{}", after(i)));
    }
    let i = (0..low.len()).find(|&i| low[i] == "ue4ss" && is_ue4ss_dir(&dir.join(folders[..=i].join("/"))))?;
    Some(format!("{BINARIES}/{}", parts[i..].join("/")))
}

/// The folders of UE4SS mods in the archive, by their paths: those with Lua scripts in
/// `Scripts` or a `dlls/main.dll`.
fn ue4ss_mods(files: &[Vec<&str>]) -> BTreeSet<Vec<String>> {
    let mut out = BTreeSet::new();
    for parts in files {
        let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
        let Some(name) = low.last() else { continue };
        let folder = if name.ends_with(".lua") {
            low.iter().position(|p| p == "scripts").filter(|&k| k + 1 < low.len())
        } else if name == "main.dll" && low.len() >= 2 && low[low.len() - 2] == "dlls" {
            Some(low.len() - 2)
        } else {
            None
        };
        if let Some(k) = folder {
            out.insert(parts[..k].iter().map(|p| p.to_string()).collect());
        }
    }
    out
}

/// The files of the unpacked archive at `dir`, each with its place in the mod's folder. `name` is
/// the mod's, which names a UE4SS mod the archive holds without a folder around it.
pub fn plan(dir: &Path, name: &str) -> Res<Vec<(PathBuf, String)>> {
    let all: Vec<PathBuf> = crate::files::walk(dir).into_iter().filter(|f| !f.components().any(|c| SKIP.contains(&c.as_os_str().to_string_lossy().to_lowercase().as_str()))).collect();
    if all.is_empty() {
        return Err("The archive holds no files.".into());
    }
    let rels: Vec<String> = all.iter().map(|f| crate::files::rel(dir, f)).collect();
    let mut out = Vec::new();
    let mut rest = Vec::new();
    for (f, rel) in all.iter().zip(&rels) {
        let parts: Vec<&str> = rel.split('/').collect();
        match by_folders(dir, &parts) {
            Some(to) => out.push((f.clone(), to)),
            None => rest.push((f, parts)),
        }
    }

    // Loose .pak files are one mod for ~mods, unless they sit in several folders: versions of the
    // mod to pick from.
    let (paks, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(_, parts)| has_ext(parts[parts.len() - 1], PAK_EXTS));
    let mut by_folder: BTreeMap<String, Vec<(&PathBuf, &str)>> = BTreeMap::new();
    for (f, parts) in &paks {
        by_folder.entry(parts[..parts.len() - 1].join("/")).or_default().push((f, parts[parts.len() - 1]));
    }
    if by_folder.len() > 1 {
        let names: Vec<String> = by_folder.keys().map(|k| if k.is_empty() { "the top".into() } else { k.clone() }).collect();
        return Err(format!("The archive holds more than one version of the mod, in {}. Strata cannot tell which one to install.", names.join(", ")));
    }
    for (f, file) in by_folder.into_values().flatten() {
        out.push((f.clone(), format!("{MODS}/{file}")));
    }

    let parts: Vec<Vec<&str>> = rest.iter().map(|(_, p)| p.clone()).collect();
    let roots = ue4ss_mods(&parts);
    let own = store::folder_name(name);
    let mut settings = Vec::new();
    let mut unknown = false;
    for (f, parts) in rest {
        let file = parts[parts.len() - 1];
        let root = roots.iter().filter(|r| r.len() < parts.len() && r.iter().zip(&parts).all(|(a, b)| a == b)).max_by_key(|r| r.len());
        if let Some(r) = root {
            let folder = r.last().cloned().unwrap_or_else(|| if own.is_empty() { "Mod".into() } else { own.clone() });
            out.push((f.clone(), format!("{UE4SS_MODS}/{folder}/{}", parts[r.len()..].join("/"))));
        } else if has_ext(file, DOC_EXTS) {
            continue;
        } else if f.parent().and_then(|p| child_ci(p, "ue4ss")).is_some_and(|d| d.is_dir() && is_ue4ss_dir(&d)) {
            out.push((f.clone(), format!("{BINARIES}/{file}")));
        } else if SETTINGS.contains(&file.to_lowercase().as_str()) {
            settings.push(file.to_string());
        } else {
            unknown = true;
        }
    }

    if out.is_empty() {
        return Err(if !settings.is_empty() {
            format!(
                "This mod is a change to the game's settings ({}), which Grounded 2 keeps outside its game folder, so Strata cannot install it. Copy it into %LOCALAPPDATA%\\Augusta\\Saved\\Config\\Windows yourself.",
                settings.join(", ")
            )
        } else if unknown {
            "Strata cannot tell where this archive's files go in Grounded 2.".into()
        } else {
            "The archive holds no mod files.".into()
        });
    }

    // UE4SS only starts a mod that mods.txt lists or whose folder has enabled.txt. UE4SS's own
    // archive leaves its mods to mods.txt.
    if !out.iter().any(|(_, to)| to.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("UE4SS.dll"))) {
        let base: Vec<&str> = UE4SS_MODS.split('/').collect();
        // Each mod folder by its lowercase name, as written, and whether it has enabled.txt.
        let mut folders: BTreeMap<String, (String, bool)> = BTreeMap::new();
        for (_, to) in &out {
            let parts: Vec<&str> = to.split('/').collect();
            if parts.len() < base.len() + 2 || !parts.iter().zip(&base).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
                continue;
            }
            let folder = parts[base.len()];
            let entry = folders.entry(folder.to_lowercase()).or_insert_with(|| (folder.to_string(), false));
            entry.1 |= parts.len() == base.len() + 2 && parts[base.len() + 1].eq_ignore_ascii_case(ENABLED);
        }
        let missing: Vec<String> = folders.into_values().filter(|(_, on)| !on).map(|(folder, _)| folder).collect();
        if !missing.is_empty() {
            let marker = dir.join(".strata-enabled.txt");
            fs::write(&marker, "").ctx(|| format!("Could not write {}", marker.display()))?;
            out.extend(missing.into_iter().map(|folder| (marker.clone(), format!("{UE4SS_MODS}/{folder}/{ENABLED}"))));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged(files: &[&str]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("strata-grounded2-layout-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        dir
    }

    fn layout(files: &[&str], name: &str) -> Res<Vec<String>> {
        let dir = staged(files);
        let got = plan(&dir, name).map(|list| {
            let mut to: Vec<String> = list.into_iter().map(|(_, to)| to).collect();
            to.sort();
            to
        });
        fs::remove_dir_all(&dir).unwrap();
        got
    }

    #[test]
    fn loose_paks_go_into_mods() {
        assert_eq!(
            layout(&["Better Storage/BetterStorage_P.pak", "Better Storage/BetterStorage_P.utoc", "Better Storage/BetterStorage_P.ucas", "Better Storage/Readme.txt"], "Better Storage").unwrap(),
            ["Augusta/Content/Paks/~mods/BetterStorage_P.pak", "Augusta/Content/Paks/~mods/BetterStorage_P.ucas", "Augusta/Content/Paks/~mods/BetterStorage_P.utoc"]
        );
    }

    #[test]
    fn the_game_folders_layout_is_kept() {
        assert_eq!(layout(&["Grounded2/Augusta/Content/Paks/~mods/A_P.pak"], "A").unwrap(), ["Augusta/Content/Paks/~mods/A_P.pak"]);
        assert_eq!(layout(&["Paks/~mods/Sub/A_P.pak"], "A").unwrap(), ["Augusta/Content/Paks/~mods/Sub/A_P.pak"]);
        assert_eq!(layout(&["Augusta/Binaries/WinGRTS/x.dll"], "X").unwrap(), ["Augusta/Binaries/Win64/x.dll"]);
        assert_eq!(layout(&["Wrap/~mods/A_P.pak", "Wrap/~mods/A_P.utoc"], "A").unwrap(), ["Augusta/Content/Paks/~mods/A_P.pak", "Augusta/Content/Paks/~mods/A_P.utoc"]);
    }

    #[test]
    fn ue4ss_goes_beside_the_program_and_keeps_mods_txt_in_charge() {
        let ue4ss = ["Augusta/Binaries/Win64/dwmapi.dll", "Augusta/Binaries/Win64/ue4ss/Mods/BPModLoaderMod/Scripts/main.lua", "Augusta/Binaries/Win64/ue4ss/Mods/mods.txt", "Augusta/Binaries/Win64/ue4ss/UE4SS.dll"];
        assert_eq!(layout(&["UE4SS_v3/dwmapi.dll", "UE4SS_v3/ue4ss/UE4SS.dll", "UE4SS_v3/ue4ss/Mods/mods.txt", "UE4SS_v3/ue4ss/Mods/BPModLoaderMod/Scripts/main.lua"], "UE4SS").unwrap(), ue4ss);
        assert_eq!(layout(&["UE4SS/dwmapi.dll", "UE4SS/ue4ss/UE4SS.dll", "UE4SS/ue4ss/Mods/mods.txt", "UE4SS/ue4ss/Mods/BPModLoaderMod/Scripts/main.lua"], "UE4SS").unwrap(), ue4ss);
    }

    #[test]
    fn ue4ss_mods_go_into_its_mods_folder_turned_on() {
        assert_eq!(
            layout(&["Wrap/Mods/Fly/Scripts/main.lua", "Wrap/Mods/Fly/config.lua", "Wrap/README.md"], "Fly").unwrap(),
            ["Augusta/Binaries/Win64/ue4ss/Mods/Fly/Scripts/main.lua", "Augusta/Binaries/Win64/ue4ss/Mods/Fly/config.lua", "Augusta/Binaries/Win64/ue4ss/Mods/Fly/enabled.txt"]
        );
        assert_eq!(layout(&["BetterHUD/Scripts/main.lua", "BetterHUD/enabled.txt"], "Better HUD").unwrap(), ["Augusta/Binaries/Win64/ue4ss/Mods/BetterHUD/Scripts/main.lua", "Augusta/Binaries/Win64/ue4ss/Mods/BetterHUD/enabled.txt"]);
        assert_eq!(layout(&["Scripts/main.lua"], "No Fall: Damage").unwrap(), ["Augusta/Binaries/Win64/ue4ss/Mods/No Fall Damage/Scripts/main.lua", "Augusta/Binaries/Win64/ue4ss/Mods/No Fall Damage/enabled.txt"]);
        assert_eq!(layout(&["Cpp/dlls/main.dll"], "Cpp").unwrap(), ["Augusta/Binaries/Win64/ue4ss/Mods/Cpp/dlls/main.dll", "Augusta/Binaries/Win64/ue4ss/Mods/Cpp/enabled.txt"]);
        assert_eq!(layout(&["ue4ss/Mods/Map/Scripts/main.lua"], "Map").unwrap(), ["Augusta/Binaries/Win64/ue4ss/Mods/Map/Scripts/main.lua", "Augusta/Binaries/Win64/ue4ss/Mods/Map/enabled.txt"]);
    }

    #[test]
    fn blueprint_mods_go_into_logic_mods() {
        assert_eq!(layout(&["LogicMods/Flashlight.pak", "LogicMods/Flashlight.utoc", "LogicMods/Flashlight.ucas"], "Flashlight").unwrap(), [
            "Augusta/Content/Paks/LogicMods/Flashlight.pak",
            "Augusta/Content/Paks/LogicMods/Flashlight.ucas",
            "Augusta/Content/Paks/LogicMods/Flashlight.utoc"
        ]);
    }

    #[test]
    fn archives_it_cannot_place_say_why() {
        let versions = layout(&["Mod/Fast/a_P.pak", "Mod/Slow/a_P.pak"], "Mod").unwrap_err();
        assert!(versions.contains("Mod/Fast, Mod/Slow"), "{versions}");
        let settings = layout(&["Engine.ini", "readme.txt"], "Tweaks").unwrap_err();
        assert!(settings.contains("(Engine.ini)") && settings.contains("Config\\Windows"), "{settings}");
        assert!(layout(&["thing.bin"], "Odd").unwrap_err().contains("cannot tell"));
        assert!(layout(&["readme.txt"], "Docs").unwrap_err().contains("no mod files"));
    }
}
