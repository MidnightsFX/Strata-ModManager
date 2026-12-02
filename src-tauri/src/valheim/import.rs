//! Profiles from other mod managers: Gale and r2modman profile folders, r2modman's `.r2z`
//! exports, and Thunderstore profile codes (an `.r2z` stored on Thunderstore or Hexium).

use super::files::{copy_tree, is_disabled_name, walk};
use super::install::{is_loader, SUBDIR_ROUTES};
use super::profile::{self, InstalledMod, VProfile};
use super::scan::read_manifest;
use crate::sources::index::Index;
use crate::util::{Ctx, Res};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherProfile {
    pub manager: String,
    pub name: String,
    pub path: String,
    pub plugins: usize,
}

/// The Valheim profile folders of Gale and r2modman on this machine.
pub fn other_profiles() -> Vec<OtherProfile> {
    let mut roots: Vec<(&str, PathBuf)> = Vec::new();
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(("Gale", appdata.join("com.kesomannen.gale").join("valheim").join("profiles")));
        roots.push(("r2modman", appdata.join("r2modmanPlus-local").join("Valheim").join("profiles")));
    }
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(("Gale", home.join(".local/share/com.kesomannen.gale/valheim/profiles")));
        roots.push(("r2modman", home.join(".config/r2modmanPlus-local/Valheim/profiles")));
    }
    let mut out = Vec::new();
    for (manager, root) in roots {
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for e in rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let path = e.path();
            let plugins = fs::read_dir(path.join("BepInEx").join("plugins")).map(|r| r.count()).unwrap_or(0);
            out.push(OtherProfile { manager: manager.into(), name: e.file_name().to_string_lossy().into_owned(), path: path.display().to_string(), plugins });
        }
    }
    out.sort_by(|a, b| a.manager.cmp(&b.manager).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct R2Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl R2Version {
    pub fn text(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    fn parse(v: &str) -> R2Version {
        let mut p = v.split('.').map(|x| x.parse().unwrap_or(0));
        R2Version { major: p.next().unwrap_or(0), minor: p.next().unwrap_or(0), patch: p.next().unwrap_or(0) }
    }
}

/// An entry of r2modman's `mods.yml`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct R2Mod {
    name: String,
    version_number: R2Version,
    #[serde(default = "yes")]
    enabled: bool,
}

fn yes() -> bool {
    true
}

/// r2modman's export file inside an `.r2z`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct R2x {
    pub profile_name: String,
    pub mods: Vec<R2xMod>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct R2xMod {
    pub name: String,
    pub version: R2Version,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// The source a package is taken from: the first index (in priority order) that has it.
fn source_of(indexes: &[Arc<Index>], full_name: &str) -> Option<(String, String)> {
    indexes.iter().find_map(|i| i.get(full_name).map(|p| (i.source.id.clone(), i.full_name(p).to_string())))
}

/// Copies another manager's profile folder into a new profile and works out which of its
/// folders are source packages, so they can be updated. Everything else stays as unmanaged
/// mods. The original is not changed.
pub fn import_folder(data: &Path, src: &Path, name: &str, indexes: &[Arc<Index>]) -> Res<VProfile> {
    if !src.join("BepInEx").is_dir() {
        return Err(format!("{} is not a BepInEx profile.", src.display()));
    }
    let mut p = profile::create(data, name)?;
    let dir = profile::path(data, &p.id)?;
    copy_tree(src, &dir).map_err(|e| {
        let _ = profile::delete(data, &p.id);
        e
    })?;
    let r2: BTreeMap<String, R2Mod> = fs::read_to_string(src.join("mods.yml"))
        .ok()
        .and_then(|t| serde_yaml_ng::from_str::<Vec<R2Mod>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.name.to_ascii_lowercase(), m))
        .collect();
    p.mods = managed_in(&dir, &r2, indexes);
    profile::save(data, &mut p)?;
    Ok(p)
}

/// Package folders in a profile (`BepInEx/<route>/<Owner-Name>/`) that a source has.
fn managed_in(dir: &Path, r2: &BTreeMap<String, R2Mod>, indexes: &[Arc<Index>]) -> Vec<InstalledMod> {
    let mut found: BTreeMap<String, InstalledMod> = BTreeMap::new();
    for route in SUBDIR_ROUTES {
        let Ok(rd) = fs::read_dir(dir.join("BepInEx").join(route)) else { continue };
        for e in rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let folder = e.file_name().to_string_lossy().into_owned();
            if !folder.contains('-') || found.contains_key(&folder.to_ascii_lowercase()) {
                continue;
            }
            let Some((source, full_name)) = source_of(indexes, &folder) else { continue };
            if full_name != folder {
                // Ownership is by folder name; keep the folder's own spelling.
                continue;
            }
            let files = walk(&e.path());
            let from_yml = r2.get(&folder.to_ascii_lowercase());
            let version = from_yml
                .map(|m| m.version_number.text())
                .or_else(|| read_manifest(&e.path().join("manifest.json")).map(|m| m.version_number).filter(|v| !v.is_empty()))
                .unwrap_or_else(|| "0.0.0".into());
            let enabled = from_yml.map_or(!files.is_empty() && !files.iter().all(|f| is_disabled_name(f)), |m| m.enabled);
            found.insert(
                folder.to_ascii_lowercase(),
                InstalledMod { full_name, version, source, enabled, installed_at: crate::util::now(), ..Default::default() },
            );
        }
    }
    // The mod loader has no folder of its own; r2modman's list says which version it is.
    if let Some(l) = r2.values().find(|m| is_loader(&m.name)) {
        if let Some((source, full_name)) = source_of(indexes, &l.name) {
            found.insert(full_name.to_ascii_lowercase(), InstalledMod { full_name, version: l.version_number.text(), source, enabled: true, ..Default::default() });
        }
    }
    found.into_values().collect()
}

