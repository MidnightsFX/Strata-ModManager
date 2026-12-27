//! What Hell2Modding's log says went wrong. It names a mod by its folder, `Owner-Name`, in its own
//! messages and in the paths of Lua errors.

use crate::common::trouble::{self, excerpt, short, Blame, Finding};
use crate::common::Severity;

struct Entry<'a> {
    /// Index of its first line.
    line: usize,
    error: bool,
    text: &'a str,
    raw: Vec<&'a str>,
}

/// `[12:20:05.1234567][ERROR/lua_manager.cpp:391] text`, as the level and the text. Two threads
/// logging at once can write one line's start into another's: `[[time][…] time][…] text`.
fn header(line: &str) -> Option<(&str, &str)> {
    let line = match line.strip_prefix("[[") {
        Some(inner) => inner.split_once("] ")?.1,
        None => line.strip_prefix('[')?,
    };
    let (time, rest) = line.split_once("][")?;
    let (from, text) = rest.split_once(']')?;
    let level = from.split_once('/')?.0;
    (time.starts_with(|c: char| c.is_ascii_digit()) && level.bytes().all(|b| b.is_ascii_uppercase())).then(|| (level, text.strip_prefix(' ').unwrap_or(text)))
}

/// The warnings and errors, with the lines that follow each.
fn entries(text: &str) -> Vec<Entry<'_>> {
    let mut out: Vec<Entry> = Vec::new();
    let mut open = false;
    for (line, raw) in text.lines().enumerate() {
        match header(raw) {
            Some((level, text)) => {
                open = matches!(level, "ERROR" | "WARNING" | "FATAL");
                if open {
                    out.push(Entry { line, error: level != "WARNING", text, raw: vec![raw] });
                }
            }
            // The rest of the line the one above was written into.
            None if load_failure(raw).is_some() => {
                open = true;
                out.push(Entry { line, error: true, text: raw, raw: vec![raw] });
            }
            None => {
                if let Some(e) = out.last_mut().filter(|e| open && e.raw.len() < 40) {
                    e.raw.push(raw);
                }
            }
        }
    }
    out
}

/// The mod and the reason in `Owner-Mod-1.0.0 failed to load: reason`.
fn load_failure(text: &str) -> Option<(&str, &str)> {
    let (id, why) = text.split_once(" failed to load: ")?;
    let (id, _version) = id.rsplit_once('-')?;
    (!id.contains(char::is_whitespace)).then_some((id, why))
}

pub fn parse(text: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let entries = entries(text);
    // The error that stopped a mod loading is also logged by itself, before or after.
    let stopped: Vec<&str> = entries.iter().filter_map(|e| Some(load_failure(e.text)?.1)).collect();
    for e in entries.iter().filter(|e| !stopped.contains(&e.text)) {
        if let Some(f) = refused(e).or_else(|| failed(e)) {
            trouble::add(&mut out, f);
        }
        if out.len() >= 60 {
            break;
        }
    }
    out
}

/// What the loader says about a mod or a file it did not load.
fn refused(e: &Entry) -> Option<Finding> {
    let t = e.text;
    if let (Some((id, _)), true) = (t.split_once(" (file path: "), t.ends_with("does not exist in the filesystem. Not loading it.")) {
        // Also said of a mod that isn't there at all, which the mods that need it are told apart for.
        let text = "did not load because it has no main.lua.".to_string();
        return Some(Finding::new(Severity::Error, vec![Blame::Id(id.to_string())], text, e.line, excerpt(e.raw.iter().copied(), 12)));
    }
    let (severity, id, text) = if let Some((id, why)) = load_failure(t) {
        (Severity::Error, id, format!("failed to load: {}", short(&without_folders(why), 200)))
    } else if let Some((id, dep)) = t.strip_prefix("Can't load ").and_then(|r| r.split_once(" because it's missing ")) {
        (Severity::Error, id, format!("did not load because {} is missing or did not load.", dep.trim()))
    } else if let Some((folder, _)) = t.strip_prefix("Bad folder name (").and_then(|r| r.split_once(')')) {
        (Severity::Warning, folder, format!("is in a folder named {folder}, and Hell2Modding wants Owner-Name, with one dash."))
    } else if let Some(id) = t.strip_prefix("Cyclic Dependency: ") {
        (Severity::Error, id.trim(), "and a mod it needs both need each other.".to_string())
    } else {
        let (path, rest) = t.strip_prefix("[SJSON] ").unwrap_or(t).strip_prefix("File '")?.split_once("' has the same name as the vanilla file '")?;
        let vanilla = rest.split('\'').next()?.rsplit(['/', '\\']).next()?;
        (Severity::Warning, mods_in(path).first()?.to_owned(), format!("has a file named like the game's own {vanilla}, which was left out."))
    };
    let alone = format!("{id} {text}");
    Some(Finding::new(severity, vec![Blame::Id(id.to_string())], text, e.line, excerpt(e.raw.iter().copied(), 12)).alone(alone))
}

