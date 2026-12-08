//! A profile's settings files, as the Config page lists, shows and edits them.

use crate::formats::ini::{self, Dialect};
use crate::util::{Ctx, Res};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use ts_rs::TS;

/// The extensions of settings files: the ones the Config page lists and a modpack can carry.
pub const EXTENSIONS: [&str; 9] = ["cfg", "yml", "yaml", "json", "json5", "toml", "properties", "txt", "ini"];

pub trait ConfigOps: Send + Sync {
    /// The folder of a profile's settings files.
    fn dir(&self, app: &AppHandle, profile: &str) -> Res<PathBuf>;
    /// What may own a file there: the names of the profile's mods and loader, which plugins
    /// usually put in their settings file's name.
    fn owners(&self, app: &AppHandle, profile: &str) -> Res<Vec<String>>;
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConfigFile {
    /// Relative to the settings folder, with `/`.
    pub path: String,
    pub size: u64,
    pub modified: i64,
    /// The mod it most likely belongs to.
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConfigList {
    pub dir: String,
    pub files: Vec<ConfigFile>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConfigContent {
    pub text: String,
    /// The settings, for formats Strata understands; empty for the rest.
    pub sections: Vec<ini::Section>,
}

pub fn is_config(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn squash(s: &str) -> String {
    s.to_lowercase().replace([' ', '_', '-'], "")
}

pub fn list(dir: &Path, owners: &[String]) -> ConfigList {
    let names: Vec<(String, &String)> = owners.iter().map(|n| (squash(n), n)).filter(|(k, _)| k.len() >= 3).collect();
    let mut files: Vec<ConfigFile> = crate::files::walk(dir)
        .into_iter()
        .filter(|f| is_config(f))
        .map(|f| {
            let rel = crate::files::rel(dir, &f);
            let key = squash(&rel);
            let owner = names.iter().filter(|(k, _)| key.contains(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(_, n)| n.to_string());
            ConfigFile { size: fs::metadata(&f).map_or(0, |m| m.len()), modified: crate::util::mtime(&f).unwrap_or(0), owner, path: rel }
        })
        .collect();
    files.sort_by_key(|c| c.path.to_lowercase());
    ConfigList { dir: dir.display().to_string(), files }
}

fn content(path: &str, text: String) -> ConfigContent {
    let sections = Dialect::of(path).map(|d| ini::parse(d, &text)).unwrap_or_default();
    ConfigContent { text, sections }
}

fn file(dir: &Path, rel: &str) -> Res<PathBuf> {
    crate::archive::safe_join(dir, rel).filter(|p| is_config(p)).ok_or_else(|| "Not a settings file of this profile".to_string())
}

pub fn read(dir: &Path, rel: &str) -> Res<ConfigContent> {
    let text = fs::read_to_string(file(dir, rel)?).ctx(|| format!("Could not read {rel}"))?;
    Ok(content(rel, text))
}

/// Saves new values of settings (section, key, value), or the whole text when `text` is given.
pub fn write(dir: &Path, rel: &str, changes: &[(String, String, String)], text: Option<String>) -> Res<ConfigContent> {
    let path = file(dir, rel)?;
    let new = match text {
        Some(t) => t,
        None => {
            let d = Dialect::of(rel).ok_or("Strata cannot change the settings of this file one by one.")?;
            ini::set(d, &fs::read_to_string(&path).ctx(|| format!("Could not read {rel}"))?, changes)
        }
    };
    crate::util::write_atomic(&path, new.as_bytes())?;
    Ok(content(rel, new))
}
