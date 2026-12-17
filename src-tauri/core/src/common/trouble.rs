//! Trouble a game reported itself, in the logs and crash reports it left after it ran. A game
//! names a profile's logs (`LogFile`), each with the parser for its format. A parser turns the
//! text into findings that name the mod responsible the way the log does (`Blame`); here they are
//! matched to the profile's mods and become problems of the mod list.

use super::mods::{Issue, IssueKind, ModRow};
use super::process;
use super::Severity;
use crate::context::{Core, Event};
use crate::util::{read_json, write_json, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ts_rs::TS;

/// A log of a profile, and how to read it.
pub struct LogFile {
    /// What it is, such as "BepInEx log".
    pub label: &'static str,
    pub path: PathBuf,
    pub parse: Parser,
}

pub type Parser = fn(&str) -> Vec<Finding>;

/// A name a log gives the mod responsible.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Blame {
    /// One of its files, a DLL or a jar, maybe after the folder it is in.
    File(String),
    /// Its id: a BepInEx plugin GUID or a Minecraft mod id.
    Id(String),
    /// Its name as the loader shows it, or the name it logs under.
    Name(String),
    /// Where in its code it went wrong: a namespace or package, then a type.
    Code(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub severity: Severity,
    /// The most telling first.
    pub blame: Vec<Blame>,
    /// Follows the name of the mod to blame: "did not load: it needs …".
    pub text: String,
    /// The whole message when no mod of the profile is to blame; without it the finding is left
    /// out, as most errors no mod is blamed for are the game's own.
    pub alone: Option<String>,
    pub excerpt: String,
    /// Counted from 1.
    pub line: u32,
    /// How many times the log says it.
    pub count: u32,
}

impl Finding {
    pub fn new(severity: Severity, blame: Vec<Blame>, text: String, line: usize, excerpt: String) -> Self {
        Finding { severity, blame, text, alone: None, excerpt, line: line as u32 + 1, count: 1 }
    }

    pub fn alone(mut self, message: String) -> Self {
        self.alone = Some(message);
        self
    }
}

/// Where in a log a problem was found.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogSpot {
    pub label: String,
    pub path: String,
    pub line: u32,
    pub excerpt: String,
    pub count: u32,
    /// Set on the problems the user hid.
    pub hidden: Option<Hide>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Hide {
    /// Until the game runs again.
    Dismissed,
    /// In every profile of the game, until the user shows it again.
    Ignored,
}

/// Lines of a log, for the log viewer.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogView {
    pub label: String,
    pub path: String,
    /// The line number of `lines[0]`, counted from 1.
    pub first: u32,
    pub lines: Vec<String>,
    pub total: u32,
}

/// Findings collapse into one when they say the same about the same mod.
pub fn add(out: &mut Vec<Finding>, f: Finding) {
    match out.iter_mut().find(|o| o.text == f.text && o.blame.first() == f.blame.first()) {
        Some(o) => o.count += 1,
        None => out.push(f),
    }
}

/// At most `n` lines of an entry of a log, each cut short, for an excerpt.
pub fn excerpt<'a>(lines: impl IntoIterator<Item = &'a str>, n: usize) -> String {
    let lines: Vec<&str> = lines.into_iter().take(n).map(str::trim_end).collect();
    let end = lines.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
    lines[..end].iter().map(|l| short(l, 240)).collect::<Vec<_>>().join("\n")
}

pub fn short(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_string(),
    }
}

const TOO_BIG: u64 = 128 * 1024 * 1024;

struct Parsed {
    len: u64,
    modified: Option<SystemTime>,
    findings: Vec<Finding>,
}

