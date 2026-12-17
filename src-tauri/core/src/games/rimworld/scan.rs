//! Finds every installed mod and reads its About.xml, in parallel.

use super::about;
use super::game::GameEnv;
use crate::common::mods::{InstalledBy, ModRef, ModRow};
use crate::steam::library;
use crate::util::{child_ci, mtime};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProblem {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub mods: Vec<ModRow>,
    pub problems: Vec<ScanProblem>,
    pub millis: u64,
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn is_inside(path: &Path, dir: &Path) -> bool {
    match (fs::canonicalize(path), fs::canonicalize(dir)) {
        (Ok(p), Ok(d)) => p.starts_with(d),
        _ => false,
    }
}

pub fn scan(env: &GameEnv, steamcmd_content: Option<&Path>) -> ScanResult {
    let started = Instant::now();
    let mut candidates: Vec<(InstalledBy, PathBuf)> = Vec::new();

    if let Some(game) = env.game_dir() {
        let data = game.join("Data");
        let mut official = subdirs(&data);
        // Core first, then expansions in release order (by folder name as a fallback).
        official.sort_by_key(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let rank = ["core", "royalty", "ideology", "biotech", "anomaly", "odyssey"]
                .iter()
                .position(|n| *n == name)
                .unwrap_or(99);
            (rank, name)
        });
        candidates.extend(official.into_iter().map(|p| (InstalledBy::Game, p)));
        let steamcmd = steamcmd_content.filter(|d| d.exists());
        for p in subdirs(&game.join("Mods")) {
            let by = match steamcmd {
                Some(dir) if is_inside(&p, dir) => InstalledBy::Strata,
                _ => InstalledBy::User,
            };
            candidates.push((by, p));
        }
    }
    if let Some(ws) = env.workshop_dir() {
        for p in subdirs(&ws) {
            candidates.push((InstalledBy::Steam, p));
        }
    }

    let manifest = env
        .library
        .as_ref()
        .map(|lib| library::workshop_manifest(lib, super::game::APP_ID))
        .unwrap_or_default();

    let version = env.version.clone();
    let parsed: Vec<Result<ModRow, ScanProblem>> = candidates
        .par_iter()
        .map(|(by, dir)| read_mod(*by, dir, &version, &manifest))
        .collect();

    let mut result = ScanResult::default();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for item in parsed {
        match item {
            Ok(mut m) => {
                if let Some(&first) = seen.get(&m.key) {
                    let first_mod = &result.mods[first];
                    if m.installed_by == InstalledBy::Steam && first_mod.installed_by != InstalledBy::Steam {
                        // The game keeps both and tells them apart with this suffix.
                        m.key = format!("{}_steam", m.key);
                    } else {
                        m.problem = Some(format!(
                            "Same package id as \"{}\" at {}. The game loads only one of them.",
                            first_mod.name,
                            first_mod.folders.join(", ")
                        ));
                        m.key = format!("{}#dup{}", m.key, result.mods.len());
                    }
                }
                seen.entry(m.key.clone()).or_insert(result.mods.len());
                result.mods.push(m);
            }
            Err(p) => result.problems.push(p),
        }
    }
    result.millis = started.elapsed().as_millis() as u64;
    result
}

fn read_mod(
    installed_by: InstalledBy,
    dir: &Path,
    version: &str,
    manifest: &HashMap<String, library::InstalledItem>,
) -> Result<ModRow, ScanProblem> {
    let problem = |message: String| ScanProblem { path: dir.display().to_string(), message };
    let about_dir = child_ci(dir, "About").ok_or_else(|| problem("No About folder, so the game cannot load it.".into()))?;
    let about_file =
        child_ci(&about_dir, "About.xml").ok_or_else(|| problem("No About/About.xml, so the game cannot load it.".into()))?;
    let bytes = fs::read(&about_file).map_err(|e| problem(format!("Could not read About.xml: {e}")))?;
    let text = String::from_utf8_lossy(&bytes);
    let a = about::parse(&text, version).map_err(problem)?;

    let folder = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if a.package_id.is_empty() {
        return Err(problem("About.xml has no packageId, so the game cannot load it.".into()));
    }

    let workshop_id = match installed_by {
        InstalledBy::Steam => Some(folder.clone()),
        _ => child_ci(&about_dir, "PublishedFileId.txt")
            .and_then(|p| fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) && s != "0"),
    };

    let icon = a
        .mod_icon_path
        .as_ref()
        .map(|rel| {
            let p = dir.join(rel.replace('\\', "/"));
            if p.extension().is_none() {
                p.with_extension("png")
            } else {
                p
            }
        })
        .filter(|p| p.exists())
        .or_else(|| child_ci(&about_dir, "ModIcon.png"));

    let installed = workshop_id.as_ref().and_then(|id| manifest.get(id));
    let official = installed_by == InstalledBy::Game;
    let name = if a.name.is_empty() { folder.clone() } else { a.name.clone() };

    let mut row = ModRow {
        key: a.package_id.to_lowercase(),
        package: a.package_id,
        name,
        authors: if official && a.authors.is_empty() { vec!["Ludeon Studios".into()] } else { a.authors },
        description: a.description,
        website: a.url,
        version: a.mod_version,
        latest: None,
        supports_current: official || about::supports(&a.supported_versions, version),
        supported_versions: a.supported_versions,
        installed_by,
        enabled: true,
        deprecated: false,
        folders: vec![dir.display().to_string()],
        files: vec![],
        preview: child_ci(&about_dir, "Preview.png")
            .or_else(|| child_ci(&about_dir, "Preview.jpg"))
            .map(|p| p.display().to_string()),
        icon: icon.map(|p| p.display().to_string()),
        dependencies: a.dependencies,
        load_after: a.load_after,
        load_before: a.load_before,
        incompatible_with: a.incompatible_with,
        installed_at: None,
        updated: installed.and_then(|i| i.time_updated).or_else(|| mtime(&about_file)),
        size: installed.and_then(|i| i.size),
        linked_path: None,
        fetch: workshop_id.map(|id| ModRef::workshop(&id)),
        pack_key: None,
        problem: None,
    };
    row.pack_key = super::modpack::row_key(&row);
    Ok(row)
}
