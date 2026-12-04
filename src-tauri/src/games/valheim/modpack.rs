//! Valheim's side of modpacks: settings files live under `BepInEx/config/`, the loader is a
//! BepInEx pack, and installed mods are known by their Thunderstore name or Nexus id.

pub use crate::modpack::*;

use super::install::{is_loader, route, Dest};
use super::profile::InstalledMod;
use crate::files::{rel, walk};
use crate::formats::cfg;
use crate::sources::index::{split_dependency, version_key};
use crate::sources::{SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::{Ctx, Res};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub const CONFIG_DIR: &str = "BepInEx/config/";
/// The settings files the config editor lists and a modpack can carry.
pub const CONFIG_EXTENSIONS: [&str; 6] = ["cfg", "yml", "yaml", "json", "txt", "ini"];

pub fn local_key(m: &InstalledMod) -> String {
    match &m.nexus {
        Some(n) => format!("nexus:{}", n.mod_id),
        None => m.full_name.to_lowercase(),
    }
}

/// Mods a modpack can name: ones that came from a source, not local folders or builds.
pub fn from_source(m: &InstalledMod) -> bool {
    m.linked_path.is_none() && m.source != "local"
}

pub fn is_config_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(CONFIG_DIR) else { return false };
    let ext_ok = rest.rsplit_once('.').is_some_and(|(_, e)| CONFIG_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)));
    ext_ok && !rest.contains('\\') && rest.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

pub fn check(d: &Definition, community: &str) -> Res<()> {
    crate::modpack::check(d, community, is_config_path)
}

pub fn plan(base: &Definition, remote: &Definition, local: &[InstalledMod], needs: &HashMap<String, Vec<String>>, texts: &Texts, mirror: bool) -> Plan {
    let local: Vec<LocalMod> = local
        .iter()
        .map(|m| LocalMod {
            key: local_key(m),
            name: m.full_name.clone(),
            label: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()),
            version: m.version.clone(),
            enabled: m.enabled,
            from_source: from_source(m),
        })
        .collect();
    crate::modpack::plan(base, remote, &local, needs, texts, mirror, is_loader)
}

/// Old BepInExPacks stop starting the game after a game update, while new ones still run old
/// plugins, so a modpack never puts a loader older than `newest` in place.
pub fn keep_loader_current(plan: &mut Plan, newest: &str) {
    let floor = version_key(newest);
    plan.mods.retain_mut(|c| match &c.version {
        Some(v) if is_loader(&c.key) && version_key(v) < floor => {
            let current = c.local.as_deref().is_some_and(|l| version_key(l) >= floor);
            c.version = (!current).then(|| newest.to_string());
            c.version.is_some() || c.enabled.is_some()
        }
        _ => true,
    });
}

pub fn changelog(e: &Edits) -> String {
    crate::modpack::changelog(e, CONFIG_DIR)
}

/// Why a mod cannot be in a modpack, if it cannot.
pub fn unshareable(m: &InstalledMod, sources: &[SourceConfig]) -> Option<&'static str> {
    if m.linked_path.is_some() {
        Some("It is kept in step with a folder on this computer.")
    } else if m.source == "local" {
        Some("It was installed from a file, so others could not download it.")
    } else if m.source == NEXUS && m.nexus.is_none() {
        Some("Strata does not know its Nexus Mods file.")
    } else if !RESERVED.contains(&m.source.as_str()) && !sources.iter().any(|s| s.id == m.source) {
        Some("Its mod source is no longer one of yours.")
    } else {
        None
    }
}

