//! A profile's logs, and what BepInEx's says went wrong. BepInEx writes `LogOutput.log` into the profile's
//! own BepInEx folder for the game and the dedicated server alike, with Unity's messages in it
//! (the BepInEx packs turn `WriteUnityLog` on), and starts it afresh on each run.

use super::loader::ModLoader;
use crate::common::trouble::{self, excerpt, short, Blame, Finding, LogFile};
use crate::common::Severity;
use std::path::Path;

/// The profile's logs. A second copy running from the profile at the same time, such as a server
/// and the game that joins it, writes BepInEx's `LogOutput.log.1` (up to `.4`), which is left alone once a
/// later start of the profile (`since`) has not written it.
pub fn files(l: &ModLoader, profile_dir: &Path, since: Option<i64>) -> Vec<LogFile> {
    let dir = profile_dir.join(l.root);
    let file = |path| LogFile { label: l.log_label, path, parse: l.parse };
    let mut out = vec![file(dir.join("LogOutput.log"))];
    for n in 1..5 {
        let path = dir.join(format!("{}{n}", l.second_log));
        if crate::util::mtime(&path).is_some_and(|t| since.is_some_and(|s| t >= s)) {
            out.push(file(path));
        }
    }
    out
}

const LEVELS: &[&str] = &["Fatal", "Error", "Warning", "Message", "Info", "Debug"];

/// Log sources that are no plugin.
const NOT_PLUGINS: &[&str] = &["Unity Log", "BepInEx", "HarmonyX", "Harmony", "Preloader", "Console", "MonoMod", "Stderr", "Stdout"];

/// Namespaces of the games (Valheim's, then V Rising's), Unity and the libraries everything uses:
/// no mod is to blame for being on the stack.
const FRAMEWORK: &[&str] = &[
    "System", "UnityEngine", "Unity", "Mono", "MonoMod", "HarmonyLib", "Harmony", "BepInEx", "Microsoft", "TMPro", "Steamworks", "Newtonsoft", "YamlDotNet", "Valheim",
    "SoftReferenceableAssets", "GUIFramework", "Splatform", "PlatformTools", "UserManagement", "Fishlabs", "ProjectM", "Stunlock", "Il2CppInterop", "Il2CppSystem",
];

/// Libraries other mods call into (Valheim's, then V Rising's): an error under them is most
/// likely the caller's.
const LIBRARIES: &[&str] = &["Jotunn", "ServerSync", "ItemManager", "PieceManager", "CreatureManager", "LocalizationManager", "SkillManager", "VampireCommandFramework", "Bloodstone"];

struct Entry<'a> {
    /// Index of its first line.
    line: usize,
    raw: &'a str,
    level: &'a str,
    source: &'a str,
    text: &'a str,
    more: Vec<&'a str>,
}

/// `[Level  :Source] text`.
fn header(line: &str) -> Option<(&str, &str, &str)> {
    let (head, text) = line.strip_prefix('[')?.split_once(']')?;
    let (level, source) = head.split_once(':')?;
    let level = level.trim();
    LEVELS.contains(&level).then(|| (level, source.trim(), text.strip_prefix(' ').unwrap_or(text)))
}

fn entries(text: &str) -> Vec<Entry<'_>> {
    let mut out: Vec<Entry> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        match header(line) {
            Some((level, source, text)) => out.push(Entry { line: i, raw: line, level, source, text, more: Vec::new() }),
            None => {
                if let Some(e) = out.last_mut().filter(|e| e.more.len() < 40) {
                    e.more.push(line);
                }
            }
        }
    }
    out
}

pub fn parse(text: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in entries(text) {
        let found = match e.level {
            _ if e.source == "BepInEx" && matches!(e.level, "Error" | "Fatal" | "Warning") => chainloader(&e).or_else(|| error(&e)),
            "Error" | "Fatal" => error(&e),
            _ => None,
        };
        if let Some(f) = found {
            trouble::add(&mut out, f);
        }
        if out.len() >= 60 {
            break;
        }
    }
    out
}

