//! What is in a profile: the mods the app installed, mods put there by hand or by a build
//! (unmanaged), and the problems between them.

use crate::files::{is_disabled_name, walk};
use super::install::owned_dirs;
use super::loader::{ModLoader, Mods};
use super::profile::Profile;
pub use crate::common::mods::{Issue, IssueKind, LoaderInfo, ModRow, Scan};
pub use crate::common::Severity;
use crate::common::mods::{Dependency, InstalledBy, ModRef, NEXUS};
use crate::sources::index::{split_dependency, version_key};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The parts of a Thunderstore `manifest.json` the app uses.
#[derive(Debug, Default, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub website_url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

pub fn read_manifest(path: &Path) -> Option<Manifest> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn icon_in(dir: &Path) -> Option<String> {
    let p = dir.join("icon.png");
    p.is_file().then(|| p.display().to_string())
}

/// A file's name, without the `.old` of a disabled one.
fn plain_name(f: &Path) -> String {
    let name = f.file_name().unwrap_or_default().to_string_lossy();
    name.strip_suffix(".old").unwrap_or(&name).to_string()
}

fn dll_names(files: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = files.iter().map(|f| plain_name(f)).filter(|n| n.to_ascii_lowercase().ends_with(".dll")).collect();
    out.sort();
    out.dedup();
    out
}

fn all_disabled(files: &[PathBuf]) -> bool {
    !files.is_empty() && files.iter().all(|f| is_disabled_name(f))
}

/// The index a mod's dependencies come from: the one it came from, if it came from one.
fn dep_source(source: &str) -> Option<&str> {
    (source != "local" && source != NEXUS).then_some(source)
}

/// A row with what the manifest says; the caller fills in what it finds on disk.
fn row(key: String, package: String, fetch: Option<ModRef>, installed_by: InstalledBy, m: Manifest, deps_from: Option<&str>) -> ModRow {
    let dependencies = m
        .dependencies
        .iter()
        .map(|d| match split_dependency(d) {
            Some((name, min)) => Dependency {
                key: name.to_string(),
                version: Some(min.to_string()),
                fetch: deps_from.map(|s| ModRef::new(s, name, Some(min.to_string()))),
                ..Default::default()
            },
            None => Dependency { key: d.trim().to_string(), ..Default::default() },
        })
        .collect();
    ModRow {
        key,
        package,
        name: String::new(),
        authors: vec![],
        description: m.description,
        website: (!m.website_url.is_empty()).then_some(m.website_url),
        version: None,
        latest: None,
        fetch,
        pack_key: None,
        installed_by,
        enabled: true,
        deprecated: false,
        icon: None,
        preview: None,
        folders: vec![],
        files: vec![],
        dependencies,
        load_after: vec![],
        load_before: vec![],
        incompatible_with: vec![],
        supported_versions: vec![],
        supports_current: true,
        installed_at: None,
        updated: None,
        size: None,
        linked_path: None,
        problem: None,
    }
}