/// The profile's mods from sources and its settings files, less the mods, files and settings the author left out.
pub fn snapshot(dir: &Path, community: &str, mods: &[InstalledMod], sources: &[SourceConfig], exclude_mods: &[String], exclude_files: &[String], exclude_settings: &[SettingRef]) -> Res<Snapshot> {
    let mut d = Definition { format: FORMAT, community: community.to_string(), ..Default::default() };
    let mut unshareable = Vec::new();
    for m in mods {
        if exclude_mods.contains(&local_key(m)) {
            continue;
        }
        if self::unshareable(m, sources).is_some() {
            unshareable.push(m.display_name.clone().unwrap_or_else(|| m.full_name.clone()));
            continue;
        }
        let builtin = RESERVED.contains(&m.source.as_str());
        if let Some(s) = sources.iter().find(|s| !builtin && s.id == m.source && !d.sources.iter().any(|x| x.id == s.id)) {
            d.sources.push(PackSource { id: s.id.clone(), name: s.name.clone(), listing_url: s.listing_url.clone(), api_base: s.api_base.clone() });
        }
        let nexus = m.nexus.as_ref();
        d.mods.push(ModRef {
            source: m.source.clone(),
            name: m.full_name.clone(),
            version: m.version.clone(),
            enabled: m.enabled,
            display_name: m.display_name.clone(),
            mod_id: nexus.map(|n| n.mod_id),
            file_id: nexus.map(|n| n.file_id),
        });
    }
    d.mods.sort_by_key(ModRef::key);
    d.sources.sort_by(|a, b| a.id.cmp(&b.id));
    let (mut blobs, mut too_big) = (HashMap::new(), Vec::new());
    for f in walk(&dir.join(CONFIG_DIR)) {
        let path = rel(dir, &f);
        if !is_config_path(&path) || exclude_files.contains(&path) {
            continue;
        }
        if fs::metadata(&f).map_or(0, |m| m.len()) > MAX_FILE {
            too_big.push(path);
            continue;
        }
        let mut bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let keep_out: Vec<(String, String)> = exclude_settings.iter().filter(|s| s.path == path).map(|s| (s.section.clone(), s.key.clone())).collect();
        if !keep_out.is_empty() && is_cfg(&path) {
            bytes = cfg::remove(&String::from_utf8_lossy(&bytes), &keep_out).into_bytes();
        }
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.insert(sha, bytes);
    }
    d.config.sort_by(|a, b| a.path.cmp(&b.path));
    too_big.sort();
    Ok(Snapshot { definition: d, blobs, unshareable, too_big })
}

