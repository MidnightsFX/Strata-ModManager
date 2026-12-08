//! The installed mods: Workshop items Steam or SteamCMD downloaded, and paks put in the game's
//! `Mods` folder by hand. A mod's key is its Workshop id, or `local:<file>` for a loose pak.

use super::game::{Edition, Env};
use super::modlist;
use super::pak::{self, ModInfo};
use super::required::Cache;
use crate::common::mods::{Dependency, InstalledBy, ModRef, ModRow};
use crate::steam::library::{self, InstalledItem};
use crate::util::mtime;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const LOCAL: &str = "local:";

#[derive(Debug, Default)]
pub struct Catalog {
    pub mods: Vec<ModRow>,
    /// Legacy Workshop id → the installed mod ported from it.
    pub ports: HashMap<String, String>,
    pub edition: Edition,
}

impl Catalog {
    pub fn get(&self, key: &str) -> Option<&ModRow> {
        self.mods.iter().find(|m| m.key == key)
    }

    /// The pak the game loads for an installed mod.
    pub fn pak(&self, key: &str) -> Option<PathBuf> {
        self.get(key).filter(|m| m.problem.is_none()).and_then(|m| m.files.first()).map(PathBuf::from)
    }

    /// The key of the mod a mod list line names.
    pub fn key_of(&self, pak: &Path) -> String {
        if let Some(m) = self.mods.iter().find(|m| m.files.iter().any(|f| modlist::same(Path::new(f), pak))) {
            return m.key.clone();
        }
        let folder = pak.parent().and_then(Path::file_name).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        if !folder.is_empty() && folder.chars().all(|c| c.is_ascii_digit()) {
            return folder;
        }
        format!("{LOCAL}{}", pak.file_name().map(|f| f.to_string_lossy()).unwrap_or_default())
    }
}

fn paks(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"))).collect())
        .unwrap_or_default();
    out.sort();
    out
}

pub(super) fn row(key: String, pak: Option<&Path>, info: Option<&ModInfo>, by: InstalledBy, edition: Edition) -> ModRow {
    let stem = pak.and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned());
    let fetch = (!key.starts_with(LOCAL)).then(|| ModRef::workshop(&key));
    // A pak without readable mod info is left unjudged rather than called Legacy.
    let for_enhanced = info.map(ModInfo::for_enhanced);
    ModRow {
        package: info.map(|i| i.folder_name.clone()).filter(|f| !f.is_empty()).or(stem.clone()).unwrap_or_else(|| key.clone()),
        name: info.map(|i| i.name.trim().to_string()).filter(|n| !n.is_empty()).or(stem).unwrap_or_else(|| format!("Workshop item {key}")),
        authors: info.map(|i| i.author.trim()).filter(|a| !a.is_empty()).map(|a| vec![a.to_string()]).unwrap_or_default(),
        description: info.map(|i| pak::plain(&i.description)).unwrap_or_default(),
        website: info.map(|i| i.author_url.trim().to_string()).filter(|u| u.starts_with("http")),
        version: info.map(ModInfo::version),
        latest: None,
        fetch,
        pack_key: (!key.starts_with(LOCAL)).then(|| super::modpack::key_of(&key)),
        installed_by: by,
        enabled: true,
        deprecated: false,
        icon: None,
        preview: None,
        folders: pak.and_then(Path::parent).map(|d| vec![d.display().to_string()]).unwrap_or_default(),
        files: pak.map(|p| vec![p.display().to_string()]).unwrap_or_default(),
        dependencies: Vec::new(),
        load_after: Vec::new(),
        load_before: Vec::new(),
        incompatible_with: Vec::new(),
        supported_versions: for_enhanced.map(|e| vec![if e { "Enhanced" } else { "Legacy" }.to_string()]).unwrap_or_default(),
        supports_current: for_enhanced.is_none_or(|e| e == (edition == Edition::Enhanced)),
        installed_at: pak.and_then(mtime),
        updated: pak.and_then(mtime),
        size: pak.and_then(|p| fs::metadata(p).ok()).map(|m| m.len()),
        linked_path: None,
        problem: pak.is_none().then(|| "Its folder has no .pak file yet: Steam may still be downloading it.".to_string()),
        key,
    }
}

/// Workshop items in `content` (`…/workshop/content/440900`), each a folder named by its id.
fn items(content: &Path, by: InstalledBy, edition: Edition, steam: &HashMap<String, InstalledItem>, seen: &mut HashSet<String>, out: &mut Catalog) {
    let Ok(rd) = fs::read_dir(content) else { return };
    for dir in rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let id = dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        if !id.chars().all(|c| c.is_ascii_digit()) || !seen.insert(id.clone()) {
            continue;
        }
        let pak = paks(&dir).into_iter().next();
        let info = pak.as_deref().and_then(pak::read);
        if let Some(from) = info.as_ref().and_then(ModInfo::ported_from) {
            out.ports.insert(from.to_string(), id.clone());
        }
        let mut m = row(id.clone(), pak.as_deref(), info.as_ref(), by, edition);
        if let Some(i) = steam.get(&id) {
            m.updated = i.time_updated.or(m.updated);
            m.size = i.size.or(m.size);
        }
        out.mods.push(m);
    }
}

