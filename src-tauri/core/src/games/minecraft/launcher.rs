//! The Minecraft Launcher's side: game versions, Fabric and Quilt loader versions, the version
//! files a loader needs, and the launcher's installations in `launcher_profiles.json`.

use super::game::{Loader, Setup};
use crate::util::{read_json, write_json, Ctx, Res};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC: &str = "https://meta.fabricmc.net/v2";
const QUILT: &str = "https://meta.quiltmc.org/v3";
/// The Store launcher of some years used the second file; the Fabric installer writes both when
/// both are there, and so does Strata.
const PROFILE_FILES: [&str; 2] = ["launcher_profiles.json", "launcher_profiles_microsoft_store.json"];

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "MinecraftVersion")]
pub struct GameVersion {
    pub id: String,
    /// release, snapshot, old_beta or old_alpha.
    pub kind: String,
}

/// Every Minecraft version, newest first.
pub fn game_versions() -> Res<Vec<GameVersion>> {
    let v: Value = crate::net::get_json(MANIFEST)?;
    Ok(v["versions"].as_array().map(|a| a.iter().map(|x| GameVersion { id: text(&x["id"]), kind: text(&x["type"]) }).collect()).unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, rename = "MinecraftLoaderVersion")]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn not_yet(l: Loader) -> String {
    format!("Strata cannot install {} yet: install it with its own installer.", l.name())
}

/// The loader's versions for a Minecraft version, newest first.
pub fn loader_versions(loader: Loader, game: &str) -> Res<Vec<LoaderVersion>> {
    let (base, quilt) = match loader {
        Loader::Vanilla => return Ok(Vec::new()),
        Loader::Fabric => (FABRIC, false),
        Loader::Quilt => (QUILT, true),
        other => return Err(not_yet(other)),
    };
    let list: Vec<Value> = crate::net::get_json(&format!("{base}/versions/loader/{game}"))?;
    let mut out: Vec<LoaderVersion> = list
        .iter()
        .map(|x| {
            let version = text(&x["loader"]["version"]);
            // Quilt's meta has no stable flag; its betas carry a pre-release suffix.
            let stable = if quilt { !version.contains('-') } else { x["loader"]["stable"].as_bool().unwrap_or(false) };
            LoaderVersion { version, stable }
        })
        .collect();
    // Quilt's meta lists its loaders in no useful order.
    out.sort_by_cached_key(|v| Reverse(version_key(&v.version)));
    Ok(out)
}

/// Orders `0.30.2` above `0.30.2-beta.1`, and `beta.10` above `beta.9`.
fn version_key(v: &str) -> (Vec<u64>, bool, Vec<(u64, String)>) {
    let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
    let pre_parts = pre.map(|p| p.split('.').map(|x| x.parse().map_or((0, x.to_string()), |n| (n, String::new()))).collect()).unwrap_or_default();
    (core.split('.').map(|n| n.parse().unwrap_or(0)).collect(), pre.is_none(), pre_parts)
}

/// The newest stable version, or the newest when none is stable.
pub fn newest(list: &[LoaderVersion]) -> Option<&LoaderVersion> {
    list.iter().find(|v| v.stable).or_else(|| list.first())
}

/// The launcher's version id for the setup, writing the loader's version file into `versions/`
/// first when it is not there. The launcher downloads the game and the loader's libraries itself.
pub fn ensure_version(mc_dir: &Path, s: &Setup) -> Res<String> {
    if s.version.is_empty() {
        return Err("Choose a Minecraft version for this profile under Profiles → Version and loader.".into());
    }
    let (base, prefix) = match s.loader {
        Loader::Vanilla => return Ok(s.version.clone()),
        Loader::Fabric => (FABRIC, "fabric"),
        Loader::Quilt => (QUILT, "quilt"),
        other => return installed_version(mc_dir, s).ok_or_else(|| format!("Install {} for Minecraft {} with its own installer first, into this .minecraft folder.", other.name(), s.version)),
    };
    let lv = match &s.loader_version {
        Some(v) => v.clone(),
        None => newest(&loader_versions(s.loader, &s.version)?).map(|v| v.version.clone()).ok_or_else(|| format!("{} has no version for Minecraft {}.", s.loader.name(), s.version))?,
    };
    let id = format!("{prefix}-loader-{lv}-{}", s.version);
    let json_path = version_file(mc_dir, &id);
    if !json_path.is_file() {
        let v: Value = crate::net::get_json(&format!("{base}/versions/loader/{}/{lv}/profile/json", s.version))?;
        if text(&v["id"]) != id {
            return Err(format!("{} sent a version file for {}, not {id}.", s.loader.name(), text(&v["id"])));
        }
        write_json(&json_path, &v)?;
        // The launcher wants a jar beside each version file; a loader's is empty.
        let jar = json_path.with_extension("jar");
        if !jar.exists() {
            fs::write(&jar, b"").ctx(|| format!("Could not write {}", jar.display()))?;
        }
    }
    Ok(id)
}

