//! What a profile's game log and crash reports say went wrong. Minecraft writes `logs/latest.log`
//! afresh on each run in the profile folder (its game folder), and a crash adds a report to
//! `crash-reports/`. Fabric and Quilt list the mods they refused to load, Forge and NeoForge the
//! dependencies that are missing, and Mixin names the mod whose change to the game failed.

use crate::common::trouble::{self, excerpt, short, Blame, Finding, LogFile};
use crate::common::Severity;
use std::path::Path;

/// A crash report belongs to the last run when the log was last written about when it was.
const SAME_RUN_SECS: i64 = 30;

pub fn files(profile_dir: &Path) -> Vec<LogFile> {
    let log = profile_dir.join("logs").join("latest.log");
    let log_time = crate::util::mtime(&log);
    let mut out = vec![LogFile { label: "Game log", path: log, parse }];
    let newest = std::fs::read_dir(profile_dir.join("crash-reports"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .filter_map(|p| Some((crate::util::mtime(&p)?, p)))
        .max();
    if let Some((_, path)) = newest.filter(|(t, _)| log_time.is_none_or(|l| *t >= l - SAME_RUN_SECS)) {
        out.push(LogFile { label: "Crash report", path, parse });
    }
    out
}

const LEVELS: &[&str] = &["FATAL", "ERROR", "WARN", "INFO", "DEBUG", "TRACE"];

/// Packages of the game, its loaders and the libraries everything uses.
const FRAMEWORK: &[&str] = &[
    "net.minecraft.", "com.mojang.", "net.fabricmc.", "org.quiltmc.", "net.minecraftforge.", "net.neoforged.", "cpw.mods.", "org.spongepowered.", "java.", "javax.", "jdk.",
    "sun.", "com.sun.", "org.lwjgl.", "io.netty.", "com.google.", "org.apache.", "it.unimi.", "org.objectweb.", "kotlin.", "kotlinx.", "scala.", "com.llamalad7.", "org.slf4j.",
    "oshi.", "com.electronwill.", "net.jodah.", "org.joml.", "com.ibm.", "org.jetbrains.",
];

/// Resource namespaces that are no mod.
const NOT_MODS: &[&str] = &["minecraft", "c", "forge", "neoforge", "fabric", "quilt", "realms", "http", "https", "file", "jar", "union"];

struct Entry<'a> {
    line: usize,
    level: &'a str,
    text: &'a str,
    lines: Vec<&'a str>,
}

/// `[time] [thread/LEVEL]: text`, `[time] [thread/LEVEL] (logger): text` or Forge's
/// `[time] [thread/LEVEL] [logger/MARKER]: text`.
fn header(line: &str) -> Option<(&str, &str)> {
    if !line.starts_with('[') {
        return None;
    }
    let (_, after) = line.split_once("] [")?;
    let (thread, rest) = after.split_once(']')?;
    let level = thread.rsplit_once('/')?.1;
    if !LEVELS.contains(&level) {
        return None;
    }
    Some((level, rest.split_once(": ").map_or(rest, |(_, t)| t)))
}

fn entries(text: &str) -> Vec<Entry<'_>> {
    let mut out: Vec<Entry> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        match header(line) {
            Some((level, text)) => out.push(Entry { line: i, level, text, lines: vec![line] }),
            None => {
                if let Some(e) = out.last_mut().filter(|e| e.lines.len() < 200) {
                    e.lines.push(line);
                }
            }
        }
    }
    out
}

pub fn parse(text: &str) -> Vec<Finding> {
    if text.starts_with("---- Minecraft Crash Report ----") {
        return crash(text);
    }
    let mut out = Vec::new();
    for e in entries(text) {
        let mut said = false;
        for (i, line) in e.lines.iter().enumerate() {
            if let Some(f) = loader_line(line, e.line + i) {
                trouble::add(&mut out, f);
                said = true;
            }
        }
        if matches!(e.level, "ERROR" | "FATAL") && !said {
            if let Some(f) = error(&e) {
                trouble::add(&mut out, f);
            }
        }
        if out.len() >= 60 {
            break;
        }
    }
    out
}