/// `Name 1.2.3] (guid) at Folder/Plugin.dll because …`, after the `[`.
struct Plugin<'a> {
    name: &'a str,
    version: &'a str,
    guid: Option<&'a str>,
    at: Option<&'a str>,
    rest: &'a str,
}

fn plugin(s: &str) -> Option<Plugin<'_>> {
    let (label, mut rest) = s.split_once(']')?;
    let (name, version) = match label.rsplit_once(' ') {
        Some((n, v)) if v.starts_with(|c: char| c.is_ascii_digit()) => (n, v),
        _ => (label, ""),
    };
    let mut guid = None;
    if let Some(r) = rest.strip_prefix(" (") {
        let (g, r) = r.split_once(')')?;
        guid = Some(g);
        rest = r;
    }
    let mut at = None;
    if let Some(r) = rest.strip_prefix(" at ") {
        let (a, r) = r.split_once(" because ").map_or((r, ""), |(a, r)| (a, r));
        at = Some(a);
        rest = r;
    }
    Some(Plugin { name, version, guid, at, rest: rest.trim_start().trim_start_matches("because ") })
}

/// What the chainloader says about a plugin it did not load.
fn chainloader(e: &Entry) -> Option<Finding> {
    let t = e.text;
    let (p, severity, text) = if let Some(s) = t.strip_prefix("Could not load [") {
        let p = plugin(s)?;
        let text = if let Some(deps) = p.rest.strip_prefix("it has missing dependencies: ") {
            format!("did not load because a mod it needs is missing: {deps}.")
        } else if let Some(other) = p.rest.strip_prefix("it is incompatible with: ") {
            format!("did not load because it does not work with {other}.")
        } else {
            format!("did not load: {}", p.rest)
        };
        (p, Severity::Error, text)
    } else if let Some(s) = t.strip_prefix("Error loading [") {
        let p = plugin(s)?;
        let why = p.rest.trim_start_matches(':').trim();
        (p, Severity::Error, format!("failed while loading: {}", short(why, 200)))
    } else if let Some(s) = t.strip_prefix("Skipping [") {
        let p = plugin(s)?;
        let at = p.at.unwrap_or("its folder");
        let text = if p.rest.starts_with("it has a dependency that was not loaded") {
            (Severity::Error, "did not load because a mod it needs did not load.".to_string())
        } else if let Some(newer) = p.rest.strip_prefix("a newer version exists (") {
            (Severity::Warning, format!("is installed twice: BepInEx skipped {} in {at} for {}.", p.version, newer.trim_end_matches(')')))
        } else {
            let other = p.rest.strip_prefix("a duplicate of it was already loaded from ")?;
            (Severity::Warning, format!("is installed twice: BepInEx skipped the copy in {at} and used the one in {other}."))
        };
        (p, text.0, text.1)
    } else {
        let s = t.strip_prefix("Plugin [")?;
        let p = plugin(s)?;
        let wanted = p.rest.strip_prefix("targets a wrong version of BepInEx (")?.split(')').next().unwrap_or_default();
        (p, Severity::Warning, format!("was made for BepInEx {wanted} and may not work with this one."))
    };
    let mut blame: Vec<Blame> = p.at.map(|a| Blame::File(a.to_string())).into_iter().collect();
    blame.extend(p.guid.map(|g| Blame::Id(g.to_string())));
    blame.push(Blame::Name(p.name.to_string()));
    let alone = format!("{} {text}", p.name);
    Some(Finding::new(severity, blame, text, e.line, excerpt([e.raw], 1)).alone(alone))
}