/// An error in a mod's code, also what `rom.log.error` does.
fn failed(e: &Entry) -> Option<Finding> {
    if !e.error {
        return None;
    }
    let mut blame: Vec<&str> = e.raw.iter().flat_map(|l| mods_in(l)).collect();
    let text = format!("ran into an error: {}", short(&without_folders(e.text), 200));
    let mut seen = Vec::new();
    blame.retain(|b| !seen.contains(b) && { seen.push(*b); true });
    // Everything calls into these, so what called them is more telling.
    blame.sort_by_key(|b| b.starts_with("SGG_Modding-"));
    if blame.is_empty() {
        return None;
    }
    let blame = blame.into_iter().map(|b| Blame::Id(b.to_string())).collect();
    Some(Finding::new(Severity::Warning, blame, text, e.line, excerpt(e.raw.iter().copied(), 12)))
}

/// The mods whose folders the paths in a line go through, in order.
fn mods_in(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (i, _) in line.match_indices("plugins") {
        let rest = &line[i + "plugins".len()..];
        let rest = rest.strip_prefix("_data").unwrap_or(rest);
        let Some(rest) = rest.strip_prefix(['/', '\\']) else { continue };
        let folder = rest.split(['/', '\\']).next().unwrap_or_default();
        if rest.len() > folder.len() {
            out.push(folder);
        }
    }
    out
}

/// A Lua error without the folders before a mod's: `…/plugins/Owner-Mod/main.lua:3: what` is
/// `Owner-Mod/main.lua:3: what`.
fn without_folders(text: &str) -> String {
    let first = text.lines().next().unwrap_or_default();
    match mods_in(first).first().and_then(|id| first.find(id)) {
        Some(i) => first[i..].to_string(),
        None => first.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From a real run, with a mod turned off that two others need and a few broken ones.
    const SAMPLE: &str = include_str!("../../../tests/fixtures/logs/hell2modding.log");

    #[test]
    fn reads_load_failures_once_each() {
        let found = parse(SAMPLE);
        let got: Vec<(Severity, &Blame, &str, u32)> = found.iter().map(|f| (f.severity, &f.blame[0], f.text.as_str(), f.line)).collect();
        let id = |id: &str| Blame::Id(id.into());
        assert_eq!(
            got,
            [
                (Severity::Warning, &id("NoDash"), "is in a folder named NoDash, and Hell2Modding wants Owner-Name, with one dash.", 5),
                (Severity::Error, &id("SGG_Modding-ModUtil"), "did not load because it has no main.lua.", 16),
                (Severity::Error, &id("Jowday-DamageMeter"), "did not load because SGG_Modding-ModUtil is missing or did not load.", 19),
                (Severity::Error, &id("NoDash"), "failed to load: NoDash\\main.lua:1: attempt to index global 'log' (a nil value)", 24),
                (Severity::Error, &id("PonyWarrior-PonyMenu"), "did not load because SGG_Modding-ModUtil is missing or did not load.", 29),
                (Severity::Error, &id("Tester-Broken"), "failed to load: Tester-Broken\\main.lua:2: attempt to index local 'x' (a nil value)", 34),
                (Severity::Error, &id("Tester-Logs"), "failed to load: Tester-Logs\\main.lua:2: something went wrong here", 38),
                (Severity::Error, &id("Nobody-Nothing"), "did not load because it has no main.lua.", 46),
                (Severity::Error, &id("Tester-NeedsMissing"), "did not load because Nobody-Nothing is missing or did not load.", 47),
            ]
        );
        assert!(found[1].alone.is_none(), "a mod that is not installed is told by the ones that need it");
        assert!(found[6].excerpt.contains("in function 'error'"));
    }

    #[test]
    fn blames_the_mod_that_called_a_library() {
        let found = parse(
            "[18:02:11.0000001][ERROR/lua_manager.cpp:391] C:\\p\\ReturnOfModding\\plugins\\SGG_Modding-ModUtil\\main.lua:9: bad\nstack traceback:\n\
             \t...\\ReturnOfModding\\plugins\\SGG_Modding-ModUtil\\main.lua:9: in function 'wrap'\n\
             \t...\\ReturnOfModding\\plugins\\Jowday-DamageMeter\\scripts\\ready.lua:30: in main chunk\n\
             [18:02:12.0000001][ERROR/data.cpp:664] File 'C:\\p\\ReturnOfModding\\plugins_data\\Me-Mod\\Traits.sjson' has the same name as the vanilla file 'Game\\Text\\Traits.sjson'\n\
             [18:02:13.0000001][ERROR/renderer.cpp:12] Nothing of any mod\n",
        );
        assert_eq!(found[0].blame, [Blame::Id("Jowday-DamageMeter".into()), Blame::Id("SGG_Modding-ModUtil".into())]);
        assert_eq!(found[0].text, "ran into an error: SGG_Modding-ModUtil\\main.lua:9: bad");
        assert_eq!(found[1].blame, [Blame::Id("Me-Mod".into())]);
        assert_eq!(found[1].text, "has a file named like the game's own Traits.sjson, which was left out.");
        assert_eq!(found.len(), 2);
    }
}