/// A line where the loader says which mod it would not load, and why.
fn loader_line(line: &str, at: usize) -> Option<Finding> {
    let t = line.trim().trim_start_matches("- ").trim();
    if let Some(rest) = t.strip_prefix("Mod '") {
        // Fabric and Quilt: Mod 'Name' (id) 1.0 requires … of …, which is missing!
        let (name, rest) = rest.split_once("' (")?;
        let (id, rest) = rest.split_once(") ")?;
        let (_, why) = rest.split_once(' ')?;
        let severity = if ["requires", "is incompatible with", "breaks"].iter().any(|v| why.starts_with(v)) {
            Severity::Error
        } else if why.starts_with("conflicts with") {
            Severity::Warning
        } else {
            return None;
        };
        let text = format!("{}.", why.trim_end_matches(['!', '.']));
        return Some(Finding::new(severity, vec![Blame::Id(id.into()), Blame::Name(name.into())], text.clone(), at, excerpt([line], 1)).alone(format!("{name} {text}")));
    }
    if let Some(rest) = t.split_once("Could not find required mod: ").map(|(_, r)| r) {
        // Older Fabric: Could not find required mod: x requires {y @ [*]}
        let (id, need) = rest.split_once(" requires ")?;
        let need = need.trim_matches(['{', '}']).replace(" @ ", " ");
        let text = format!("needs {need}, which is missing.");
        return Some(Finding::new(Severity::Error, vec![Blame::Id(id.into())], text.clone(), at, excerpt([line], 1)).alone(format!("{id} {text}")));
    }
    if t.starts_with("Mod ID: '") {
        // Forge and NeoForge: Mod ID: 'x', Requested by: 'y', Expected range: '[1,)', Actual version: '[MISSING]'
        let field = |name: &str| t.split_once(&format!("{name}: '")).and_then(|(_, r)| r.split_once('\'')).map(|(v, _)| v);
        let (dep, by, range, actual) = (field("Mod ID")?, field("Requested by")?, field("Expected range").unwrap_or("any"), field("Actual version").unwrap_or("[MISSING]"));
        let text = if actual == "[MISSING]" { format!("needs {dep} {range}, which is not installed.") } else { format!("needs {dep} {range}, but {actual} is installed.") };
        return Some(Finding::new(Severity::Error, vec![Blame::Id(by.into())], text.clone(), at, excerpt([line], 1)).alone(format!("{by} {text}")));
    }
    None
}

/// The mod ids, jars and code a stack trace and its messages name, most telling first.
fn blames(lines: &[&str]) -> Vec<Blame> {
    let (mut ids, mut jars, mut code) = (Vec::new(), Vec::new(), Vec::new());
    let mut id = |s: &str| {
        let s = s.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        if !s.is_empty() && !NOT_MODS.contains(&s) && !ids.contains(&Blame::Id(s.into())) {
            ids.push(Blame::Id(s.into()));
        }
    };
    for l in lines {
        for marker in ["from mod ", "provided by '", "-- MOD "] {
            if let Some((_, r)) = l.split_once(marker) {
                id(r.split([' ', '\'', ',', ']', ')']).next().unwrap_or_default());
            }
        }
        let t = l.trim();
        let Some(f) = t.strip_prefix("at ") else { continue };
        let call = f.split('(').next().unwrap_or_default();
        // Fabric names a mixin's handler handler$abc000$modid$method.
        let parts: Vec<&str> = call.rsplit('.').next().unwrap_or_default().split('$').collect();
        if parts.len() >= 4 && parts[1].len() == 6 && parts[1].ends_with(|c: char| c.is_ascii_digit()) {
            id(parts[2]);
        }
        if let Some(jar) = f.split(['[', '~']).find_map(|s| s.split([':', ']', '%', '!']).next().filter(|j| j.ends_with(".jar"))) {
            let jar = jar.rsplit(['/', '\\']).next().unwrap_or(jar);
            if !jar.starts_with("minecraft") && !jar.starts_with("fabric-loader") && !jar.starts_with("client-") && !jars.contains(&Blame::File(jar.into())) {
                jars.push(Blame::File(jar.into()));
            }
        }
        if call.matches('.').count() >= 2 && !FRAMEWORK.iter().any(|p| call.starts_with(p)) && code.len() < 6 {
            code.push(Blame::Code(call.to_string()));
        }
    }
    ids.into_iter().chain(jars).chain(code).collect()
}