fn cache() -> &'static Mutex<HashMap<PathBuf, Parsed>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Parsed>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// What a log says, read again only when it changed, and when it was last written.
fn findings(file: &LogFile) -> Option<(Vec<Finding>, i64)> {
    let meta = fs::metadata(&file.path).ok()?;
    let (len, modified) = (meta.len(), meta.modified().ok());
    let written = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = cache.get(&file.path).filter(|p| p.len == len && p.modified == modified) {
        return Some((p.findings.clone(), written));
    }
    let found = if len > TOO_BIG { Vec::new() } else { (file.parse)(&String::from_utf8_lossy(&fs::read(&file.path).ok()?)) };
    cache.insert(file.path.clone(), Parsed { len, modified, findings: found.clone() });
    Some((found, written))
}

/// The problems the logs show with the mods `mods`, and apart from them the ones the user hid
/// (`hide`), which `data` (the game's data folder) keeps. A finding is left out once the mod it
/// blames is off, or was installed or updated after the log was written.
pub fn issues(data: &Path, files: &[LogFile], mods: &[ModRow]) -> (Vec<Issue>, Vec<Issue>) {
    let mut out: Vec<Issue> = Vec::new();
    for file in files {
        let Some((found, written)) = findings(file) else { continue };
        for f in found {
            let to_blame = blame(mods, &f.blame);
            let message = match to_blame {
                Some(m) if !m.enabled || m.installed_at.is_some_and(|t| t > written) => continue,
                Some(m) => format!("{} {}", m.name, f.text),
                None => match &f.alone {
                    Some(a) => a.clone(),
                    None => continue,
                },
            };
            let key = to_blame.map(|m| m.key.as_str());
            if let Some(same) = out.iter_mut().find(|i| i.key.as_deref() == key && i.message == message) {
                if let Some(log) = same.log.as_mut() {
                    log.count += f.count;
                }
                continue;
            }
            let log = LogSpot { label: file.label.to_string(), path: file.path.display().to_string(), line: f.line, excerpt: f.excerpt, count: f.count, hidden: None };
            out.push(Issue { log: Some(log), ..Issue::new(f.severity, IssueKind::Logged, key, message) });
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.severity));
    let hidden = Hidden::load(data);
    for i in &mut out {
        let Some(log) = i.log.as_mut() else { continue };
        log.hidden = if hidden.ignored.contains(&i.message) {
            Some(Hide::Ignored)
        } else if hidden.dismissed.iter().any(|d| d.message == i.message && d.path == log.path && first_line(Path::new(&d.path)).as_ref() == Some(&d.run)) {
            Some(Hide::Dismissed)
        } else {
            None
        };
    }
    let (mut hid, mut shown): (Vec<Issue>, Vec<Issue>) = out.into_iter().partition(|i| i.log.as_ref().is_some_and(|l| l.hidden.is_some()));
    shown.truncate(50);
    hid.truncate(50);
    (shown, hid)
}

/// The log problems the user hid from a game's profiles.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Hidden {
    /// Messages hidden in every profile.
    ignored: Vec<String>,
    dismissed: Vec<Dismissed>,
}

/// A problem hidden until its log is started afresh.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Dismissed {
    path: String,
    /// The log's first line when it was dismissed. BepInEx and Minecraft begin a log with the time
    /// the run started, so another first line is another run; a log's modified time is no help, as
    /// it moves on while the same run goes on writing.
    run: String,
    message: String,
}

impl Hidden {
    fn path(data: &Path) -> PathBuf {
        data.join("hidden-log-problems.json")
    }

    fn load(data: &Path) -> Hidden {
        read_json(&Hidden::path(data)).unwrap_or_default()
    }

    /// Loads, changes and saves it, forgetting the dismissals of logs started afresh since.
    fn edit(data: &Path, f: impl FnOnce(&mut Hidden) -> Res<()>) -> Res<()> {
        static EDIT: Mutex<()> = Mutex::new(());
        let _one = EDIT.lock().unwrap_or_else(|e| e.into_inner());
        let mut h = Hidden::load(data);
        h.dismissed.retain(|d| first_line(Path::new(&d.path)).as_ref() == Some(&d.run));
        f(&mut h)?;
        write_json(&Hidden::path(data), &h)
    }
}

