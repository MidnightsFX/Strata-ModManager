//! What is in a profile: the mods the app installed, mods put there by hand or by a build
//! (unmanaged), and the problems between them.

use super::files::{is_disabled_name, walk};
use super::install::{is_loader, loader_present, owned_dirs};
use super::profile::{NexusRef, VProfile};
use crate::sources::index::{split_dependency, version_key};
use serde::{Deserialize, Serialize};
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRow {
    /// The full name for installed packages; `local:<route>/<entry>` for unmanaged ones.
    pub key: String,
    pub full_name: String,
    pub name: String,
    pub owner: String,
    pub version: Option<String>,
    pub source: String,
    pub managed: bool,
    pub enabled: bool,
    pub description: String,
    pub website: String,
    /// A local image file.
    pub icon: Option<String>,
    pub dependencies: Vec<String>,
    pub folders: Vec<String>,
    pub dlls: Vec<String>,
    pub installed_at: i64,
    pub linked_path: Option<String>,
    pub nexus: Option<NexusRef>,
    /// Filled in from the indexes.
    pub latest: Option<String>,
    pub deprecated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum IssueKind {
    LoaderMissing,
    MissingDependency { dependency: String },
    DependencyDisabled { dependency: String },
    DependencyTooOld { dependency: String, have: String },
    DuplicateDll { dll: String, other: String },
    UpdateAvailable { latest: String },
    Deprecated,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub severity: Severity,
    /// The mod the problem is about (none for the profile as a whole).
    pub key: Option<String>,
    pub message: String,
    #[serde(flatten)]
    pub kind: IssueKind,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderInfo {
    pub present: bool,
    pub version: Option<String>,
    pub doorstop: u32,
    pub managed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub mods: Vec<ModRow>,
    pub loader: LoaderInfo,
    pub issues: Vec<Issue>,
}

fn icon_in(dir: &Path) -> Option<String> {
    let p = dir.join("icon.png");
    p.is_file().then(|| p.display().to_string())
}

fn dll_names(files: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let name = f.file_name()?.to_string_lossy();
            let name = name.strip_suffix(".old").unwrap_or(&name);
            name.to_ascii_lowercase().ends_with(".dll").then(|| name.to_string())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn all_disabled(files: &[PathBuf]) -> bool {
    !files.is_empty() && files.iter().all(|f| is_disabled_name(f))
}

pub fn scan(profile_dir: &Path, p: &VProfile) -> Scan {
    let mut mods = Vec::new();
    let mut loader = LoaderInfo { present: loader_present(profile_dir), version: None, doorstop: super::game::doorstop_major(profile_dir), managed: false };

    for m in &p.mods {
        if is_loader(&m.full_name) {
            loader.version = Some(m.version.clone());
            loader.managed = true;
            continue;
        }
        let dirs = owned_dirs(profile_dir, &m.full_name);
        let files: Vec<PathBuf> = dirs.iter().flat_map(|d| walk(d)).collect();
        let manifest = dirs.first().and_then(|d| read_manifest(&d.join("manifest.json"))).unwrap_or_default();
        // Owner names may contain dashes; package names may not.
        let (owner, name) = match m.full_name.rsplit_once('-') {
            Some(parts) if m.source != "local" => parts,
            _ => ("", m.full_name.as_str()),
        };
        mods.push(ModRow {
            key: m.full_name.clone(),
            full_name: m.full_name.clone(),
            name: m.display_name.clone().unwrap_or_else(|| name.replace('_', " ")),
            owner: owner.to_string(),
            version: Some(m.version.clone()),
            source: m.source.clone(),
            managed: true,
            enabled: m.enabled && !all_disabled(&files),
            description: manifest.description,
            website: manifest.website_url,
            icon: dirs.iter().find_map(|d| icon_in(d)),
            dependencies: manifest.dependencies,
            folders: dirs.iter().map(|d| d.display().to_string()).collect(),
            dlls: dll_names(&files),
            installed_at: m.installed_at,
            linked_path: m.linked_path.clone(),
            nexus: m.nexus.clone(),
            latest: None,
            deprecated: false,
        });
    }

    // Anything else in plugins/ and patchers/ was put there by hand, by a build, or by another manager.
    for route in ["plugins", "patchers"] {
        let base = profile_dir.join("BepInEx").join(route);
        let Ok(rd) = fs::read_dir(&base) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let entry = e.file_name().to_string_lossy().into_owned();
            if p.mods.iter().any(|m| m.full_name.eq_ignore_ascii_case(&entry)) {
                continue;
            }
            let path = e.path();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            let files = if is_dir { walk(&path) } else { vec![path.clone()] };
            let dlls = dll_names(&files);
            if dlls.is_empty() {
                continue;
            }
            let manifest = if is_dir { read_manifest(&path.join("manifest.json")) } else { None };
            let stem = entry.trim_end_matches(".old").trim_end_matches(".dll").trim_end_matches(".DLL").to_string();
            let name = manifest.as_ref().map(|m| m.name.replace('_', " ")).filter(|n| !n.is_empty()).unwrap_or(stem);
            let m = manifest.unwrap_or_default();
            mods.push(ModRow {
                key: format!("local:{route}/{entry}"),
                full_name: entry.clone(),
                name,
                owner: String::new(),
                version: (!m.version_number.is_empty()).then_some(m.version_number),
                source: "local".into(),
                managed: false,
                enabled: !all_disabled(&files),
                description: m.description,
                website: m.website_url,
                icon: if is_dir { icon_in(&path) } else { None },
                dependencies: m.dependencies,
                folders: vec![if is_dir { path.display().to_string() } else { base.display().to_string() }],
                dlls,
                installed_at: 0,
                linked_path: None,
                nexus: None,
                latest: None,
                deprecated: false,
            });
        }
    }
    mods.sort_by_key(|m| m.name.to_lowercase());
    let issues = check(&mods, &loader);
    Scan { mods, loader, issues }
}

/// Problems that need nothing but the profile itself.
pub fn check(mods: &[ModRow], loader: &LoaderInfo) -> Vec<Issue> {
    let mut issues = Vec::new();
    if !loader.present {
        issues.push(Issue {
            severity: Severity::Error,
            key: None,
            message: "BepInEx is not installed in this profile, so no mod will load.".into(),
            kind: IssueKind::LoaderMissing,
        });
    }
    // A dependency is met by an installed package, or by an unmanaged folder of that name or
    // with a manifest of that package name.
    let find = |dep_full: &str| -> Option<&ModRow> {
        let dep_name = dep_full.rsplit_once('-').map(|(_, n)| n).unwrap_or(dep_full);
        mods.iter()
            .find(|m| m.full_name.eq_ignore_ascii_case(dep_full))
            .or_else(|| mods.iter().find(|m| !m.managed && m.name.replace(' ', "_").eq_ignore_ascii_case(dep_name)))
    };
    for m in mods.iter().filter(|m| m.enabled) {
        for d in &m.dependencies {
            let Some((dep, min)) = split_dependency(d) else { continue };
            if is_loader(dep) {
                continue;
            }
            match find(dep) {
                None => issues.push(Issue {
                    severity: Severity::Error,
                    key: Some(m.key.clone()),
                    message: format!("{} needs {dep}, which is not installed.", m.name),
                    kind: IssueKind::MissingDependency { dependency: d.clone() },
                }),
                Some(x) if !x.enabled => issues.push(Issue {
                    severity: Severity::Error,
                    key: Some(m.key.clone()),
                    message: format!("{} needs {}, which is turned off.", m.name, x.name),
                    kind: IssueKind::DependencyDisabled { dependency: x.key.clone() },
                }),
                Some(x) => {
                    if let Some(v) = x.version.as_deref().filter(|v| version_key(v) < version_key(min)) {
                        issues.push(Issue {
                            severity: Severity::Warning,
                            key: Some(m.key.clone()),
                            message: format!("{} needs {} {min} or newer; {v} is installed.", m.name, x.name),
                            kind: IssueKind::DependencyTooOld { dependency: d.clone(), have: v.to_string() },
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
        for d in &m.dlls {
            by_dll.entry(d.to_ascii_lowercase()).or_default().push(m);
        }
    }
    let mut dups: Vec<_> = by_dll
        .into_iter()
        .filter(|(dll, owners)| owners.len() > 1 && owners.iter().all(|o| squash(&o.name) == squash(dll.trim_end_matches(".dll"))))
        .collect();
    dups.sort_by(|a, b| a.0.cmp(&b.0));
    let place = |m: &ModRow| if m.managed { format!("{} {}", m.source, m.version.as_deref().unwrap_or("")).trim().to_string() } else { format!("the folder {}", m.key.trim_start_matches("local:")) };
    for (dll, owners) in dups {
        let first = owners[0];
        let others: Vec<String> = owners.iter().map(|m| place(m)).collect();
        issues.push(Issue {
            severity: Severity::Warning,
            key: Some(owners.iter().find(|m| !m.managed).unwrap_or(&first).key.clone()),
            message: format!("{} is installed {} times ({}); BepInEx loads only one of them.", first.name, owners.len(), others.join(", ")),
            kind: IssueKind::DuplicateDll { dll, other: owners.iter().skip(1).map(|m| m.key.clone()).collect::<Vec<_>>().join(", ") },
        });
    }
    issues
}

#[cfg(test)]
mod tests {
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
        let dir = std::env::temp_dir().join(format!("smm-scan-{}", std::process::id()));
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
        let p = VProfile { mods: vec![im("Owner-A", true), im("Owner-B", false)], ..Default::default() };
        let s = scan(&dir, &p);
        let keys: Vec<&str> = s.mods.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["Owner-A", "Owner-B", "local:plugins/Loose.dll", "local:plugins/MyBuild", "local:plugins/Other", "local:patchers/Pre.dll"]);
        assert!(!s.mods[1].enabled);
        let kinds: Vec<&IssueKind> = s.issues.iter().map(|i| &i.kind).collect();
        assert!(matches!(kinds[0], IssueKind::LoaderMissing));
        assert!(kinds.contains(&&IssueKind::DependencyDisabled { dependency: "Owner-B".into() }));
        assert!(kinds.contains(&&IssueKind::MissingDependency { dependency: "Owner-Missing-1.0.0".into() }));
        assert!(!s.issues.iter().any(|i| matches!(i.kind, IssueKind::DuplicateDll { .. })), "a library two mods bundle is fine");

        // The same mod twice: from a source, and as a local build.
        mk(&dir, &[("BepInEx/plugins/A/A.dll", "a2")]);
        let s = scan(&dir, &p);
        let dup: Vec<&Issue> = s.issues.iter().filter(|i| matches!(i.kind, IssueKind::DuplicateDll { .. })).collect();
        assert_eq!(dup.len(), 1);
        assert_eq!(dup[0].key.as_deref(), Some("local:plugins/A"));
        assert!(dup[0].message.starts_with("A is installed 2 times"), "{}", dup[0].message);
        fs::remove_dir_all(&dir).unwrap();
    }
}