/// An error with a mod's id, jar or code in it.
fn error(e: &Entry) -> Option<Finding> {
    let mut blame = blames(&e.lines);
    // Resource ids start with the namespace of the mod that owns them: create:brass_ingot.
    if let Some(ns) = e.text.split(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == '[' || c == '(').find_map(|w| {
        let (ns, path) = w.split_once(':')?;
        let ok = !ns.is_empty() && !path.is_empty() && ns.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == '.');
        (ok && path.starts_with(|c: char| c.is_ascii_lowercase()) && !NOT_MODS.contains(&ns)).then_some(ns)
    }) {
        blame.push(Blame::Id(ns.into()));
    }
    if blame.is_empty() {
        return None;
    }
    let mixin = e.lines.iter().any(|l| l.contains("Mixin"));
    let what = if mixin { "failed to change the game's code" } else { "ran into an error" };
    let severity = if mixin || e.level == "FATAL" { Severity::Error } else { Severity::Warning };
    Some(Finding::new(severity, blame, format!("{what}: {}", short(e.text.trim(), 200)), e.line, excerpt(e.lines.iter().copied(), 12)))
}

/// What a crash report says: the cause loaders name, or the crash itself.
fn crash(text: &str) -> Vec<Finding> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some(f) = loader_line(l, i) {
            trouble::add(&mut out, f);
        }
    }
    if !out.is_empty() {
        return out;
    }
    let description = lines.iter().find_map(|l| l.strip_prefix("Description: ")).unwrap_or("Unexpected error").trim();
    let start = lines.iter().position(|l| l.starts_with("Description: ")).map_or(0, |i| i + 1);
    let Some(at) = (start..lines.len()).find(|&i| !lines[i].trim().is_empty()) else { return out };
    let end = (at..lines.len()).find(|&i| lines[i].starts_with("A detailed walkthrough")).unwrap_or(lines.len());
    let mut blame = blames(&lines[at..end]);
    let suspects = lines.iter().position(|l| l.starts_with("Suspected Mod"));
    for l in suspects.map_or(&[][..], |i| &lines[i + 1..(i + 6).min(lines.len())]) {
        // Forge: Sodium (sodium), Version: 0.5.3
        if let Some(id) = l.split_once(" (").and_then(|(_, r)| r.split_once("),")).map(|(id, _)| id) {
            blame.insert(0, Blame::Id(id.into()));
        }
    }
    let exception = short(lines[at].trim(), 200);
    let text = format!("crashed the game ({description}): {exception}");
    let alone = format!("The game crashed ({description}): {exception}");
    out.push(Finding::new(Severity::Error, blame, text, at, excerpt(lines[at..end].iter().copied(), 14)).alone(alone));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::trouble::{blame, tests::row};

    const FABRIC_LOG: &str = include_str!("../../../tests/fixtures/logs/fabric-latest.log");
    const FORGE_LOG: &str = include_str!("../../../tests/fixtures/logs/forge-latest.log");
    const CRASH: &str = include_str!("../../../tests/fixtures/logs/crash-report.txt");

    fn mods() -> Vec<crate::common::mods::ModRow> {
        vec![
            row("sodium-extra", "Sodium Extra", &["mods/sodium-extra-0.5.1.jar"], &["mods"]),
            row("iris", "Iris", &["mods/iris-mc1.20.1-1.6.4.jar"], &["mods"]),
            row("rei", "Roughly Enough Items", &["mods/RoughlyEnoughItems-12.0.684.jar"], &["mods"]),
            row("create", "Create", &["mods/create-1.20.1-0.5.1.f.jar"], &["mods"]),
            row("betterend", "Better End", &["mods/better-end-4.0.10.jar"], &["mods"]),
        ]
    }

    #[test]
    fn reads_what_fabric_refused_to_load_and_mod_errors() {
        let found = parse(FABRIC_LOG);
        let got: Vec<(Severity, &str, u32)> = found.iter().map(|f| (f.severity, f.text.as_str(), f.line)).collect();
        assert_eq!(
            got,
            [
                (Severity::Error, "requires any version of fabric-api, which is missing.", 10),
                (Severity::Error, "is incompatible with any version of mod 'OptiFabric' (optifabric), but a matching version is present: 1.13.24.", 11),
                (Severity::Error, "failed to change the game's code: Mixin apply for mod betterend failed betterend.mixins.client.json:BiomeColorsMixin from mod betterend -> net.minecraft.class_324: InvalidInjectionException Critical injection failure", 16),
                (Severity::Warning, "ran into an error: Couldn't parse data file create:recipes/crushing/brass_ore from create:recipes/crushing/brass_ore.json", 20),
            ]
        );
        let mods = mods();
        let to = |i: usize| blame(&mods, &found[i].blame).map(|m| m.key.as_str());
        assert_eq!((to(0), to(1), to(2), to(3)), (Some("sodium-extra"), Some("iris"), Some("betterend"), Some("create")));
        assert!(!found.iter().any(|f| f.text.contains("recommends")), "a recommendation is no problem");
    }

    #[test]
    fn reads_missing_dependencies_from_forge() {
        let found = parse(FORGE_LOG);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].text, "needs architectury [9.1.12,), which is not installed.");
        assert_eq!(found[1].text, "needs cloth_config [11.1,), but 10.0.96 is installed.");
        assert_eq!((found[0].blame[0].clone(), found[0].line), (Blame::Id("rei".into()), 4));
        assert_eq!(found[0].alone.as_deref(), Some("rei needs architectury [9.1.12,), which is not installed."));
    }

    #[test]
    fn reads_the_cause_of_a_crash() {
        let found = parse(CRASH);
        assert_eq!(found.len(), 1);
        let f = &found[0];
        assert_eq!(f.text, "crashed the game (Initializing game): java.lang.RuntimeException: Could not execute entrypoint stage 'client' due to errors, provided by 'iris' at 'net.coderbot.iris.fabric.IrisFabricClient'!");
        assert_eq!(f.alone.as_deref().map(|a| a.starts_with("The game crashed (Initializing game)")), Some(true));
        assert_eq!((f.severity, f.line), (Severity::Error, 7));
        assert_eq!(blame(&mods(), &f.blame).map(|m| m.key.as_str()), Some("iris"));
        assert!(!f.excerpt.contains("A detailed walkthrough"));
    }

    #[test]
    fn keeps_a_crash_report_only_from_the_last_run() {
        let dir = std::env::temp_dir().join(format!("strata-mc-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crash-reports")).unwrap();
        std::fs::write(dir.join("crash-reports/crash-2026-12-01_10.00.00-client.txt"), CRASH).unwrap();
        assert_eq!(files(&dir).iter().map(|f| f.label).collect::<Vec<_>>(), ["Game log", "Crash report"], "no log yet");
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/latest.log"), "").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(dir.join("crash-reports/crash-2026-12-01_10.00.00-client.txt")).unwrap().set_modified(old).unwrap();
        assert_eq!(files(&dir).len(), 1, "a later run wrote the log");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
