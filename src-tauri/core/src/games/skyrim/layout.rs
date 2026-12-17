//! Where the files of an unpacked mod archive without an installer go: into the game's Data
//! folder, or (the script extender, ENB presets) into the game folder itself. A mod keeps its
//! Data files at the top of its folder and its game-folder files under `root/`, the layout Mod
//! Organizer's Root Builder uses.

use crate::util::Res;
use std::fs;
use std::path::{Path, PathBuf};

/// The folder of a mod's files that belong in the game folder rather than in Data.
pub const ROOT: &str = "root";

/// Folders that only ever appear in Data.
const DATA_DIRS: &[&str] = &[
    "meshes", "textures", "scripts", "interface", "sound", "music", "seq", "skse", "shaders", "strings", "lodsettings", "grass", "video", "dialogueviews", "source", "calientetools", "tools",
    "nemesis_engine", "lightplacer", "pbrnifpatcher", "pbrtexturesets", "mcm", "netscriptframework", "distantlod", "lod", "materials", "vis", "trees", "facegen", "skyui", "bodyslide", "platform",
];
const DATA_EXTS: &[&str] = &["esp", "esm", "esl", "bsa", "bsl", "seq"];
/// Files and folders that only ever appear in the game folder: ENB and ReShade.
const ROOT_NAMES: &[&str] = &["enbseries.ini", "enblocal.ini", "enbseries", "enbcache", "d3d11.dll", "dxgi.dll", "d3dx9_42.dll", "reshade.ini", "reshade-shaders"];
const ROOT_EXTS: &[&str] = &["exe", "dll"];
/// Packaging an archive carries that is not part of the mod.
const SKIP: &[&str] = &["fomod", "__macosx", ".ds_store", "thumbs.db"];

fn lower_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn ext_in(p: &Path, list: &[&str]) -> bool {
    p.extension().is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| !SKIP.contains(&lower_name(p).as_str())).collect()).unwrap_or_default();
    out.sort();
    out
}

fn is_data_like(p: &Path) -> bool {
    if p.is_dir() {
        DATA_DIRS.contains(&lower_name(p).as_str())
    } else {
        ext_in(p, DATA_EXTS)
    }
}

fn is_root_like(p: &Path) -> bool {
    ROOT_NAMES.contains(&lower_name(p).as_str()) || (p.is_file() && ext_in(p, ROOT_EXTS))
}

/// Each file to install, with its place in the mod's folder.
fn under(base: &Path, dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) {
    let files = if dir.is_dir() { crate::files::walk(dir) } else { vec![dir.to_path_buf()] };
    for f in files {
        let rel = crate::files::rel(base, &f);
        out.push((f, if prefix.is_empty() { rel } else { format!("{prefix}/{rel}") }));
    }
}

/// The files of the unpacked archive at `dir`, each with its place in the mod's folder.
pub fn plan(dir: &Path) -> Res<Vec<(PathBuf, String)>> {
    let mut base = dir.to_path_buf();
    // Archives often wrap everything in a folder named after the mod.
    loop {
        let list = entries(&base);
        match list.as_slice() {
            [only] if only.is_dir() && !is_data_like(only) && !matches!(lower_name(only).as_str(), "data" | ROOT) => base = only.clone(),
            _ => break,
        }
    }
    let list = entries(&base);
    if list.is_empty() {
        return Err("The archive holds no files.".into());
    }
    let named = |n: &str| list.iter().find(|p| p.is_dir() && lower_name(p) == n).cloned();
    let mut out = Vec::new();
    if let Some(root) = named(ROOT) {
        under(&root, &root, ROOT, &mut out);
    }
    let rest: Vec<&PathBuf> = list.iter().filter(|p| !(p.is_dir() && lower_name(p) == ROOT)).collect();
    if let Some(data) = named("data") {
        under(&data, &data, "", &mut out);
        // Beside a Data folder sit the files of the game folder, like the script extender's
        // loader. Its source code is of no use there.
        for p in rest.iter().filter(|p| **p != &data && !(p.is_dir() && lower_name(p) == "src")) {
            under(&base, p, ROOT, &mut out);
        }
    } else if rest.iter().any(|p| is_data_like(p)) || !rest.iter().any(|p| is_root_like(p)) {
        for p in rest {
            under(&base, p, "", &mut out);
        }
    } else {
        for p in rest {
            under(&base, p, ROOT, &mut out);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(files: &[&str]) -> Vec<String> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("strata-skyrim-layout-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        let mut got: Vec<String> = plan(&dir).unwrap().into_iter().map(|(_, to)| to).collect();
        got.sort();
        fs::remove_dir_all(&dir).unwrap();
        got
    }

    #[test]
    fn plain_mods_go_into_data() {
        assert_eq!(layout(&["SkyUI 5.2/SkyUI_SE.esp", "SkyUI 5.2/SkyUI_SE.bsa", "SkyUI 5.2/fomod/info.xml"]), ["SkyUI_SE.bsa", "SkyUI_SE.esp"]);
        assert_eq!(layout(&["Wrapper/Data/meshes/a.nif", "Wrapper/Data/My.esp"]), ["My.esp", "meshes/a.nif"]);
        assert_eq!(layout(&["textures/a.dds"]), ["textures/a.dds"]);
        assert_eq!(layout(&["Readme.txt", "Odd/thing.ini"]), ["Odd/thing.ini", "Readme.txt"]);
    }

    #[test]
    fn game_folder_files_go_under_root() {
        assert_eq!(
            layout(&["skse64_2_02_06/skse64_loader.exe", "skse64_2_02_06/skse64_1_6_1170.dll", "skse64_2_02_06/Data/Scripts/Game.pex", "skse64_2_02_06/src/skse64/a.cpp"]),
            ["Scripts/Game.pex", "root/skse64_1_6_1170.dll", "root/skse64_loader.exe"]
        );
        assert_eq!(layout(&["Preset/enbseries.ini", "Preset/enbseries/effect.txt"]), ["root/enbseries.ini", "root/enbseries/effect.txt"]);
        assert_eq!(layout(&["Mod/Root/d3dx9_42.dll", "Mod/SKSE/Plugins/x.dll"]), ["SKSE/Plugins/x.dll", "root/d3dx9_42.dll"]);
    }
}
