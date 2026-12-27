//! Mods from this machine: packages found in folders the user links (a project's `Package/`
//! folder, its release zip, or a build folder's DLLs), kept in step with their source, and
//! archives or folders installed once from a file.

use crate::files::walk;
use super::install;
use super::loader::{ModLoader, Mods};
use super::profile::InstalledMod;
use super::scan::{read_manifest, Manifest};
use crate::util::{mtime, now, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum LocalKind {
    /// A folder laid out like a Thunderstore package (has `manifest.json`).
    Folder,
    /// A Thunderstore package zip.
    Zip,
    /// A folder of built DLLs; the user picks which.
    Dlls,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPackage {
    pub path: String,
    pub kind: LocalKind,
    /// The package name, used as the mod's folder name in profiles.
    pub name: String,
    pub version: Option<String>,
    pub description: String,
    pub icon: Option<String>,
    /// For `Dlls`: the DLLs in the folder.
    pub dlls: Vec<String>,
    pub modified: i64,
}

/// Folders not worth looking in for packages.
const SKIP: [&str; 6] = [".git", "node_modules", "obj", ".vs", "packages", "Libs"];

/// A name for a local mod's folder: safe as one, and `Owner-Name` with a single dash for a loader
/// that refuses other folders.
pub fn folder_name(l: &ModLoader, name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '_' }).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    let s = if s.is_empty() { "LocalMod".into() } else { s };
    match (l.mods, s.split_once('-')) {
        (Mods::Dlls, _) => s,
        (Mods::Lua, Some((owner, name))) if !owner.is_empty() && !name.is_empty() => format!("{owner}-{}", name.replace('-', "_")),
        (Mods::Lua, _) => format!("Local-{}", s.replace('-', "")),
    }
}

fn zip_manifest(path: &Path) -> Option<Manifest> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let mut entry = zip.by_name("manifest.json").ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn dlls_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_ascii_lowercase().ends_with(".dll"))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// The packages in a linked folder: itself if it is one, folders with a `manifest.json` and
/// package zips beneath it (four levels deep), and its own DLLs if the loader takes DLLs. For zips
/// of the same package only the newest version is listed.
pub fn find_packages(l: &ModLoader, root: &Path) -> Vec<LocalPackage> {
    let mut out: Vec<LocalPackage> = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if let Some(m) = read_manifest(&dir.join("manifest.json")) {
            out.push(LocalPackage {
                path: dir.display().to_string(),
                kind: LocalKind::Folder,
                name: folder_name(l, &m.name),
                version: (!m.version_number.is_empty()).then_some(m.version_number),
                description: m.description,
                icon: dir.join("icon.png").is_file().then(|| dir.join("icon.png").display().to_string()),
                dlls: vec![],
                modified: newest(&dir),
            });
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 4 && !SKIP.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    stack.push((p, depth + 1));
                }
            } else if name.to_ascii_lowercase().ends_with(".zip") {
                if let Some(m) = zip_manifest(&p) {
                    out.push(LocalPackage {
                        path: p.display().to_string(),
                        kind: LocalKind::Zip,
                        name: folder_name(l, &m.name),
                        version: (!m.version_number.is_empty()).then_some(m.version_number),
                        description: m.description,
                        icon: None,
                        dlls: vec![],
                        modified: mtime(&p).unwrap_or(0),
                    });
                }
            }
        }
    }
    let dlls = if l.mods == Mods::Dlls { dlls_in(root) } else { vec![] };
    if !dlls.is_empty() && !out.iter().any(|p| Path::new(&p.path) == root) {
        out.push(LocalPackage {
            path: root.display().to_string(),
            kind: LocalKind::Dlls,
            name: folder_name(l, &root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            version: None,
            description: String::new(),
            icon: None,
            dlls,
            modified: newest(root),
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| crate::sources::index::version_key(b.version.as_deref().unwrap_or("")).cmp(&crate::sources::index::version_key(a.version.as_deref().unwrap_or(""))))
            .then_with(|| a.kind.cmp(&b.kind))
    });
    let mut seen_zip: Vec<String> = Vec::new();
    out.retain(|p| {
        if p.kind != LocalKind::Zip {
            return true;
        }
        let k = p.name.to_lowercase();
        if seen_zip.contains(&k) {
            return false;
        }
        seen_zip.push(k);
        true
    });
    out
}

/// Newest modification time of the files under `dir`, or of `dir` itself when it is a file.
fn newest(path: &Path) -> i64 {
    if path.is_file() {
        return mtime(path).unwrap_or(0);
    }
    walk(path).iter().filter_map(|f| mtime(f)).max().unwrap_or(0)
}