/// The definition a Thunderstore-style modpack package stands for: its dependencies at the
/// versions it names, itself, and the config files it carries (returned with their contents).
pub fn from_package(dir: &Path, community: &str, source: &SourceConfig, full_name: &str, version: &str) -> Res<(Definition, Blobs)> {
    let manifest = super::scan::read_manifest(&dir.join("manifest.json")).ok_or_else(|| format!("{full_name} has no manifest.json"))?;
    let mut d = Definition { format: FORMAT, community: community.to_string(), ..Default::default() };
    if ![THUNDERSTORE, HEXIUM].contains(&source.id.as_str()) {
        d.sources.push(PackSource { id: source.id.clone(), name: source.name.clone(), listing_url: source.listing_url.clone(), api_base: source.api_base.clone() });
    }
    let mut seen = HashSet::new();
    let deps = manifest.dependencies.iter().filter_map(|dep| split_dependency(dep));
    for (name, v) in deps.chain([(full_name, version)]) {
        if seen.insert(name.to_lowercase()) {
            d.mods.push(ModRef { source: source.id.clone(), name: name.to_string(), version: v.to_string(), enabled: true, display_name: None, mod_id: None, file_id: None });
        }
    }
    let mut blobs = Vec::new();
    for f in walk(dir) {
        let Dest::Config(path) = route(&rel(dir, &f), full_name) else { continue };
        if !is_config_path(&path) || fs::metadata(&f).map_or(true, |m| m.len() > MAX_FILE) {
            continue;
        }
        let bytes = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        let sha = sha256_hex(&bytes);
        d.config.push(ConfigRef { path, sha256: sha.clone(), size: bytes.len() as u64 });
        blobs.push((sha, bytes));
    }
    d.config.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((d, blobs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn r(name: &str, version: &str, enabled: bool) -> ModRef {
        ModRef { source: THUNDERSTORE.into(), name: name.into(), version: version.into(), enabled, display_name: None, mod_id: None, file_id: None }
    }

    fn def(mods: &[ModRef]) -> Definition {
        Definition { format: FORMAT, community: "valheim".into(), mods: mods.to_vec(), ..Default::default() }
    }

    fn have(name: &str, version: &str, enabled: bool) -> InstalledMod {
        InstalledMod { full_name: name.into(), version: version.into(), source: THUNDERSTORE.into(), enabled, ..Default::default() }
    }

    /// (key, action, version, enabled, conflict, default_on)
    type Row = (String, ModAction, Option<String>, Option<bool>, bool, bool);

    fn mod_plan(base: &[ModRef], remote: &[ModRef], local: &[InstalledMod], mirror: bool) -> Vec<Row> {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        plan(&def(base), &def(remote), local, &HashMap::new(), &texts, mirror)
            .mods
            .into_iter()
            .map(|c| (c.key, c.action, c.version, c.enabled, c.conflict, c.default_on))
            .collect()
    }

    fn row(key: &str, action: ModAction, version: Option<&str>, enabled: Option<bool>, conflict: bool) -> Row {
        (key.into(), action, version.map(str::to_string), enabled, conflict, action != ModAction::Reinstall)
    }

    #[test]
    fn mod_rules() {
        use ModAction::*;
        let a1 = r("O-A", "1.0.0", true);
        let a2 = r("O-A", "2.0.0", true);
        let a1_off = r("O-A", "1.0.0", false);
        let la = |v: &str, on: bool| have("O-A", v, on);
        type Case = (&'static str, Vec<ModRef>, Vec<ModRef>, Vec<InstalledMod>, Vec<Row>);
        // (name, base, remote, local, changes)
        let cases: Vec<Case> = vec![
            ("subscriber's own mod", vec![], vec![], vec![la("1.0.0", true)], vec![]),
            ("new in the pack", vec![], vec![a1_off.clone()], vec![], vec![row("o-a", Install, Some("1.0.0"), Some(false), false)]),
            ("first contact: the pack wins", vec![], vec![a2.clone()], vec![la("1.0.0", false)], vec![row("o-a", Adopt, Some("2.0.0"), Some(true), false)]),
            ("first contact, already equal", vec![], vec![a1.clone()], vec![la("1.0.0", true)], vec![]),
            ("dropped by the pack", vec![a1.clone()], vec![], vec![la("1.0.0", true)], vec![row("o-a", Remove, None, None, false)]),
            ("dropped, subscriber removed it too", vec![a1.clone()], vec![], vec![], vec![]),
            ("removed by the subscriber, unchanged", vec![a1.clone()], vec![a1.clone()], vec![], vec![]),
            ("removed by the subscriber, updated", vec![a1.clone()], vec![a2.clone()], vec![], vec![row("o-a", Reinstall, Some("2.0.0"), Some(true), false)]),
            ("updated by the pack", vec![a1.clone()], vec![a2.clone()], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, false)]),
            ("subscriber pinned another version", vec![a1.clone()], vec![a1.clone()], vec![la("0.9.0", true)], vec![]),
            ("both moved it to the same version", vec![a1.clone()], vec![a2.clone()], vec![la("2.0.0", true)], vec![]),
            ("both moved it apart", vec![a1.clone()], vec![a2.clone()], vec![la("0.9.0", true)], vec![row("o-a", Update, Some("2.0.0"), None, true)]),
            ("switched off by the pack", vec![a1.clone()], vec![a1_off.clone()], vec![la("1.0.0", true)], vec![row("o-a", Toggle, None, Some(false), false)]),
            ("switched off by the subscriber", vec![a1.clone()], vec![a1.clone()], vec![la("1.0.0", false)], vec![]),
            ("updated and switched off", vec![a1.clone()], vec![r("O-A", "2.0.0", false)], vec![la("1.0.0", true)], vec![row("o-a", Update, Some("2.0.0"), Some(false), false)]),
        ];
        for (name, base, remote, local, want) in cases {
            assert_eq!(mod_plan(&base, &remote, &local, false), want, "{name}");
        }
    }

    #[test]
    fn local_linked_loader_and_needed_mods_are_left_alone() {
        let mut local_copy = have("O-A", "0.1.0", true);
        local_copy.source = "local".into();
        let mut linked = have("O-B", "0.1.0", true);
        linked.linked_path = Some("C:/build".into());
        let loader = have("denikson-BepInExPack_Valheim", "5.4.0", true);
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("denikson-BepInExPack_Valheim", "5.4.0", true), r("O-Lib", "1.0.0", true)];
        let remote = [r("O-A", "2.0.0", true), r("O-B", "1.0.0", false), r("denikson-BepInExPack_Valheim", "5.4.1", false)];
        let lib = have("O-Lib", "1.0.0", true);
        let mine = have("Me-Mine", "1.0.0", true);
        let needs = HashMap::from([("me-mine".to_string(), vec!["o-lib".to_string()])]);
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        let p = plan(&def(&base), &def(&remote), &[local_copy, linked, loader, lib, mine], &needs, &texts, false);
        let got: Vec<(&str, ModAction, Option<&str>, Option<bool>)> = p.mods.iter().map(|c| (c.key.as_str(), c.action, c.version.as_deref(), c.enabled)).collect();
        assert_eq!(got, [("denikson-bepinexpack_valheim", ModAction::Update, Some("5.4.1"), None)], "the loader is updated but never switched off; O-Lib is still needed");
    }

    #[test]
    fn an_old_pinned_loader_is_not_put_in_place() {
        let empty = HashMap::new();
        let texts = Texts { blobs: &empty, local: &empty };
        let remote = def(&[r("denikson-BepInExPack_Valheim", "5.4.2202", true), r("O-A", "1.0.0", true)]);
        let versions = |local: &[InstalledMod]| {
            let mut p = plan(&def(&[]), &remote, local, &HashMap::new(), &texts, false);
            keep_loader_current(&mut p, "5.4.2360");
            p.mods.iter().map(|c| (c.key.clone(), c.version.clone())).collect::<Vec<_>>()
        };
        let a = ("o-a".to_string(), Some("1.0.0".to_string()));
        let loader = |v: &str| ("denikson-bepinexpack_valheim".to_string(), Some(v.to_string()));
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2360", true)]), std::slice::from_ref(&a), "the newest stays");
        assert_eq!(versions(&[have("denikson-BepInExPack_Valheim", "5.4.2100", true)]), [loader("5.4.2360"), a.clone()], "an older one goes to the newest");
        assert_eq!(versions(&[]), [loader("5.4.2360"), a], "a new profile gets the newest");
    }

    #[test]
    fn mirror_matches_the_pack() {
        use ModAction::*;
        let base = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)];
        let remote = [r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)];
        let local = [have("O-A", "0.9.0", false), have("Me-Mine", "1.0.0", true)];
        let got = mod_plan(&base, &remote, &local, true);
        assert_eq!(
            got,
            [row("o-a", Update, Some("1.0.0"), Some(true), false), row("o-b", Install, Some("1.0.0"), Some(true), false), row("o-c", Install, Some("1.0.0"), Some(true), false), row("me-mine", Remove, None, None, false)]
        );
    }

    #[test]
    fn nexus_mods_are_known_by_id() {
        let mut n1 = r("Better UI", "2.0", true);
        n1.source = NEXUS.into();
        n1.mod_id = Some(189);
        n1.file_id = Some(1);
        let mut n2 = n1.clone();
        n2.name = "BetterUI_Renamed".into();
        n2.version = "2.1".into();
        let mut l = have("Better UI", "2.0", true);
        l.source = NEXUS.into();
        l.nexus = Some(super::super::profile::NexusRef { mod_id: 189, file_id: 1 });
        assert_eq!(mod_plan(&[n1], &[n2], &[l], false), [row("nexus:189", ModAction::Update, Some("2.1"), None, false)]);
    }

    const B: &str = "[General]\r\n# Setting type: Int32\r\n# Default value: 5\r\nA = 1\r\n# Default value: 5\r\nB = 1\r\n# Default value: 5\r\nC = 1\r\n# Default value: 5\r\nD = 1\r\n";

    fn settings(base: Option<&str>, remote: &str, local: &str) -> Vec<(String, Option<String>, String, bool)> {
        merge_cfg("BepInEx/config/x.cfg", base, remote, local).into_iter().map(|s| (s.key, s.local, s.value, s.conflict)).collect()
    }

    #[test]
    fn cfg_three_way() {
        // A: pack changed, subscriber not -> set. B: subscriber changed, pack not -> keep.
        // C: both changed differently -> conflict. D: both changed alike -> nothing.
        let remote = B.replace("A = 1", "A = 2").replace("C = 1", "C = 2").replace("D = 1", "D = 3.0") + "# Default value: 5\r\nE = 7\r\n";
        let local = B.replace("B = 1", "B = 9").replace("C = 1", "C = 9").replace("D = 1", "D = 3");
        let s = |k: &str, l: Option<&str>, v: &str, c: bool| (k.to_string(), l.map(str::to_string), v.to_string(), c);
        assert_eq!(settings(Some(B), &remote, &local), [s("A", Some("1"), "2", false), s("C", Some("9"), "2", true), s("E", None, "7", false)]);
        // A key new in the pack that the profile still has at its default is the pack's.
        let base_without_e = B;
        let local_e_default = format!("{B}# Default value: 5\r\nE = 5\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_default), [s("E", Some("5"), "7", false)]);
        let local_e_mine = format!("{B}# Default value: 5\r\nE = 6\r\n");
        assert_eq!(settings(Some(base_without_e), &(B.to_string() + "E = 7\r\n"), &local_e_mine), [s("E", Some("6"), "7", true)]);
        // First contact: every value the pack sets differently.
        assert_eq!(settings(None, &remote, &local), [s("A", Some("1"), "2", false), s("B", Some("9"), "1", false), s("C", Some("9"), "2", false), s("E", None, "7", false)]);
    }

    #[test]
    fn values_and_files_compare_by_meaning() {
        assert!(same_value("12.50", "12.5"));
        assert!(same_value(" True", "true"));
        assert!(same_value("Fatal,Error", "Fatal, Error"));
        assert!(!same_value("a", "b"));
        let reordered = "## Settings file was created by plugin X v1.2.4\n[B]\nb = 2\n[General]\nD = 1\nC = 1\nB = 1\nA = 1.0\n";
        let original = format!("## Settings file was created by plugin X v1.2.3\r\n{B}[B]\r\nb = 2\r\n");
        assert!(same_file("BepInEx/config/x.cfg", &original, reordered));
        assert!(!same_file("BepInEx/config/x.cfg", &original, &reordered.replace("b = 2", "b = 3")));
        assert!(same_file("BepInEx/config/x.json", "{\"a\": 1, \"b\": [1,2]}", "\u{feff}{\"b\":[1,2],\"a\":1}"));
        assert!(same_file("BepInEx/config/x.yml", "a: 1\nb: x\n", "b: x\r\na: 1"));
        assert!(same_file("BepInEx/config/x.txt", "a\r\nb\r\n", "a\nb"));
        assert!(!same_file("BepInEx/config/x.txt", "a\nb", "a\nc"));
    }

    #[test]
    fn files_are_created_merged_or_replaced() {
        let sha = |s: &str| sha256_hex(s.as_bytes());
        let cref = |p: &str, t: &str| ConfigRef { path: p.into(), sha256: sha(t), size: t.len() as u64 };
        let (tb, tr) = ("a\n", "b\n");
        let blobs: HashMap<String, String> = [B, &B.replace("A = 1", "A = 2"), tb, tr].iter().map(|t| (sha(t), t.to_string())).collect();
        let base = Definition { config: vec![cref("BepInEx/config/x.cfg", B), cref("BepInEx/config/t.txt", tb), cref("BepInEx/config/u.txt", tb)], ..def(&[]) };
        let remote = Definition {
            config: vec![cref("BepInEx/config/x.cfg", &B.replace("A = 1", "A = 2")), cref("BepInEx/config/t.txt", tr), cref("BepInEx/config/u.txt", tr), cref("BepInEx/config/new.txt", tr)],
            ..def(&[])
        };
        let local: HashMap<String, String> = [("BepInEx/config/x.cfg", B), ("BepInEx/config/t.txt", "a\r\n"), ("BepInEx/config/u.txt", "mine\n")].iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
        let p = plan(&base, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local }, false);
        let got: Vec<(&str, FileAction, bool, usize)> = p.files.iter().map(|f| (f.path.as_str(), f.action, f.conflict, f.settings.len())).collect();
        assert_eq!(
            got,
            [
                ("BepInEx/config/x.cfg", FileAction::Settings, false, 1),
                ("BepInEx/config/t.txt", FileAction::Replace, false, 0),
                ("BepInEx/config/u.txt", FileAction::Replace, true, 0),
                ("BepInEx/config/new.txt", FileAction::Create, false, 0),
            ]
        );
        assert!(p.has_conflicts());
        assert_eq!(p.defaults().len(), 4);
        let unchanged = plan(&remote, &remote, &[], &HashMap::new(), &Texts { blobs: &blobs, local: &local }, false);
        assert_eq!(unchanged.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/new.txt"], "only the file the profile lacks");
    }

    #[test]
    fn failed_entries_keep_their_old_base() {
        let base = def(&[r("O-A", "1.0.0", true), r("O-B", "1.0.0", true)]);
        let remote = def(&[r("O-A", "2.0.0", true), r("O-C", "1.0.0", true)]);
        let next = next_base(&base, &remote, &HashSet::from(["o-a".to_string(), "o-b".to_string(), "o-c".to_string()]), &HashSet::new());
        let mut got: Vec<(String, String)> = next.mods.iter().map(|m| (m.name.clone(), m.version.clone())).collect();
        got.sort();
        assert_eq!(got, [("O-A".to_string(), "1.0.0".to_string()), ("O-B".to_string(), "1.0.0".to_string())]);
        assert_eq!(next_base(&base, &remote, &HashSet::new(), &HashSet::new()), remote);
    }

    #[test]
    fn definitions_are_checked() {
        let mut d = def(&[r("O-A", "1.0.0", true)]);
        assert!(check(&d, "valheim").is_ok());
        assert!(check(&d, "rimworld").is_err());
        d.config.push(ConfigRef { path: "BepInEx/config/../../x.cfg".into(), sha256: "a".repeat(64), size: 1 });
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/plugins/x.dll".into();
        assert!(check(&d, "valheim").is_err());
        d.config[0].path = "BepInEx/config/sub/x.cfg".into();
        assert!(check(&d, "valheim").is_ok());
        d.mods[0].source = "elsewhere".into();
        assert!(check(&d, "valheim").is_err());
        d.sources.push(PackSource { id: "elsewhere".into(), name: "E".into(), listing_url: "https://e.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://e.example".into() });
        assert!(check(&d, "valheim").is_ok());
        let mine = SourceConfig { id: "my-e".into(), name: "E".into(), listing_url: "https://E.example/c/valheim/api/v1/package-listing-index".into(), api_base: String::new() };
        assert_eq!(local_source(&d, "elsewhere", &[mine]).as_deref(), Some("my-e"));
        assert_eq!(local_source(&d, "elsewhere", &[]), None);
        assert_eq!(local_source(&d, "thunderstore", &[]).as_deref(), Some("thunderstore"));
    }

    #[test]
    fn a_package_stands_for_its_dependencies_and_config() {
        let dir = std::env::temp_dir().join(format!("strata-pack-pkg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config/sub")).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Pack","version_number":"1.2.0","dependencies":["denikson-BepInExPack_Valheim-5.4.2202","O-A-1.0.0","O-A-1.0.0"]}"#).unwrap();
        fs::write(dir.join("config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("config/sub/b.yml"), "y: 2\n").unwrap();
        fs::write(dir.join("config/skip.dll"), "no").unwrap();
        fs::write(dir.join("icon.png"), "png").unwrap();
        let ts = crate::sources::builtin("valheim").remove(0);
        let (d, blobs) = from_package(&dir, "valheim", &ts, "Me-Pack", "1.2.0").unwrap();
        let mods: Vec<(&str, &str)> = d.mods.iter().map(|m| (m.name.as_str(), m.version.as_str())).collect();
        assert_eq!(mods, [("denikson-BepInExPack_Valheim", "5.4.2202"), ("O-A", "1.0.0"), ("Me-Pack", "1.2.0")]);
        assert_eq!(d.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.yml"]);
        assert_eq!(blobs.len(), 2);
        assert!(check(&d, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(CONFIG_DIR)).unwrap();
        dir
    }

    #[test]
    fn a_snapshot_leaves_out_what_cannot_or_should_not_travel() {
        let dir = temp("snap");
        fs::create_dir_all(dir.join("BepInEx/config/sub")).unwrap();
        fs::write(dir.join("BepInEx/config/a.cfg"), "[G]\nx = 1\n").unwrap();
        fs::write(dir.join("BepInEx/config/sub/b.json"), "{}").unwrap();
        fs::write(dir.join("BepInEx/config/private.cfg"), "[G]\nwebhook = https://secret\n").unwrap();
        fs::write(dir.join("BepInEx/config/skip.dll"), "no").unwrap();
        let ours = SourceConfig { id: "ours".into(), name: "Ours".into(), listing_url: "https://o.example/c/valheim/api/v1/package-listing-index/".into(), api_base: "https://o.example".into() };
        let mut nexus = have("BetterUI", "2.1", true);
        nexus.source = NEXUS.into();
        nexus.nexus = Some(super::super::profile::NexusRef { mod_id: 189, file_id: 4511 });
        let mut custom = have("Team-Thing", "1.0.0", false);
        custom.source = "ours".into();
        let mut local = have("Me-Build", "0.1.0", true);
        local.source = "local".into();
        let mut linked = have("Me-Linked", "0.1.0", true);
        linked.linked_path = Some("C:/src/Linked".into());
        let mut gone = have("X-Gone", "1.0.0", true);
        gone.source = "removed-source".into();
        let mods = [have("O-A", "1.0.0", true), custom, nexus, local, linked, gone, have("O-Excluded", "1.0.0", true)];
        let s = snapshot(&dir, "valheim", &mods, &[ours], &["o-excluded".into()], &["BepInEx/config/private.cfg".into()], &[]).unwrap();
        let names: Vec<(&str, &str, bool)> = s.definition.mods.iter().map(|m| (m.source.as_str(), m.name.as_str(), m.enabled)).collect();
        assert_eq!(names, [("nexus", "BetterUI", true), ("thunderstore", "O-A", true), ("ours", "Team-Thing", false)]);
        assert_eq!((s.definition.mods[0].mod_id, s.definition.mods[0].file_id), (Some(189), Some(4511)));
        assert_eq!(s.definition.sources.iter().map(|x| x.listing_url.as_str()).collect::<Vec<_>>(), ["https://o.example/c/valheim/api/v1/package-listing-index/"]);
        assert_eq!(s.definition.config.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/sub/b.json"]);
        assert_eq!(s.unshareable, ["Me-Build", "Me-Linked", "X-Gone"]);
        assert!(check(&s.definition, "valheim").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn publishing_ignores_what_bepinex_rewrites() {
        let dir = temp("publish");
        let cfg_path = "BepInEx/config/x.cfg";
        let published = "## Settings file was created by plugin X v1.0.0\r\n\r\n[A]\r\n\r\n# Setting type: Single\r\n# Default value: 1\r\nRange = 12.50\r\n\r\n[B]\r\n\r\n# Default value: true\r\nOn = true\r\n";
        let rewritten = "## Settings file was created by plugin X v1.2.0\n\n[B]\n\n# Default value: true\nOn = True\n\n[A]\n\n# Default value: 1\nRange = 12.5\n\n# Setting type: Int32\n# Default value: 4\nNew = 4\n";
        let base_blobs: HashMap<String, String> = [(sha256_hex(published.as_bytes()), published.to_string()), (sha256_hex(b"{\"a\": 1}"), "{\"a\": 1}".to_string())].into_iter().collect();
        let base = Definition {
            mods: vec![r("O-A", "1.0.0", true), r("O-B", "1.0.0", true), r("O-C", "1.0.0", true)],
            config: vec![
                ConfigRef { path: cfg_path.into(), sha256: sha256_hex(published.as_bytes()), size: published.len() as u64 },
                ConfigRef { path: "BepInEx/config/gone.json".into(), sha256: sha256_hex(b"{\"a\": 1}"), size: 8 },
            ],
            ..def(&[])
        };
        let read = |sha: &str| base_blobs.get(sha).cloned();
        let mods = [have("O-A", "1.0.0", true), have("O-B", "1.0.0", true), have("O-C", "1.0.0", true)];
        fs::write(dir.join(cfg_path), rewritten).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 5\n").unwrap();
        let snap = snapshot(&dir, "valheim", &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read);
        assert_eq!(edits.mods, []);
        assert_eq!(edits.files, [FileEdit { path: "BepInEx/config/gone.json".into(), action: FileEditAction::Remove, settings: vec![] }]);
        assert_eq!(d.config, base.config[..1], "the rewrite keeps the published copy; the all-default file stays out");

        fs::write(dir.join(cfg_path), rewritten.replace("Range = 12.5", "Range = 20")).unwrap();
        fs::write(dir.join("BepInEx/config/defaults.cfg"), "[G]\n# Default value: 5\nSpeed = 6\n").unwrap();
        let mods = [have("O-A", "1.1.0", true), have("O-B", "1.0.0", false), have("O-New", "2.0.0", true)];
        let snap = snapshot(&dir, "valheim", &mods, &[], &[], &[], &[]).unwrap();
        let (d, edits) = to_publish(&base, &snap, read);
        let setting = |s: &str, k: &str, from: Option<&str>, to: &str| SettingEdit { section: s.into(), key: k.into(), from: from.map(str::to_string), to: Some(to.into()) };
        assert_eq!(edits.files.iter().map(|f| (f.path.as_str(), f.action, f.settings.clone())).collect::<Vec<_>>(), [
            ("BepInEx/config/defaults.cfg", FileEditAction::Add, vec![setting("G", "Speed", None, "6")]),
            ("BepInEx/config/gone.json", FileEditAction::Remove, vec![]),
            ("BepInEx/config/x.cfg", FileEditAction::Change, vec![setting("A", "Range", Some("12.50"), "20")]),
        ]);
        assert_eq!(edits.new_files(), ["BepInEx/config/defaults.cfg"]);
        assert_eq!(d.config.len(), 2);
        assert_eq!(
            changelog(&edits),
            "- Updates O-A to 1.1.0\n- Turns O-B off\n- Removes O-C\n- Adds O-New 2.0.0\n- Adds the settings file defaults.cfg\n- Stops sharing gone.json\n- Changes settings in x.cfg"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn excluded_settings_stay_private() {
        let dir = temp("settings");
        let path = "BepInEx/config/x.cfg";
        let text = |hook: &str| format!("[A]\n\n# Default value: 1\nRange = 5\n\n## Where to post.\n# Default value: \nWebhook = {hook}\n");
        let hook = [SettingRef { path: path.into(), section: "A".into(), key: "Webhook".into() }];
        let blob_text = |s: &Snapshot, sha: &str| s.blobs.get(sha).map(|b| String::from_utf8_lossy(b).into_owned());
        fs::write(dir.join(path), text("https://secret/1")).unwrap();
        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &hook).unwrap();
        let (base, edits) = to_publish(&def(&[]), &snap, |_| None);
        let published = blob_text(&snap, &base.config[0].sha256).unwrap();
        assert_eq!(published, "[A]\n\n# Default value: 1\nRange = 5\n\n");
        assert_eq!(edits.files[0].settings.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["Range"]);

        fs::write(dir.join(path), text("https://secret/2")).unwrap();
        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &hook).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()));
        assert!(edits.is_empty(), "a change to a private setting is not published: {edits:?}");

        let snap = snapshot(&dir, "valheim", &[], &[], &[], &[], &[]).unwrap();
        let (_, edits) = to_publish(&base, &snap, |_| Some(published.clone()));
        assert_eq!(edits.files[0].settings, [SettingEdit { section: "A".into(), key: "Webhook".into(), from: None, to: Some("https://secret/2".into()) }]);

        let local = text("https://mine");
        assert!(merge_cfg(path, Some(&published), &published.replace("Range = 5", "Range = 6"), &local).iter().all(|c| c.key != "Webhook"), "a follower keeps their own value");
        fs::remove_dir_all(&dir).unwrap();
    }
}