/// The code a stack frame is in: `at Ns.Type.Method (…)` (Mono) or `Ns.Type:Method (…)` (Unity).
/// None for the game's own code, which has no namespace, and for Harmony's patched copies of it.
fn frame(line: &str) -> Option<String> {
    let l = line.trim();
    let l = l.strip_prefix("at ").unwrap_or(l);
    if l.starts_with('(') || l.starts_with("Rethrow") || l.starts_with("---") {
        return None;
    }
    let code = l.split([' ', '(']).next()?.replace(':', ".");
    let parts = code.split('.').count();
    let root = code.split('.').next()?;
    (parts >= 3 && root.chars().next()?.is_alphabetic() && !FRAMEWORK.contains(&root)).then_some(code)
}

/// An error a plugin logged, or an exception with a plugin's code on its stack.
fn error(e: &Entry) -> Option<Finding> {
    let mut first = strip_time(e.text).trim();
    let mut more = e.more.as_slice();
    if first.is_empty() {
        first = more.first().map(|l| l.trim()).unwrap_or_default();
        more = more.get(1..).unwrap_or_default();
    }
    let frames: Vec<String> = more.iter().filter_map(|l| frame(l)).collect();
    let (libraries, own): (Vec<String>, Vec<String>) = frames.into_iter().partition(|f| LIBRARIES.iter().any(|l| f.split('.').next() == Some(l)));
    let mut blame: Vec<Blame> = Vec::new();
    if !NOT_PLUGINS.contains(&e.source) {
        blame.push(Blame::Name(e.source.to_string()));
    }
    let mut seen = Vec::new();
    for f in own.into_iter().chain(libraries) {
        let root = f.split('.').next().unwrap_or_default().to_string();
        if !seen.contains(&root) {
            seen.push(root);
            blame.push(Blame::Code(f));
        }
    }
    if blame.is_empty() || first.is_empty() {
        return None;
    }
    let crashed = first.contains("Exception") || !seen.is_empty();
    let text = format!("{}: {}", if crashed { "ran into an error" } else { "logged an error" }, short(first, 200));
    let severity = if e.level == "Fatal" { Severity::Error } else { Severity::Warning };
    let lines = std::iter::once(e.raw).chain(e.more.iter().copied());
    Some(Finding::new(severity, blame, text, e.line, excerpt(lines, 12)))
}