/// The start of a log's first line.
fn first_line(path: &Path) -> Option<String> {
    let mut head = Vec::new();
    fs::File::open(path).ok()?.take(1024).read_to_end(&mut head).ok()?;
    let text = String::from_utf8_lossy(&head);
    Some(text.lines().next().unwrap_or_default().to_string())
}

/// Hides a problem one of `files` shows: with `ignore`, in every profile of the game and every
/// later run; otherwise until the game runs again.
pub fn hide(data: &Path, files: &[LogFile], path: &str, message: &str, ignore: bool) -> Res<()> {
    let file = files.iter().find(|f| Path::new(path) == f.path).ok_or("That is not one of this profile's logs.")?;
    Hidden::edit(data, |h| {
        if ignore {
            if !h.ignored.iter().any(|m| m == message) {
                h.ignored.push(message.to_string());
            }
            return Ok(());
        }
        let run = first_line(&file.path).ok_or_else(|| format!("Could not read {}", file.path.display()))?;
        let d = Dismissed { path: file.path.display().to_string(), run, message: message.to_string() };
        if !h.dismissed.contains(&d) {
            h.dismissed.push(d);
        }
        Ok(())
    })
}

/// Shows a hidden problem again, wherever it was hidden.
pub fn unhide(data: &Path, message: &str) -> Res<()> {
    Hidden::edit(data, |h| {
        h.ignored.retain(|m| m != message);
        h.dismissed.retain(|d| d.message != message);
        Ok(())
    })
}