/// The newest NeoForge or Forge version that its installer put into `versions/` for the setup's
/// Minecraft version, such as `neoforge-21.1.77` or `1.20.1-forge-47.3.0`.
fn installed_version(mc_dir: &Path, s: &Setup) -> Option<String> {
    let name = s.loader.name().to_lowercase();
    fs::read_dir(mc_dir.join("versions"))
        .ok()?
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let lower = id.to_lowercase();
            let (before, after) = lower.split_once(&format!("{name}-"))?;
            // "neoforge-…" also holds "forge-".
            if s.loader == Loader::Forge && before.ends_with("neo") {
                return None;
            }
            let v: Value = read_json(&version_file(mc_dir, &id)).ok()?;
            (v["inheritsFrom"] == s.version.as_str()).then(|| (version_key(after), id))
        })
        .max()
        .map(|(_, id)| id)
}

fn version_file(mc_dir: &Path, id: &str) -> PathBuf {
    mc_dir.join("versions").join(id).join(format!("{id}.json"))
}

pub struct Installation<'a> {
    pub key: String,
    pub name: &'a str,
    pub version_id: &'a str,
    pub game_dir: &'a Path,
}

fn profile_files(mc_dir: &Path) -> Vec<PathBuf> {
    let found: Vec<PathBuf> = PROFILE_FILES.iter().map(|f| mc_dir.join(f)).filter(|p| p.is_file()).collect();
    if found.is_empty() {
        vec![mc_dir.join(PROFILE_FILES[0])]
    } else {
        found
    }
}

fn read_profiles(path: &Path) -> Res<Value> {
    if path.is_file() {
        read_json(path)
    } else {
        Ok(json!({ "profiles": {}, "settings": {}, "version": 3 }))
    }
}

fn profiles_of(root: &mut Value) -> Res<&mut Map<String, Value>> {
    let o = root.as_object_mut().ok_or("The launcher's profiles file is not what Strata expects.")?;
    o.entry("profiles").or_insert_with(|| json!({})).as_object_mut().ok_or_else(|| "The launcher's profiles file is not what Strata expects.".into())
}

/// Writes the file, first keeping a copy of it as it was before Strata ever changed it.
fn write_profiles(path: &Path, root: &Value) -> Res<()> {
    let original = path.with_file_name(format!("{}.strata-original", path.file_name().unwrap_or_default().to_string_lossy()));
    if path.is_file() && !original.exists() {
        fs::copy(path, &original).ctx(|| format!("Could not back up {}", path.display()))?;
    }
    write_json(path, root)
}

/// Whether the launcher already has the installation as it should be.
pub fn has_installation(mc_dir: &Path, i: &Installation) -> bool {
    profile_files(mc_dir).iter().all(|f| {
        let Ok(root) = read_profiles(f) else { return false };
        let e = &root["profiles"][&i.key];
        e["lastVersionId"] == i.version_id && e["gameDir"] == i.game_dir.display().to_string() && e["name"] == i.name
    })
}

/// Adds or updates the installation, marked as just used so the launcher selects it.
pub fn write_installation(mc_dir: &Path, i: &Installation, now: i64) -> Res<()> {
    for f in profile_files(mc_dir) {
        let mut root = read_profiles(&f)?;
        let profiles = profiles_of(&mut root)?;
        // The launcher stamps an installation that has no `lastUsed`, such as one a loader's
        // installer added, with the time it starts, which would select that one instead.
        for other in profiles.values_mut().filter_map(Value::as_object_mut) {
            other.entry("lastUsed").or_insert_with(|| json!(iso_time(0)));
        }
        let e = profiles.entry(i.key.clone()).or_insert_with(|| json!({ "created": iso_time(now), "icon": "Crafting_Table" }));
        let Some(e) = e.as_object_mut() else { return Err("The launcher's profiles file is not what Strata expects.".into()) };
        e.insert("name".into(), json!(i.name));
        e.insert("type".into(), json!("custom"));
        e.insert("lastVersionId".into(), json!(i.version_id));
        e.insert("gameDir".into(), json!(i.game_dir.display().to_string()));
        e.insert("lastUsed".into(), json!(iso_time(now)));
        write_profiles(&f, &root)?;
    }
    Ok(())
}

pub fn remove_installation(mc_dir: &Path, key: &str) -> Res<()> {
    for f in profile_files(mc_dir).into_iter().filter(|f| f.is_file()) {
        let mut root = read_profiles(&f)?;
        if profiles_of(&mut root)?.remove(key).is_some() {
            write_profiles(&f, &root)?;
        }
    }
    Ok(())
}

