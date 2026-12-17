//! What a profile folder holds: mod jars, resource packs and shader packs, and the problems
//! among them.

use super::game::{Loader, Setup};
use super::jar::{self, Info};
use crate::common::mods::{Dependency, InstalledBy, Issue, IssueKind, LoaderInfo, ModRef, ModRow, Scan};
use crate::common::Severity;
use crate::sources::modrinth::MODRINTH;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Added to a file's name to turn it off, as other Minecraft launchers do.
pub const DISABLED: &str = ".disabled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Mods,
    ResourcePacks,
    ShaderPacks,
}

impl Slot {
    pub const ALL: [Slot; 3] = [Slot::Mods, Slot::ResourcePacks, Slot::ShaderPacks];

    pub fn dir(self) -> &'static str {
        match self {
            Slot::Mods => "mods",
            Slot::ResourcePacks => "resourcepacks",
            Slot::ShaderPacks => "shaderpacks",
        }
    }

    /// From a Modrinth project type.
    pub fn of_type(project_type: &str) -> Option<Slot> {
        match project_type {
            "mod" => Some(Slot::Mods),
            "resourcepack" => Some(Slot::ResourcePacks),
            "shader" => Some(Slot::ShaderPacks),
            _ => None,
        }
    }

    /// From a CurseForge class of Minecraft content.
    pub fn of_class(class: u32) -> Option<Slot> {
        match class {
            6 => Some(Slot::Mods),
            12 => Some(Slot::ResourcePacks),
            6552 => Some(Slot::ShaderPacks),
            _ => None,
        }
    }

    fn holds(self, path: &Path, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        match self {
            Slot::Mods => lower.ends_with(".jar"),
            _ => lower.ends_with(".zip") || path.is_dir(),
        }
    }
}

/// A file Strata installed, and where it came from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Installed {
    /// Its path in the profile, such as `mods/sodium-fabric-0.6.13.jar`, without `.disabled`.
    pub file: String,
    pub fetch: ModRef,
    pub name: String,
    pub version: String,
    /// The Minecraft versions its source says it is for.
    pub game_versions: Vec<String>,
    pub installed_at: i64,
    /// Its page on CurseForge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// A mod or pack in a profile folder.
#[derive(Debug, Clone)]
pub struct Found {
    pub slot: Slot,
    /// Its path in the profile, without `.disabled`.
    pub file: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub size: u64,
    pub info: Info,
    /// Its mod id when that is its own among the profile's mods, else its `file`.
    pub key: String,
}

/// What jars and packs say about themselves, by path, while their size and time stay the same.
pub type Cache = HashMap<PathBuf, (u64, i64, Info)>;

fn read_info(slot: Slot, path: &Path, size: u64, cache: &mut Cache) -> Info {
    let mtime = crate::util::mtime(path).unwrap_or(0);
    if let Some((s, t, info)) = cache.get(path) {
        if (*s, *t) == (size, mtime) {
            return info.clone();
        }
    }
    let info = if path.is_dir() {
        let v = fs::read_to_string(path.join("pack.mcmeta")).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(s.trim_start_matches('\u{feff}')).ok());
        Info { description: v.map(|v| jar::plain_text(&v["pack"]["description"])).unwrap_or_default(), ..Default::default() }
    } else {
        match fs::File::open(path) {
            Ok(f) if slot == Slot::Mods => jar::read_jar(std::io::BufReader::new(f)),
            Ok(f) => jar::read_pack(std::io::BufReader::new(f)),
            Err(_) => Info::default(),
        }
    };
    cache.insert(path.to_path_buf(), (size, mtime, info.clone()));
    info
}

/// Every mod and pack in the profile folder `dir`, by slot and name.
pub fn files(dir: &Path, cache: &mut Cache) -> Vec<Found> {
    let mut out = Vec::new();
    for slot in Slot::ALL {
        let Ok(rd) = fs::read_dir(dir.join(slot.dir())) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let (base, enabled) = match name.strip_suffix(DISABLED) {
                Some(b) => (b.to_string(), false),
                None => (name.clone(), true),
            };
            let path = e.path();
            if !slot.holds(&path, &base) {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let info = read_info(slot, &path, size, cache);
            let file = format!("{}/{base}", slot.dir());
            out.push(Found { slot, key: file.clone(), file, path, enabled, size, info });
        }
    }
    let mut taken = std::collections::HashSet::new();
    for f in out.iter_mut().filter(|f| !f.info.id.is_empty()) {
        if taken.insert(f.info.id.clone()) {
            f.key = f.info.id.clone();
        }
    }
    out
}