/// What an `.r2z` holds: its mod list and its config files (path in the zip → contents).
pub struct R2z {
    pub r2x: R2x,
    pub files: Vec<(String, Vec<u8>)>,
}

pub fn read_r2z(bytes: &[u8]) -> Res<R2z> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ctx(|| "Not a valid .r2z file".to_string())?;
    let mut r2x = None;
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).ctx(|| "Could not read the .r2z file".to_string())?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().map(|n| n.replace('\\', "/")).ctx(|| "Could not read the .r2z file".to_string())?;
        let mut buf = Vec::new();
        e.read_to_end(&mut buf).ctx(|| format!("Could not read {name}"))?;
        if name.eq_ignore_ascii_case("export.r2x") {
            r2x = Some(serde_yaml_ng::from_slice::<R2x>(&buf).ctx(|| "The profile's mod list could not be read".to_string())?);
        } else {
            files.push((name, buf));
        }
    }
    Ok(R2z { r2x: r2x.ok_or("This .r2z file has no export.r2x")?, files })
}

/// Fetches a profile code from Thunderstore, then Hexium. Codes hold an `.r2z`.
pub fn fetch_code(code: &str, api_bases: &[String]) -> Res<Vec<u8>> {
    let code = code.trim();
    if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("That is not a profile code.".into());
    }
    let mut last = String::new();
    for base in api_bases {
        let url = format!("{}/api/experimental/legacyprofile/get/{code}/", base.trim_end_matches('/'));
        match crate::net::get_bytes(&url) {
            Ok(body) => {
                let text = String::from_utf8_lossy(&body);
                let b64 = text.trim().strip_prefix("#r2modman").ok_or("The code's profile is not in r2modman's format.")?;
                return base64::engine::general_purpose::STANDARD.decode(b64.trim()).ctx(|| "The code's profile could not be decoded".to_string());
            }
            Err(e) => last = e,
        }
    }
    Err(format!("No site knows that code ({last})."))
}

/// Puts an `.r2z`'s config files into a profile (only under `BepInEx/config`).
pub fn write_configs(dir: &Path, files: &[(String, Vec<u8>)]) -> Res<usize> {
    let mut n = 0;
    for (name, body) in files {
        let rel = name.trim_start_matches("BepInEx/").trim_start_matches("bepinex/");
        let Some(rest) = rel.strip_prefix("config/") else { continue };
        let Some(to) = crate::archive::safe_join(&dir.join("BepInEx").join("config"), rest) else { continue };
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
        }
        fs::write(&to, body).ctx(|| format!("Could not write {}", to.display()))?;
        n += 1;
    }
    Ok(n)
}