/// The launcher's time format: `2026-12-04T10:20:30.000Z`.
pub fn iso_time(secs: i64) -> String {
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's days-to-civil algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_versions_sort_newest_first() {
        let mut list = ["0.24.0", "0.30.0-beta.8", "0.30.2", "0.30.2-beta.1", "0.29.2", "0.30.0-beta.10"];
        list.sort_by_cached_key(|v| Reverse(version_key(v)));
        assert_eq!(list, ["0.30.2", "0.30.2-beta.1", "0.30.0-beta.10", "0.30.0-beta.8", "0.29.2", "0.24.0"]);
    }

    #[test]
    fn neoforge_and_forge_use_what_their_installer_wrote() {
        let dir = std::env::temp_dir().join(format!("strata-mc-installed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (id, game) in [("neoforge-21.1.77", "1.21.1"), ("neoforge-21.1.100", "1.21.1"), ("neoforge-21.4.5", "1.21.4"), ("1.20.1-forge-47.3.0", "1.20.1"), ("fabric-loader-0.16.14-1.21.1", "1.21.1")] {
            let f = version_file(&dir, id);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, format!(r#"{{"id":"{id}","inheritsFrom":"{game}"}}"#)).unwrap();
        }
        let setup = |loader, version: &str| Setup { version: version.into(), loader, loader_version: None };
        assert_eq!(ensure_version(&dir, &setup(Loader::NeoForge, "1.21.1")).unwrap(), "neoforge-21.1.100");
        assert_eq!(ensure_version(&dir, &setup(Loader::Forge, "1.20.1")).unwrap(), "1.20.1-forge-47.3.0");
        assert!(ensure_version(&dir, &setup(Loader::Forge, "1.21.1")).is_err());
        assert!(ensure_version(&dir, &setup(Loader::NeoForge, "1.20.1")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn times_read_as_the_launcher_writes_them() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_time(86_400), "1970-01-02T00:00:00.000Z");
        assert_eq!(iso_time(951_782_400), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_time(1_796_380_830), "2026-12-04T10:40:30.000Z");
    }

    #[test]
    fn installations_are_added_kept_and_removed() {
        let dir = std::env::temp_dir().join(format!("strata-mc-launcher-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(PROFILE_FILES[0]);
        let before = r#"{"profiles":{"abc":{"name":"","type":"latest-release","lastVersionId":"latest-release"}},"settings":{"locale":"en-us"},"version":3}"#;
        fs::write(&file, before).unwrap();
        let game_dir = dir.join("instance");
        let i = Installation { key: "strata-test".into(), name: "Test (Strata)", version_id: "fabric-loader-0.16.14-1.21.4", game_dir: &game_dir };
        assert!(!has_installation(&dir, &i));
        write_installation(&dir, &i, 0).unwrap();
        assert!(has_installation(&dir, &i));
        let v: Value = read_json(&file).unwrap();
        assert_eq!((v["profiles"]["abc"]["type"].as_str(), v["settings"]["locale"].as_str()), (Some("latest-release"), Some("en-us")));
        assert_eq!(v["profiles"]["strata-test"]["lastUsed"], "1970-01-01T00:00:00.000Z");
        assert_eq!(v["profiles"]["abc"]["lastUsed"], "1970-01-01T00:00:00.000Z");
        assert_eq!(fs::read_to_string(dir.join("launcher_profiles.json.strata-original")).unwrap(), before);

        let mut edited = v.clone();
        edited["profiles"]["strata-test"]["javaArgs"] = json!("-Xmx4G");
        write_json(&file, &edited).unwrap();
        write_installation(&dir, &Installation { version_id: "1.21.4", ..i }, 60).unwrap();
        let v: Value = read_json(&file).unwrap();
        assert_eq!((v["profiles"]["strata-test"]["javaArgs"].as_str(), v["profiles"]["strata-test"]["lastVersionId"].as_str()), (Some("-Xmx4G"), Some("1.21.4")));
        remove_installation(&dir, "strata-test").unwrap();
        let v: Value = read_json(&file).unwrap();
        assert!(v["profiles"].get("strata-test").is_none() && v["profiles"].get("abc").is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "live: asks the Fabric and Quilt meta servers"]
    fn writes_fabric_and_quilt_version_files() {
        let dir = std::env::temp_dir().join(format!("strata-mc-versions-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for loader in [Loader::Fabric, Loader::Quilt] {
            let list = loader_versions(loader, "1.21.4").unwrap();
            assert!(newest(&list).is_some_and(|v| v.stable), "{loader:?}: {list:?}");
            let id = ensure_version(&dir, &Setup { version: "1.21.4".into(), loader, loader_version: None }).unwrap();
            let v: Value = read_json(&version_file(&dir, &id)).unwrap();
            assert_eq!((v["inheritsFrom"].as_str(), v["id"].as_str()), (Some("1.21.4"), Some(id.as_str())));
            assert!(version_file(&dir, &id).with_extension("jar").is_file());
        }
        assert!(game_versions().unwrap().iter().any(|v| v.id == "1.21.4" && v.kind == "release"));
        assert!(ensure_version(&dir, &Setup { version: "1.21.4".into(), loader: Loader::NeoForge, loader_version: None }).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