/// What a linked mod's source looks like now, to tell whether it changed since it was copied.
pub fn stamp(m: &InstalledMod) -> Option<i64> {
    let src = PathBuf::from(m.linked_path.as_ref()?);
    if !m.linked_files.is_empty() {
        return m.linked_files.iter().filter_map(|f| mtime(&src.join(f))).max();
    }
    src.exists().then(|| newest(&src))
}

/// Unpacks or points at a package's files so the install rules can be applied to them.
/// Returns the folder to install from (and a temporary folder to remove afterwards).
pub fn stage(data: &Path, path: &Path) -> Res<(PathBuf, Option<PathBuf>)> {
    if path.is_dir() {
        return Ok((path.to_path_buf(), None));
    }
    let tmp = data.join("cache").join("staging").join(format!("{}-{}", now(), std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    crate::archive::extract(path, &tmp)?;
    Ok((tmp.clone(), Some(tmp)))
}

/// Copies picked DLLs (with their .pdb and .mdb) into `plugins/<name>/`.
pub fn install_dlls(l: &ModLoader, src: &Path, files: &[String], profile_dir: &Path, name: &str) -> Res<()> {
    if files.is_empty() {
        return Err("Pick at least one DLL.".into());
    }
    let dest = profile_dir.join(l.root).join("plugins").join(name);
    for f in files {
        if f.contains(['/', '\\']) {
            return Err(format!("{f} is not a file name"));
        }
        let from = src.join(f);
        if !from.is_file() {
            return Err(format!("{} is missing", from.display()));
        }
        // Copied, not linked: the next build replaces the file and the game may hold this one open.
        fs::create_dir_all(&dest).ctx(|| format!("Could not create {}", dest.display()))?;
        fs::copy(&from, dest.join(f)).ctx(|| format!("Could not copy {f}"))?;
        for ext in ["pdb", "mdb"] {
            let sym = from.with_extension(ext);
            if sym.is_file() {
                let _ = fs::copy(&sym, dest.join(sym.file_name().unwrap()));
            }
        }
    }
    Ok(())
}

/// Installs a package folder or archive the way a source package is installed, but with every
/// file copied: a build may rewrite its output in place, which must not reach the profile.
pub fn install_package(l: &ModLoader, staged: &Path, profile_dir: &Path, name: &str) -> Res<Vec<String>> {
    let files = install::install(l, staged, profile_dir, name)?;
    for d in install::owned_dirs(l, profile_dir, name) {
        for f in walk(&d) {
            let tmp = f.with_extension("strata-copy");
            if fs::copy(&f, &tmp).is_ok() {
                let _ = fs::rename(&tmp, &f);
            }
        }
    }
    Ok(files)
}

/// What an archive or folder picked by the user is, before installing it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub name: String,
    pub version: Option<String>,
    pub description: String,
    /// It has a Thunderstore `manifest.json`.
    pub thunderstore: bool,
    /// Where its files would go, relative to the profile (the first ones).
    pub layout: Vec<String>,
    pub file_count: usize,
}

/// Looks at an unpacked package: its name (manifest, or a Thunderstore download's file name
/// `Owner-Name-1.2.3`, or the file name) and where its files would go.
pub fn inspect(l: &ModLoader, staged: &Path, original: &Path) -> Inspection {
    let manifest = read_manifest(&staged.join("manifest.json"));
    let stem = original.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // Thunderstore downloads are named `Owner-Name-1.2.3`.
    let from_file = crate::sources::index::split_dependency(&stem)
        .filter(|(n, v)| n.contains('-') && v.matches('.').count() == 2)
        .map(|(n, v)| (n.to_string(), v.to_string()));
    let (name, version) = match (&manifest, &from_file) {
        (Some(m), Some((full, v))) if full.ends_with(&format!("-{}", m.name)) => (full.clone(), Some(v.clone())),
        (Some(m), _) => (folder_name(l, &m.name), (!m.version_number.is_empty()).then(|| m.version_number.clone())),
        (None, Some((full, v))) => (full.clone(), Some(v.clone())),
        (None, None) => (folder_name(l, without_nexus_suffix(&stem)), None),
    };
    let files: Vec<String> = walk(staged).iter().map(|f| crate::files::rel(staged, f)).collect();
    let layout = files
        .iter()
        .take(200)
        .map(|f| match install::route(l, f, &name) {
            install::Dest::Owned(d) => d,
            install::Dest::Config(d) => format!("{d} (if missing)"),
        })
        .collect();
    Inspection {
        description: manifest.as_ref().map(|m| m.description.clone()).unwrap_or_default(),
        thunderstore: manifest.is_some(),
        name,
        version,
        layout,
        file_count: files.len(),
    }
}

/// Nexus Mods names downloads `<Mod>-<mod id>-<version parts>-<upload time>`.
fn without_nexus_suffix(stem: &str) -> &str {
    let mut s = stem;
    while let Some((head, tail)) = s.rsplit_once('-') {
        if head.is_empty() || tail.is_empty() || !tail.chars().all(|c| c.is_ascii_digit()) {
            break;
        }
        s = head;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::super::loader::BEPINEX;
    use super::*;
    use std::io::Write;

    #[test]
    fn finds_package_folders_zips_and_dlls() {
        let root = std::env::temp_dir().join(format!("strata-local-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let pkg = root.join("MyMod").join("Package");
        fs::create_dir_all(pkg.join("plugins")).unwrap();
        fs::write(pkg.join("manifest.json"), "\u{feff}{\"name\":\"MyMod\",\"version_number\":\"1.2.0\",\"description\":\"d\"}").unwrap();
        fs::write(pkg.join("plugins").join("MyMod.dll"), "x").unwrap();
        let rel = root.join("MyMod").join("bin").join("Release");
        fs::create_dir_all(&rel).unwrap();
        for v in ["1.1.0", "1.2.0"] {
            let mut w = zip::ZipWriter::new(fs::File::create(rel.join(format!("MyMod-{v}.zip"))).unwrap());
            w.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(format!("{{\"name\":\"MyMod\",\"version_number\":\"{v}\"}}").as_bytes()).unwrap();
            w.finish().unwrap();
        }
        fs::create_dir_all(root.join("MyMod").join("obj")).unwrap();
        fs::write(root.join("MyMod").join("obj").join("manifest.json"), "{\"name\":\"Ignored\"}").unwrap();

        let found = find_packages(&BEPINEX, &root);
        let got: Vec<(LocalKind, String, Option<String>)> = found.iter().map(|p| (p.kind, p.name.clone(), p.version.clone())).collect();
        assert_eq!(got, [(LocalKind::Folder, "MyMod".into(), Some("1.2.0".into())), (LocalKind::Zip, "MyMod".into(), Some("1.2.0".into()))]);

        let build = root.join("MyMod").join("bin").join("Debug");
        fs::create_dir_all(&build).unwrap();
        fs::write(build.join("MyMod.dll"), "x").unwrap();
        fs::write(build.join("MyMod.pdb"), "p").unwrap();
        fs::write(build.join("Jotunn.dll"), "j").unwrap();
        let found = find_packages(&BEPINEX, &build);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, LocalKind::Dlls);
        assert_eq!(found[0].dlls, ["Jotunn.dll", "MyMod.dll"]);

        let prof = root.join("profile");
        install_dlls(&BEPINEX, &build, &["MyMod.dll".into()], &prof, "MyMod").unwrap();
        assert!(prof.join("BepInEx/plugins/MyMod/MyMod.dll").is_file());
        assert!(prof.join("BepInEx/plugins/MyMod/MyMod.pdb").is_file());
        assert!(!prof.join("BepInEx/plugins/MyMod/Jotunn.dll").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn names_from_manifest_or_file() {
        let root = std::env::temp_dir().join(format!("strata-inspect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a").join("manifest.json"), "{\"name\":\"Mod\",\"version_number\":\"2.0.0\"}").unwrap();
        fs::write(root.join("a").join("Mod.dll"), "x").unwrap();
        let i = inspect(&BEPINEX, &root.join("a"), Path::new("Owner-Mod-2.0.0.zip"));
        assert_eq!((i.name.as_str(), i.version.as_deref(), i.thunderstore), ("Owner-Mod", Some("2.0.0"), true));
        assert!(i.layout.contains(&"BepInEx/plugins/Owner-Mod/Mod.dll".to_string()));
        let i = inspect(&BEPINEX, &root.join("a"), Path::new("whatever.zip"));
        assert_eq!(i.name, "Mod");
        fs::remove_file(root.join("a").join("manifest.json")).unwrap();
        assert_eq!(inspect(&BEPINEX, &root.join("a"), Path::new("Better Archery-1234-1-5-0-1700000000.zip")).name, "Better Archery");
        assert_eq!(inspect(&BEPINEX, &root.join("a"), Path::new("Plain.zip")).name, "Plain");
        fs::remove_dir_all(&root).unwrap();
    }
}