pub fn scan(env: &Env, steamcmd_content: Option<&Path>, required: &Cache) -> Catalog {
    let mut out = Catalog { edition: env.edition, ..Default::default() };
    let mut seen = HashSet::new();
    if let Some(content) = env.workshop_dir() {
        let steam = content.ancestors().nth(4).map(|lib| library::workshop_manifest(lib, super::game::APP_ID)).unwrap_or_default();
        items(&content, InstalledBy::Steam, env.edition, &steam, &mut seen, &mut out);
    }
    if let Some(content) = steamcmd_content {
        items(content, InstalledBy::Strata, env.edition, &HashMap::new(), &mut seen, &mut out);
    }
    if let Some(dir) = env.mods_dir() {
        for pak in paks(&dir) {
            let file = pak.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let info = pak::read(&pak);
            out.mods.push(row(format!("{LOCAL}{file}"), Some(&pak), info.as_ref(), InstalledBy::User, env.edition));
        }
    }
    for m in &mut out.mods {
        if let Some(r) = m.fetch.as_ref().and_then(|f| required.get(&f.id)) {
            m.dependencies = r
                .items
                .iter()
                .map(|(id, name)| Dependency { key: id.clone(), name: Some(name.clone()).filter(|n| !n.is_empty()), fetch: Some(ModRef::workshop(id)), ..Default::default() })
                .collect();
        }
    }
    out.mods.sort_by_key(|m| m.name.to_lowercase());
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A Workshop item folder with a pak holding `modinfo.json`.
    pub fn item(content: &Path, id: &str, folder: &str, enhanced: bool, ported_from: &str) {
        let dir = content.join(id);
        fs::create_dir_all(&dir).unwrap();
        let info = format!(
            r#"{{"name": "{folder} v1", "author": "Me", "versionMajor": 1, "steamPublishedFileId": "{ported_from}", "steamWorkshopFileIds": {{"mainClient": "{id}"}}, "folderName": "{folder}", "minimumVersion": "{}"}}"#,
            if enhanced { "Enhanced" } else { "" }
        );
        fs::write(dir.join(format!("{folder}.pak")), [b"\0\0\x05".as_slice(), info.as_bytes(), b"\0\xff"].concat()).unwrap();
    }

    pub fn env(root: &Path) -> Env {
        Env {
            game_dir: Some(root.join("game").display().to_string()),
            workshop_dir: Some(root.join("workshop").display().to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn finds_workshop_items_steamcmd_downloads_and_loose_paks() {
        let root = std::env::temp_dir().join(format!("strata-conan-scan-{}", std::process::id()));
        let ws = root.join("workshop");
        item(&ws, "100", "Alpha", true, "");
        item(&ws, "200", "Beta", true, "50");
        fs::create_dir_all(ws.join("300")).unwrap();
        let cmd = root.join("steamcmd");
        item(&cmd, "200", "Beta", true, "");
        item(&cmd, "400", "Gamma", false, "");
        let mods_dir = root.join("game").join("ConanSandbox").join("Mods");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::write(mods_dir.join("Loose.pak"), b"no info").unwrap();
        fs::write(mods_dir.join(modlist::FILE), "").unwrap();

        let mut required = Cache::new();
        required.insert("100".into(), super::super::required::Requires { updated: None, items: vec![("200".into(), "Beta".into())] });
        let c = scan(&env(&root), Some(&cmd), &required);
        let keys: Vec<(&str, InstalledBy)> = c.mods.iter().map(|m| (m.key.as_str(), m.installed_by)).collect();
        assert_eq!(keys, [("100", InstalledBy::Steam), ("200", InstalledBy::Steam), ("400", InstalledBy::Strata), ("local:Loose.pak", InstalledBy::User), ("300", InstalledBy::Steam)]);
        assert_eq!(c.get("100").unwrap().dependencies[0].key, "200");
        assert_eq!(c.ports.get("50").map(String::as_str), Some("200"));
        assert!(c.get("300").unwrap().problem.is_some());
        assert!(!c.get("400").unwrap().supports_current);
        assert_eq!(c.get("local:Loose.pak").unwrap().name, "Loose");
        assert_eq!(c.key_of(&ws.join("200").join("Beta.pak")), "200");
        assert_eq!(c.key_of(Path::new(r"D:\elsewhere\content\440900\555\X.pak")), "555");
        assert_eq!(c.key_of(Path::new(r"D:\Mods\Y.pak")), "local:Y.pak");
        fs::remove_dir_all(&root).unwrap();
    }
}