pub fn scan(l: &ModLoader, profile_dir: &Path, p: &Profile) -> Scan {
    let mut mods = Vec::new();
    let mut loader = LoaderInfo {
        name: l.name.into(),
        present: (l.present)(profile_dir),
        version: None,
        managed: false,
        detail: (l.detail)(profile_dir),
    };

    for m in &p.mods {
        if l.is_loader(&m.full_name) {
            loader.version = Some(m.version.clone());
            loader.managed = true;
            continue;
        }
        let dirs = owned_dirs(l, profile_dir, &m.full_name);
        let files: Vec<PathBuf> = dirs.iter().flat_map(|d| walk(d)).collect();
        let manifest = dirs.first().and_then(|d| read_manifest(&d.join("manifest.json"))).unwrap_or_default();
        // Owner names may contain dashes; package names may not.
        let (owner, name) = match m.full_name.rsplit_once('-') {
            Some(parts) if m.source != "local" => parts,
            // Its owner is only there because the loader wants one.
            Some((_, name)) if l.mods == Mods::Lua => ("", name),
            _ => ("", m.full_name.as_str()),
        };
        mods.push(ModRow {
            name: m.display_name.clone().unwrap_or_else(|| name.replace('_', " ")),
            authors: (!owner.is_empty()).then(|| owner.to_string()).into_iter().collect(),
            version: Some(m.version.clone()),
            enabled: m.enabled && !all_disabled(&files),
            icon: dirs.iter().find_map(|d| icon_in(d)),
            folders: dirs.iter().map(|d| d.display().to_string()).collect(),
            files: dll_names(&files),
            installed_at: (m.installed_at > 0).then_some(m.installed_at),
            linked_path: m.linked_path.clone(),
            pack_key: m.from_source().then(|| m.pack_key()),
            ..row(m.full_name.clone(), m.full_name.clone(), m.fetch(), InstalledBy::Strata, manifest, dep_source(&m.source))
        });
    }

    // Any other mod in plugins/ (and BepInEx's patchers/) was put there by hand, by a build, or by another manager.
    for route in l.mod_routes {
        let base = profile_dir.join(l.root).join(route);
        let Ok(rd) = fs::read_dir(&base) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let entry = e.file_name().to_string_lossy().into_owned();
            if l.own_mods.contains(&entry.as_str()) || p.mods.iter().any(|m| m.full_name.eq_ignore_ascii_case(&entry)) {
                continue;
            }
            let path = e.path();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            let files = if is_dir { walk(&path) } else { vec![path.clone()] };
            if !files.iter().any(|f| l.mods.is_mod(plain_name(f).to_ascii_lowercase().as_str())) {
                continue;
            }
            let manifest = if is_dir { read_manifest(&path.join("manifest.json")) } else { None };
            let stem = entry.trim_end_matches(".old").trim_end_matches(".dll").trim_end_matches(".DLL").to_string();
            let name = manifest.as_ref().map(|m| m.name.replace('_', " ")).filter(|n| !n.is_empty()).unwrap_or(stem);
            let m = manifest.unwrap_or_default();
            mods.push(ModRow {
                name,
                version: (!m.version_number.is_empty()).then(|| m.version_number.clone()),
                enabled: !all_disabled(&files),
                icon: if is_dir { icon_in(&path) } else { None },
                folders: vec![if is_dir { path.display().to_string() } else { base.display().to_string() }],
                files: dll_names(&files),
                ..row(format!("local:{route}/{entry}"), entry.clone(), None, InstalledBy::User, m, None)
            });
        }
    }
    mods.sort_by_key(|m| m.name.to_lowercase());
    let issues = check(l, &mods, &loader);
    Scan { mods, loader: Some(loader), issues, hidden: Vec::new() }
}