/// What changes when a log does, to tell whether to look at them again.
pub fn stamp(files: &[LogFile]) -> String {
    files
        .iter()
        .filter_map(|f| {
            let m = fs::metadata(&f.path).ok()?;
            let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
            Some(format!("{}:{}:{t}", f.path.display(), m.len()))
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// About `around` lines each side of `line` of one of `files`.
pub fn view(files: &[LogFile], path: &str, line: u32, around: u32) -> Res<LogView> {
    let file = files.iter().find(|f| Path::new(path) == f.path).ok_or("That is not one of this profile's logs.")?;
    let bytes = fs::read(&file.path).map_err(|e| format!("Could not read {}: {e}", file.path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    let at = (line.max(1) as usize - 1).min(all.len().saturating_sub(1));
    let start = at.saturating_sub(around as usize);
    let end = (at + around as usize + 1).min(all.len());
    Ok(LogView {
        label: file.label.to_string(),
        path: file.path.display().to_string(),
        first: start as u32 + 1,
        lines: all[start..end].iter().map(|l| short(l, 2000)).collect(),
        total: all.len() as u32,
    })
}

/// Lowercase letters and digits only, so "Epic Loot", "EpicLoot" and "epic_loot" are the same.
fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Parts of a namespace or package that say nothing of which mod it is.
const GENERIC: &[&str] = &[
    "com", "net", "org", "io", "me", "dev", "de", "fr", "uk", "github", "mods", "mod", "client", "server", "common", "core", "api", "impl", "mixin", "mixins", "util",
    "utils", "main", "plugin", "patches", "patch", "internal", "shared", "lib", "libs",
];

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn stem(file: &str) -> &str {
    let name = file_name(file);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// What a mod could be called in a log, squashed.
fn names(m: &ModRow) -> Vec<String> {
    let mut v = vec![squash(&m.name), squash(&m.package), squash(&m.key)];
    if let Some((_, name)) = m.package.rsplit_once('-') {
        v.push(squash(name));
    }
    v.extend(m.files.iter().map(|f| squash(stem(f))));
    v.retain(|n| n.len() >= 3);
    v
}

/// The mod of `mods` a finding blames, trying its names in turn.
pub fn blame<'a>(mods: &'a [ModRow], blame: &[Blame]) -> Option<&'a ModRow> {
    let named: Vec<(&ModRow, Vec<String>)> = mods.iter().map(|m| (m, names(m))).collect();
    let by_name = |n: &str| {
        let n = squash(n);
        named.iter().find(|(_, ns)| n.len() >= 3 && ns.contains(&n)).map(|(m, _)| *m)
    };
    blame.iter().find_map(|b| match b {
        Blame::File(path) => {
            let file = file_name(path);
            let by_file = || mods.iter().find(|m| m.files.iter().any(|f| file_name(f).eq_ignore_ascii_case(file)));
            // Two copies of a mod hold the same file: the folder tells them apart.
            match path.replace('\\', "/").split_once('/') {
                Some((folder, _)) => mods.iter().find(|m| m.folders.iter().any(|d| file_name(d).eq_ignore_ascii_case(folder))).or_else(by_file),
                None => by_file(),
            }
        }
        Blame::Id(id) => mods
            .iter()
            .find(|m| m.key.eq_ignore_ascii_case(id) || m.package.eq_ignore_ascii_case(id))
            .or_else(|| by_name(id))
            .or_else(|| id.rsplit('.').next().and_then(by_name)),
        Blame::Name(name) => by_name(name).or_else(|| name.split_once('.').and_then(|(first, _)| by_name(first))),
        Blame::Code(code) => code.split('.').filter(|part| !GENERIC.contains(&part.to_ascii_lowercase().as_str())).find_map(|part| by_name(part.split(['+', '$', '<', '`']).next().unwrap_or(part))),
    })
}

/// What a watched program is.
pub enum Watch {
    /// The process Strata started.
    Pid(u32),
    /// The first process with this file name that was not running `before`, such as a game Steam
    /// starts.
    Started { exe: &'static str, before: Vec<u32> },
}

impl Watch {
    /// Called before the program is started.
    pub fn started(exe: &'static str) -> Watch {
        Watch::Started { exe, before: process::running(&[exe]) }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exited {
    game: String,
    profile: String,
}

/// Sends `game-exited` once the program has quit, so the window reads the logs it left. Stops
/// looking when the program has not started within five minutes.
pub fn after_exit(app: &Core, game: &str, profile: &str, watch: Watch) {
    let (app, event) = (app.clone(), Exited { game: game.to_string(), profile: profile.to_string() });
    std::thread::spawn(move || {
        let tick = Duration::from_secs(3);
        let pid = match watch {
            Watch::Pid(pid) => pid,
            Watch::Started { exe, before } => {
                let until = Instant::now() + Duration::from_secs(300);
                loop {
                    if let Some(pid) = process::running(&[exe]).into_iter().find(|p| !before.contains(p)) {
                        break pid;
                    }
                    if Instant::now() > until {
                        return;
                    }
                    std::thread::sleep(tick);
                }
            }
        };
        while process::alive(pid) {
            std::thread::sleep(tick);
        }
        app.emit(Event::GameExited(event));
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::common::mods::InstalledBy;

    pub fn row(key: &str, name: &str, files: &[&str], folders: &[&str]) -> ModRow {
        ModRow {
            key: key.into(),
            package: key.into(),
            name: name.into(),
            authors: vec![],
            description: String::new(),
            website: None,
            version: None,
            latest: None,
            fetch: None,
            pack_key: None,
            installed_by: InstalledBy::Strata,
            enabled: true,
            deprecated: false,
            icon: None,
            preview: None,
            folders: folders.iter().map(|s| s.to_string()).collect(),
            files: files.iter().map(|s| s.to_string()).collect(),
            dependencies: vec![],
            load_after: vec![],
            load_before: vec![],
            incompatible_with: vec![],
            supported_versions: vec![],
            supports_current: true,
            installed_at: None,
            updated: None,
            size: None,
            linked_path: None,
            problem: None,
        }
    }

    fn mods() -> Vec<ModRow> {
        vec![
            row("ValheimModding-Jotunn", "Jotunn", &["Jotunn.dll"], &["C:/p/BepInEx/plugins/ValheimModding-Jotunn"]),
            row("RandyKnapp-EpicLoot", "Epic Loot", &["EpicLoot.dll"], &["C:/p/BepInEx/plugins/RandyKnapp-EpicLoot"]),
            row("local:plugins/Guilds", "Guilds", &["Guilds.dll"], &["C:/p/BepInEx/plugins/Guilds"]),
            row("sodium", "Sodium", &["mods/sodium-fabric-0.6.13.jar"], &["mods"]),
        ]
    }

    fn key(b: &[Blame]) -> Option<String> {
        blame(&mods(), b).map(|m| m.key.clone())
    }

    #[test]
    fn matches_the_names_a_log_uses_to_the_mod_list() {
        let f = |s: &str| Blame::File(s.into());
        assert_eq!(key(&[f("ValheimModding-Jotunn/Jotunn.dll")]).as_deref(), Some("ValheimModding-Jotunn"));
        assert_eq!(key(&[f("RandyKnapp-EpicLoot/sub/Other.dll")]).as_deref(), Some("RandyKnapp-EpicLoot"), "by the folder");
        assert_eq!(key(&[f("sodium-fabric-0.6.13.jar")]).as_deref(), Some("sodium"));
        assert_eq!(key(&[Blame::Id("com.jotunn.jotunn".into())]).as_deref(), Some("ValheimModding-Jotunn"));
        assert_eq!(key(&[Blame::Id("sodium".into())]).as_deref(), Some("sodium"));
        assert_eq!(key(&[Blame::Name("Epic Loot".into())]).as_deref(), Some("RandyKnapp-EpicLoot"));
        assert_eq!(key(&[Blame::Name("Jotunn.Main".into())]).as_deref(), Some("ValheimModding-Jotunn"));
        assert_eq!(key(&[Blame::Code("Guilds.GuildList+<>c".into())]).as_deref(), Some("local:plugins/Guilds"));
        assert_eq!(key(&[Blame::Code("me.jellysquid.mods.sodium.client.SodiumClientMod".into())]).as_deref(), Some("sodium"));
        assert_eq!(key(&[Blame::Code("Player.Update".into()), Blame::Name("Unknown".into())]), None);
        assert_eq!(key(&[Blame::Name("Nope".into()), Blame::Code("EpicLoot.Patches.Foo".into())]).as_deref(), Some("RandyKnapp-EpicLoot"), "falls through to the next name");
    }

    #[test]
    fn cuts_excerpts_and_merges_repeats() {
        assert_eq!(short("abcdef", 3), "abc…");
        assert_eq!(excerpt(["a", "b  ", "", ""], 10), "a\nb");
        let mut out = Vec::new();
        let f = Finding::new(Severity::Warning, vec![Blame::Name("A".into())], "x".into(), 4, String::new());
        add(&mut out, f.clone());
        add(&mut out, Finding { line: 9, ..f });
        assert_eq!((out.len(), out[0].count, out[0].line), (1, 2, 5));
    }

    #[test]
    fn issues_come_from_the_newest_log_and_skip_mods_turned_off() {
        let dir = std::env::temp_dir().join(format!("strata-trouble-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.log");
        fn parse(text: &str) -> Vec<Finding> {
            text.lines()
                .enumerate()
                .map(|(i, l)| match l.split_once(' ') {
                    Some((name, text)) => Finding::new(Severity::Error, vec![Blame::Name(name.into())], text.into(), i, l.into()),
                    None => Finding::new(Severity::Error, vec![], "crashed".into(), i, l.into()).alone(format!("The game {l}.")),
                })
                .collect()
        }
        let files = [LogFile { label: "Test log", path: path.clone(), parse }];
        fs::write(&path, "Jotunn broke\nEpicLoot broke\nUnknown broke\ncrashed").unwrap();
        let mut list = mods();
        list[1].enabled = false;
        let (found, hidden) = issues(&dir, &files, &list);
        let got: Vec<(Option<&str>, &str, u32)> = found.iter().map(|i| (i.key.as_deref(), i.message.as_str(), i.log.as_ref().unwrap().line)).collect();
        assert_eq!(got, [(Some("ValheimModding-Jotunn"), "Jotunn broke", 1), (None, "The game crashed.", 4)]);
        assert_eq!(found[0].kind, IssueKind::Logged);
        assert!(hidden.is_empty());

        let before = stamp(&files);
        fs::write(&path, "Guilds broke").unwrap();
        assert_ne!(stamp(&files), before);
        let (found, _) = issues(&dir, &files, &list);
        assert_eq!(found.iter().map(|i| i.message.as_str()).collect::<Vec<_>>(), ["Guilds broke"], "a newer log replaces what the old one said");

        let v = view(&files, &path.display().to_string(), 1, 5).unwrap();
        assert_eq!((v.first, v.lines.len(), v.total), (1, 1, 1));
        assert!(view(&files, "C:/elsewhere.log", 1, 5).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hidden_problems_stay_hidden_until_the_log_starts_afresh_or_for_good_when_ignored() {
        let dir = std::env::temp_dir().join(format!("strata-hidden-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.log");
        fn parse(text: &str) -> Vec<Finding> {
            text.lines().skip(1).enumerate().map(|(i, l)| Finding::new(Severity::Error, vec![], l.into(), i + 1, l.into()).alone(format!("The game {l}."))).collect()
        }
        let files = [LogFile { label: "Test log", path: path.clone(), parse }];
        let at = path.display().to_string();
        let messages = |r: &[Issue]| r.iter().map(|i| i.message.clone()).collect::<Vec<_>>();
        fs::write(&path, "started 09:00\ncrashed\nfroze").unwrap();

        hide(&dir, &files, &at, "The game crashed.", false).unwrap();
        hide(&dir, &files, &at, "The game froze.", true).unwrap();
        assert!(hide(&dir, &files, "C:/elsewhere.log", "The game froze.", false).is_err());
        let (shown, hidden) = issues(&dir, &files, &mods());
        assert!(shown.is_empty());
        let how: Vec<Option<Hide>> = hidden.iter().map(|i| i.log.as_ref().unwrap().hidden).collect();
        assert_eq!((messages(&hidden), how), (vec!["The game crashed.".into(), "The game froze.".into()], vec![Some(Hide::Dismissed), Some(Hide::Ignored)]));

        fs::write(&path, "started 09:00\ncrashed\nfroze\ncrashed").unwrap();
        assert!(issues(&dir, &files, &mods()).0.is_empty(), "the same run going on writing");

        fs::write(&path, "started 10:00\ncrashed\nfroze").unwrap();
        let (shown, hidden) = issues(&dir, &files, &mods());
        assert_eq!((messages(&shown), messages(&hidden)), (vec!["The game crashed.".into()], vec!["The game froze.".into()]), "the next run");
        hide(&dir, &files, &at, "The game crashed.", false).unwrap();
        let kept: Hidden = read_json(&Hidden::path(&dir)).unwrap();
        assert_eq!(kept.dismissed.len(), 1, "the old run's dismissal is forgotten");

        unhide(&dir, "The game froze.").unwrap();
        unhide(&dir, "The game crashed.").unwrap();
        let (shown, hidden) = issues(&dir, &files, &mods());
        assert_eq!((shown.len(), hidden.len()), (2, 0));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sees_a_process_quit() {
        let mut child = if cfg!(windows) {
            std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn()
        } else {
            std::process::Command::new("sleep").arg("30").spawn()
        }
        .unwrap();
        assert!(process::alive(child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!process::alive(child.id()));
    }
}