/// An `.r2z` of a profile: its source packages (local and Nexus mods have no place in it) and
/// its config files.
pub fn write_r2z(p: &VProfile, dir: &Path, to: &Path) -> Res<usize> {
    let mods: Vec<R2xMod> = p
        .mods
        .iter()
        .filter(|m| m.source != "local" && m.source != "nexus")
        .map(|m| R2xMod { name: m.full_name.clone(), version: R2Version::parse(&m.version), enabled: m.enabled })
        .collect();
    let r2x = R2x { profile_name: p.name.clone(), mods };
    let file = fs::File::create(to).ctx(|| format!("Could not write {}", to.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("export.r2x", opts).map_err(|e| e.to_string())?;
    zip.write_all(serde_yaml_ng::to_string(&r2x).map_err(|e| e.to_string())?.as_bytes()).map_err(|e| e.to_string())?;
    let config = dir.join("BepInEx").join("config");
    for f in walk(&config) {
        let rel = super::files::rel(&config, &f);
        zip.start_file(format!("BepInEx/config/{rel}"), opts).map_err(|e| e.to_string())?;
        zip.write_all(&fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(r2x.mods.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODS_YML: &str = "- manifestVersion: 1\n  name: ValheimModding-Jotunn\n  authorName: ValheimModding\n  versionNumber:\n    major: 2\n    minor: 9\n    patch: 0\n  enabled: false\n  dependencies: []\n- manifestVersion: 1\n  name: denikson-BepInExPack_Valheim\n  versionNumber:\n    major: 5\n    minor: 4\n    patch: 2202\n  enabled: true\n";

    #[test]
    fn imports_an_r2modman_folder() {
        let root = std::env::temp_dir().join(format!("smm-import-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("r2").join("Modtest");
        for (f, b) in [
            ("BepInEx/plugins/ValheimModding-Jotunn/Jotunn.dll.old", "j"),
            ("BepInEx/plugins/RandyKnapp-EpicLoot/EpicLoot.dll", "e"),
            ("BepInEx/plugins/RandyKnapp-EpicLoot/manifest.json", "{\"name\":\"EpicLoot\",\"version_number\":\"0.10.1\"}"),
            ("BepInEx/plugins/MyBuild/MyBuild.dll", "m"),
            ("BepInEx/config/x.cfg", "[A]\nB = 1\n"),
            ("mods.yml", MODS_YML),
        ] {
            let p = src.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b).unwrap();
        }
        let ts = crate::sources::index::tests::fixture(crate::sources::builtin("valheim").remove(0), crate::sources::index::tests::LISTING);
        let hex = crate::sources::index::tests::fixture(
            crate::sources::builtin("valheim").remove(1),
            r#"[{"name":"BepInExPack_Valheim","owner":"denikson","versions":[{"version_number":"5.4.2360","download_url":"https://h/1.zip","is_active":true}]}]"#,
        );
        let data = root.join("data");
        let p = import_folder(&data, &src, "From r2", &[Arc::new(ts), Arc::new(hex)]).unwrap();
        let got: Vec<(&str, &str, &str, bool)> = p.mods.iter().map(|m| (m.full_name.as_str(), m.version.as_str(), m.source.as_str(), m.enabled)).collect();
        assert_eq!(
            got,
            [
                ("denikson-BepInExPack_Valheim", "5.4.2202", "hexium", true),
                ("RandyKnapp-EpicLoot", "0.10.1", "thunderstore", true),
                ("ValheimModding-Jotunn", "2.9.0", "thunderstore", false),
            ]
        );
        let dir = profile::path(&data, &p.id).unwrap();
        assert!(dir.join("BepInEx/plugins/MyBuild/MyBuild.dll").is_file(), "unmanaged mods come along");
        assert!(src.join("mods.yml").is_file(), "the original is untouched");

        let r2z = root.join("out.r2z");
        assert_eq!(write_r2z(&p, &dir, &r2z).unwrap(), 3);
        let back = read_r2z(&fs::read(&r2z).unwrap()).unwrap();
        assert_eq!(back.r2x.profile_name, "From r2");
        assert_eq!(back.r2x.mods[2].version, R2Version { major: 2, minor: 9, patch: 0 });
        assert!(!back.r2x.mods[2].enabled);
        assert_eq!(back.files.len(), 1);
        let into = root.join("into");
        assert_eq!(write_configs(&into, &back.files).unwrap(), 1);
        assert!(into.join("BepInEx/config/x.cfg").is_file());
        assert_eq!(write_configs(&into, &[("BepInEx/config/../../evil.txt".into(), vec![])]).unwrap(), 0);
        fs::remove_dir_all(&root).unwrap();
    }
}