/// Valheim starts its own log lines with the date and time: `12/01/2026 09:26:21: `.
fn strip_time(text: &str) -> &str {
    let head = text.get(..24).unwrap_or(text);
    match head.find(": ") {
        Some(i) if head[..i].contains('/') && head[..i].contains(':') && text.starts_with(|c: char| c.is_ascii_digit()) => &text[i + 2..],
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::super::loader::BEPINEX;
    use super::*;
    use crate::common::trouble::{blame, tests::row};

    const SAMPLE: &str = include_str!("../../../tests/fixtures/logs/bepinex.log");

    #[test]
    fn reads_load_failures_errors_and_exceptions_from_a_bepinex_log() {
        let found = parse(SAMPLE);
        let got: Vec<(Severity, &str, u32)> = found.iter().map(|f| (f.severity, f.text.as_str(), f.line)).collect();
        assert_eq!(
            got,
            [
                (Severity::Warning, "is installed twice: BepInEx skipped 2.29.2 in Jotunn/Jotunn.dll for Jotunn 2.30.3 at ValheimModding-Jotunn/Jotunn.dll.", 12),
                (Severity::Error, "did not load because a mod it needs is missing: com.jotunn.jotunn (v2.31.0 or newer).", 13),
                (Severity::Error, "did not load because it does not work with org.bepinex.plugins.valheim_plus.", 14),
                (Severity::Error, "did not load because a mod it needs did not load.", 15),
                (Severity::Warning, "was made for BepInEx 6.0.0 and may not work with this one.", 16),
                (Severity::Error, "failed while loading: Could not load type 'Minimap' from assembly 'assembly_valheim'.", 18),
                (Severity::Warning, "ran into an error: Failed to deserialize internally transferred guild file Úlfheðnar: System.IO.InvalidDataException: Invalid character 769 in guild name", 25),
                (Severity::Warning, "ran into an error: NullReferenceException: Object reference not set to an instance of an object", 28),
                (Severity::Warning, "logged an error: Could not find prefab Wolf_Rider for a saddle.", 37),
            ]
        );
        assert_eq!(found[7].count, 2, "the same exception twice is one finding");
        assert_eq!(found[0].blame[0], Blame::File("Jotunn/Jotunn.dll".into()));
        assert_eq!(found[1].blame, [Blame::Id("com.example.saddleup".into()), Blame::Name("Saddle Up".into())]);
        assert_eq!(found[1].alone.as_deref(), Some("Saddle Up did not load because a mod it needs is missing: com.jotunn.jotunn (v2.31.0 or newer)."));
        assert!(found[7].excerpt.contains("at QuickStackStore.ButtonRenderer"), "{}", found[7].excerpt);
        assert!(!found.iter().any(|f| f.text.contains("occupied slot")), "the game's own errors are no mod's");
        assert!(!found.iter().any(|f| f.text.contains("process filters")), "a plugin left out on purpose is fine");

        let mods = [
            row("ValheimModding-Jotunn", "Jotunn", &["Jotunn.dll"], &["C:/p/BepInEx/plugins/ValheimModding-Jotunn"]),
            row("local:plugins/Jotunn", "Jotunn", &["Jotunn.dll"], &["C:/p/BepInEx/plugins/Jotunn"]),
            row("Owner-SaddleUp", "Saddle Up", &["SaddleUp.dll"], &["C:/p/BepInEx/plugins/SaddleUp"]),
            row("Smoothbrain-Guilds", "Guilds", &["Guilds.dll"], &["C:/p/BepInEx/plugins/Smoothbrain-Guilds"]),
            row("Goldenrevolver-Quick_Stack_Store", "Quick Stack Store", &["QuickStackStore.dll"], &["C:/p/BepInEx/plugins/Goldenrevolver-Quick_Stack_Store"]),
            row("Owner-Wolf_Riders", "Wolf Riders", &["WolfRiders.dll"], &["C:/p/BepInEx/plugins/Owner-Wolf_Riders"]),
        ];
        let to = |i: usize| blame(&mods, &found[i].blame).map(|m| m.key.as_str());
        assert_eq!(to(0), Some("local:plugins/Jotunn"), "the skipped copy, by its folder");
        assert_eq!(to(1), Some("Owner-SaddleUp"));
        assert_eq!(to(6), Some("Smoothbrain-Guilds"));
        assert_eq!(to(7), Some("Goldenrevolver-Quick_Stack_Store"), "its own frames before the test plugin's");
        assert_eq!(to(8), Some("Owner-Wolf_Riders"), "by the name it logs under");
    }

    #[test]
    fn reads_older_messages_without_a_guid() {
        let f = parse("[Error  :   BepInEx] Could not load [Better Archery 1.9.7] because it has missing dependencies: com.jotunn.jotunn\n");
        assert_eq!(f[0].blame, [Blame::Name("Better Archery".into())]);
        assert_eq!(f[0].text, "did not load because a mod it needs is missing: com.jotunn.jotunn.");
        assert_eq!(strip_time("12/01/2026 09:26:21: Trying"), "Trying");
        assert_eq!(strip_time("Plain: text"), "Plain: text");
    }

    #[test]
    fn counts_second_logs_only_from_the_latest_start() {
        let dir = std::env::temp_dir().join(format!("strata-vh-logs-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("BepInEx")).unwrap();
        std::fs::write(dir.join("BepInEx/LogOutput.log.1"), "x").unwrap();
        let now = crate::util::now();
        assert_eq!(files(&BEPINEX, &dir, Some(now - 60)).len(), 2);
        assert_eq!(files(&BEPINEX, &dir, Some(now + 60)).len(), 1);
        assert_eq!(files(&BEPINEX, &dir, None).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