/// Where a file is on disk when on or off.
pub fn path_of(dir: &Path, file: &str, enabled: bool) -> PathBuf {
    let p = dir.join(file);
    if enabled {
        p
    } else {
        PathBuf::from(format!("{}{DISABLED}", p.display()))
    }
}

fn label(f: &Found) -> String {
    Some(f.info.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| f.file.rsplit('/').next().unwrap_or_default().to_string())
}

/// The mod that is or provides `id`: its key and whether it is on, preferring one that is on.
pub(super) fn provider<'a>(found: &'a [Found], id: &str) -> Option<&'a Found> {
    let mut all = found.iter().filter(|f| f.info.id == id || f.info.provides.iter().any(|p| p == id));
    let first = all.next()?;
    Some(if first.enabled { first } else { all.find(|f| f.enabled).unwrap_or(first) })
}

/// What Minecraft versions to name in a warning: the newest few.
fn some_versions(v: &[String]) -> String {
    let shown: Vec<&str> = v.iter().rev().take(3).map(String::as_str).collect();
    let more = if v.len() > 3 { " and others" } else { "" };
    format!("{}{more}", shown.into_iter().rev().collect::<Vec<_>>().join(", "))
}

/// The rows and problems of a profile. `latest` holds newer versions found for files, by file.
pub fn scan(found: &[Found], setup: &Setup, records: &[Installed], latest: &HashMap<String, String>) -> Scan {
    let mut mods = Vec::new();
    let mut issues = Vec::new();
    let jars_on = found.iter().any(|f| f.slot == Slot::Mods && f.enabled);
    if jars_on && setup.loader == Loader::Vanilla {
        issues.push(Issue::new(Severity::Error, IssueKind::LoaderMissing, None, "This profile runs no mod loader, so its mods do not load. Choose one under Profiles → Version and loader.".into()));
    }
    for f in found {
        let record = records.iter().find(|r| r.file == f.file);
        let mut deps = Vec::new();
        for id in &f.info.depends {
            let have = provider(found, id);
            deps.push(Dependency {
                key: have.map_or_else(|| id.clone(), |h| h.key.clone()),
                name: have.map(label),
                fetch: have.is_none().then(|| ModRef::new(MODRINTH, id, None)),
                ..Default::default()
            });
            if !f.enabled {
                continue;
            }
            match have {
                Some(h) if h.enabled => {}
                Some(h) => issues.push(Issue::new(Severity::Error, IssueKind::DependencyDisabled, Some(&f.key), format!("Needs {}, which is off.", label(h))).other(&h.key)),
                None => {
                    let mut i = Issue::new(Severity::Error, IssueKind::MissingDependency, Some(&f.key), format!("Needs {id}, which is not installed.")).other(id);
                    i.fetch = Some(ModRef::new(MODRINTH, id, None));
                    issues.push(i);
                }
            }
        }
        let game_versions = record.map(|r| r.game_versions.clone()).unwrap_or_default();
        let supports_current = game_versions.is_empty() || setup.version.is_empty() || game_versions.contains(&setup.version);
        if f.enabled {
            if let Some(made_for) = f.info.loader.filter(|l| setup.loader != Loader::Vanilla && !setup.loader.loads(*l)) {
                issues.push(Issue::new(Severity::Error, IssueKind::WrongVersion, Some(&f.key), format!("Made for {}, but this profile runs {}.", made_for.name(), setup.loader.name())));
            } else if !supports_current {
                issues.push(Issue::new(Severity::Warning, IssueKind::WrongVersion, Some(&f.key), format!("Made for Minecraft {}, not {}.", some_versions(&game_versions), setup.version)));
            }
            if let Some(first) = found.iter().find(|o| o.enabled && !f.info.id.is_empty() && o.info.id == f.info.id && o.key != f.key) {
                if first.key == f.info.id {
                    issues.push(Issue::new(Severity::Error, IssueKind::DuplicateFiles, Some(&f.key), format!("The same mod as {}: the game refuses to start with both.", label(first))).other(&first.key));
                }
            }
        }
        let name = Some(f.info.name.clone()).filter(|n| !n.is_empty()).or_else(|| record.map(|r| r.name.clone())).unwrap_or_else(|| label(f));
        mods.push(ModRow {
            key: f.key.clone(),
            package: if f.info.id.is_empty() { f.file.clone() } else { f.info.id.clone() },
            name,
            authors: f.info.authors.clone(),
            description: f.info.description.clone(),
            website: f.info.website.clone(),
            version: Some(f.info.version.clone()).filter(|v| !v.is_empty()).or_else(|| record.map(|r| r.version.clone())),
            latest: latest.get(&f.file).cloned(),
            fetch: record.map(|r| r.fetch.clone()),
            pack_key: record.and_then(super::modpack::record_key),
            installed_by: if record.is_some() { InstalledBy::Strata } else { InstalledBy::User },
            enabled: f.enabled,
            deprecated: false,
            icon: None,
            preview: None,
            folders: vec![f.slot.dir().to_string()],
            files: vec![f.file.clone()],
            dependencies: deps,
            load_after: Vec::new(),
            load_before: Vec::new(),
            incompatible_with: Vec::new(),
            supported_versions: game_versions,
            supports_current,
            installed_at: record.map(|r| r.installed_at),
            updated: None,
            size: Some(f.size),
            linked_path: None,
            problem: None,
        });
    }
    let loader = (setup.loader != Loader::Vanilla).then(|| LoaderInfo {
        name: setup.loader.name().to_string(),
        present: true,
        version: setup.loader_version.clone(),
        managed: true,
        detail: (!setup.version.is_empty()).then(|| format!("Minecraft {}", setup.version)),
    });
    Scan { mods, loader, issues, hidden: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::minecraft::jar::tests::zip_of;

    fn put(dir: &Path, file: &str, body: &[u8]) {
        let p = dir.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }

    fn fabric(id: &str, depends: &str) -> Vec<u8> {
        zip_of(&[("fabric.mod.json", format!(r#"{{"id":"{id}","version":"1.0","depends":{{{depends}}}}}"#).as_bytes())])
    }

    #[test]
    fn finds_mods_packs_and_their_problems() {
        let dir = std::env::temp_dir().join(format!("strata-mc-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        put(&dir, "mods/a.jar", &fabric("alpha", r#""beta":"*","gamma":"*","fabricloader":">=0.16""#));
        put(&dir, "mods/b.jar.disabled", &fabric("beta", ""));
        put(&dir, "mods/c-copy.jar", &fabric("alpha", ""));
        put(&dir, "mods/notes.txt", b"not a mod");
        put(&dir, "resourcepacks/pack.zip", &zip_of(&[("pack.mcmeta", br#"{"pack":{"description":"Nice"}}"#)]));
        put(&dir, "shaderpacks/shader.zip.disabled", b"zip");

        let found = files(&dir, &mut Cache::new());
        let keys: Vec<(&str, bool)> = found.iter().map(|f| (f.key.as_str(), f.enabled)).collect();
        assert_eq!(keys, [("alpha", true), ("beta", false), ("mods/c-copy.jar", true), ("resourcepacks/pack.zip", true), ("shaderpacks/shader.zip", false)]);

        let record = Installed { file: "mods/a.jar".into(), fetch: ModRef::new(MODRINTH, "P1", Some("V1".into())), game_versions: vec!["1.20.1".into()], ..Default::default() };
        let setup = Setup { version: "1.21.4".into(), loader: Loader::Fabric, loader_version: None };
        let s = scan(&found, &setup, &[record], &HashMap::from([("mods/a.jar".to_string(), "2.0".to_string())]));
        let kinds: Vec<(Option<&str>, IssueKind)> = s.issues.iter().map(|i| (i.key.as_deref(), i.kind)).collect();
        assert_eq!(
            kinds,
            [
                (Some("alpha"), IssueKind::DependencyDisabled),
                (Some("alpha"), IssueKind::MissingDependency),
                (Some("alpha"), IssueKind::WrongVersion),
                (Some("mods/c-copy.jar"), IssueKind::DuplicateFiles),
            ]
        );
        let alpha = s.mods.iter().find(|m| m.key == "alpha").unwrap();
        assert_eq!((alpha.installed_by, alpha.latest.as_deref(), alpha.supports_current), (InstalledBy::Strata, Some("2.0"), false));
        assert_eq!(s.mods.iter().find(|m| m.key == "resourcepacks/pack.zip").unwrap().description, "Nice");

        let vanilla = scan(&found, &Setup { loader: Loader::Vanilla, ..setup }, &[], &HashMap::new());
        assert_eq!(vanilla.issues[0].kind, IssueKind::LoaderMissing);
        fs::remove_dir_all(&dir).unwrap();
    }
}