/// Problems that need nothing but the profile itself.
pub fn check(l: &ModLoader, mods: &[ModRow], loader: &LoaderInfo) -> Vec<Issue> {
    let mut issues = Vec::new();
    if !loader.present {
        issues.push(Issue::new(Severity::Error, IssueKind::LoaderMissing, None, format!("{} is not installed in this profile, so no mod will load.", l.name)));
    }
    let managed = |m: &ModRow| m.installed_by == InstalledBy::Strata;
    // A dependency is met by an installed package, or by an unmanaged folder of that name or
    // with a manifest of that package name.
    let find = |dep_full: &str| -> Option<&ModRow> {
        let dep_name = dep_full.rsplit_once('-').map(|(_, n)| n).unwrap_or(dep_full);
        mods.iter()
            .find(|m| m.package.eq_ignore_ascii_case(dep_full))
            .or_else(|| mods.iter().find(|m| !managed(m) && m.name.replace(' ', "_").eq_ignore_ascii_case(dep_name)))
    };
    for m in mods.iter().filter(|m| m.enabled) {
        for d in &m.dependencies {
            let (dep, Some(min)) = (d.key.as_str(), d.version.as_deref()) else { continue };
            if l.is_loader(dep) {
                continue;
            }
            let issue = |severity, kind, message| Issue::new(severity, kind, Some(&m.key), message);
            match find(dep) {
                None => issues.push(Issue {
                    version: d.version.clone(),
                    fetch: d.fetch.clone(),
                    ..issue(Severity::Error, IssueKind::MissingDependency, format!("{} needs {dep}, which is not installed.", m.name)).other(dep)
                }),
                Some(x) if !x.enabled => {
                    issues.push(issue(Severity::Error, IssueKind::DependencyDisabled, format!("{} needs {}, which is turned off.", m.name, x.name)).other(&x.key))
                }
                Some(x) => {
                    if let Some(v) = x.version.as_deref().filter(|v| version_key(v) < version_key(min)) {
                        issues.push(Issue {
                            version: d.version.clone(),
                            ..issue(Severity::Warning, IssueKind::DependencyTooOld, format!("{} needs {} {min} or newer; {v} is installed.", m.name, x.name)).other(&x.key)
                        });
                    }
                }
            }
        }
    }
    // The same mod installed twice (say from a source and as a local build) shows as its main
    // DLL, named like the mod, in two places. Libraries that several mods bundle are left alone.
    let squash = |s: &str| s.to_ascii_lowercase().replace([' ', '_', '-', '.'], "");
    let mut by_dll: HashMap<String, Vec<&ModRow>> = HashMap::new();
    for m in mods.iter().filter(|m| m.enabled) {
        for d in &m.files {
            by_dll.entry(d.to_ascii_lowercase()).or_default().push(m);
        }
    }
    let mut dups: Vec<_> = by_dll
        .into_iter()
        .filter(|(dll, owners)| owners.len() > 1 && owners.iter().all(|o| squash(&o.name) == squash(dll.trim_end_matches(".dll"))))
        .collect();
    dups.sort_by(|a, b| a.0.cmp(&b.0));
    let place = |m: &ModRow| match (&m.fetch, managed(m)) {
        (Some(f), _) => format!("{} {}", f.source, m.version.as_deref().unwrap_or("")).trim().to_string(),
        (None, true) => format!("local {}", m.version.as_deref().unwrap_or("")).trim().to_string(),
        (None, false) => format!("the folder {}", m.key.trim_start_matches("local:")),
    };
    for (_, owners) in dups {
        let first = owners[0];
        let keep = owners.iter().find(|m| !managed(m)).unwrap_or(&first);
        let other = owners.iter().find(|m| m.key != keep.key).unwrap_or(&first);
        let places: Vec<String> = owners.iter().map(|m| place(m)).collect();
        let message = format!("{} is installed {} times ({}); {} loads only one of them.", first.name, owners.len(), places.join(", "), l.name);
        issues.push(Issue::new(Severity::Warning, IssueKind::DuplicateFiles, Some(&keep.key), message).other(&other.key));
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::super::loader::BEPINEX;
    use super::super::profile::InstalledMod;
    use super::*;

    fn mk(dir: &Path, files: &[(&str, &str)]) {
        for (f, body) in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
        }
    }

    #[test]
    fn managed_unmanaged_and_problems() {
        let dir = std::env::temp_dir().join(format!("strata-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        mk(
            &dir,
            &[
                ("BepInEx/plugins/Owner-A/A.dll", "a"),
                ("BepInEx/plugins/Owner-A/manifest.json", r#"{"name":"A","version_number":"1.0.0","dependencies":["Owner-B-2.0.0","Owner-Missing-1.0.0","denikson-BepInExPack_Valheim-5.4.0"]}"#),
                ("BepInEx/plugins/Owner-B/B.dll.old", "b"),
                ("BepInEx/plugins/MyBuild/MyBuild.dll", "m"),
                ("BepInEx/plugins/MyBuild/Shared.dll", "s"),
                ("BepInEx/plugins/Loose.dll", "l"),
                ("BepInEx/plugins/Other/Shared.dll", "s"),
                ("BepInEx/plugins/OnlyText/readme.txt", "x"),
                ("BepInEx/patchers/Pre.dll", "p"),
            ],
        );
        let im = |n: &str, enabled: bool| InstalledMod {
            full_name: n.into(),
            version: "1.0.0".into(),
            source: "thunderstore".into(),
            enabled,
            installed_at: 0,
            ..Default::default()
        };
        let p = Profile { mods: vec![im("Owner-A", true), im("Owner-B", false)], ..Default::default() };
        let s = scan(&BEPINEX, &dir, &p);
        let keys: Vec<&str> = s.mods.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["Owner-A", "Owner-B", "local:plugins/Loose.dll", "local:plugins/MyBuild", "local:plugins/Other", "local:patchers/Pre.dll"]);
        assert!(!s.mods[1].enabled);
        assert_eq!(s.mods[0].fetch, Some(ModRef::new("thunderstore", "Owner-A", Some("1.0.0".into()))));
        assert_eq!(s.mods[2].installed_by, InstalledBy::User);
        assert_eq!(s.issues[0].kind, IssueKind::LoaderMissing);
        let off = s.issues.iter().find(|i| i.kind == IssueKind::DependencyDisabled).unwrap();
        assert_eq!(off.other.as_deref(), Some("Owner-B"));
        let missing = s.issues.iter().find(|i| i.kind == IssueKind::MissingDependency).unwrap();
        assert_eq!((missing.other.as_deref(), missing.version.as_deref()), (Some("Owner-Missing"), Some("1.0.0")));
        assert_eq!(missing.fetch, Some(ModRef::new("thunderstore", "Owner-Missing", Some("1.0.0".into()))));
        assert!(!s.issues.iter().any(|i| i.kind == IssueKind::DuplicateFiles), "a library two mods bundle is fine");

        // The same mod twice: from a source, and as a local build.
        mk(&dir, &[("BepInEx/plugins/A/A.dll", "a2")]);
        let s = scan(&BEPINEX, &dir, &p);
        let dup: Vec<&Issue> = s.issues.iter().filter(|i| i.kind == IssueKind::DuplicateFiles).collect();
        assert_eq!(dup.len(), 1);
        assert_eq!((dup[0].key.as_deref(), dup[0].other.as_deref()), (Some("local:plugins/A"), Some("Owner-A")));
        assert!(dup[0].message.starts_with("A is installed 2 times"), "{}", dup[0].message);
        fs::remove_dir_all(&dir).unwrap();
    }
}
