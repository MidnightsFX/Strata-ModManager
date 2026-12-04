//! Save games: where they are, what they say about themselves, and the mods they were played with.
//!
//! A save (`.rws`) starts with `<meta>` (the game version and the mod list), followed by
//! `<game>`, whose first few kilobytes hold the time played, the scenario, the days passed and
//! the storyteller. Saves run to hundreds of MB, so only that start of the file is read.

use super::import;
use crate::games::rimworld::model::Catalog;
use crate::games::rimworld::profiles::{self, ProfileEntry};
use crate::util::{mtime, Ctx, Res};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const CHUNK: usize = 256 * 1024;
/// How far past `</meta>` to look for the game details before giving up on them.
const GAME_INFO_SPAN: usize = 1024 * 1024;
/// Never read more than this from one save.
const LIMIT: usize = 16 * 1024 * 1024;
const TICKS_PER_DAY: u64 = 60_000;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSummary {
    pub path: String,
    /// The file name without `.rws`. The game names saves after the colony.
    pub name: String,
    /// The isolated profile whose data folder holds the save; none for the game's own folder.
    pub profile_id: Option<String>,
    pub size: u64,
    pub modified: Option<i64>,
    /// Full version, e.g. "1.6.4633 rev1261".
    pub game_version: Option<String>,
    pub mod_count: usize,
    pub scenario: Option<String>,
    pub storyteller: Option<String>,
    pub difficulty: Option<String>,
    /// In-game days since the colony landed.
    pub days: Option<u64>,
    /// Real time spent playing it.
    pub play_seconds: Option<f64>,
    /// A screenshot of the colony, if the RimSaves mod took one.
    pub preview: Option<String>,
    /// Why the save could not be read.
    pub problem: Option<String>,
}

pub struct SaveFolder {
    /// A save data folder: the game's own, or an isolated profile's. Saves are in `Saves`.
    pub data_dir: PathBuf,
    pub profile_id: Option<String>,
}

pub fn is_save(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rws")) && path.is_file()
}

/// The save data folder a save sits in (`<data>/Saves/x.rws` gives `<data>`).
pub fn data_dir_of(path: &Path) -> Option<PathBuf> {
    let saves = path.parent()?;
    if saves.file_name()?.to_string_lossy().eq_ignore_ascii_case("Saves") {
        saves.parent().map(Path::to_path_buf)
    } else {
        None
    }
}

/// Where the RimSaves mod keeps its screenshots of a data folder's saves.
pub fn previews_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("RimSaves").join("Previews")
}

/// The isolated profile a save belongs to, from where it is.
pub fn profile_of(path: &Path, app_data: &Path) -> Option<String> {
    let rel = path.strip_prefix(profiles::dir(app_data)).ok()?;
    let mut parts = rel.components();
    let id = parts.next()?.as_os_str().to_string_lossy().to_string();
    let in_data = parts.next()?.as_os_str().eq_ignore_ascii_case("data");
    in_data.then_some(id)
}

/// Every save in the given folders, newest first.
pub fn list(folders: &[SaveFolder]) -> Vec<SaveSummary> {
    let files: Vec<(PathBuf, Option<String>)> = folders
        .iter()
        .flat_map(|f| {
            fs::read_dir(f.data_dir.join("Saves"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| is_save(p))
                .map(|p| (p, f.profile_id.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut out: Vec<SaveSummary> = files
        .par_iter()
        .map(|(path, profile)| match Head::read(path) {
            Ok(head) => summarize(path, profile.clone(), &head),
            Err(e) => SaveSummary { problem: Some(e), ..basics(path, profile.clone()) },
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    out
}

/// One save's summary and its mod list, matched to the mods installed now.
pub fn details(path: &Path, profile_id: Option<String>, catalog: &Catalog) -> Res<(SaveSummary, Vec<ProfileEntry>)> {
    let head = Head::read(path)?;
    let summary = summarize(path, profile_id, &head);
    let mut mods = resolve(import::entries_from_xml(head.meta()?)?, catalog);
    profiles::enrich(&mut mods, catalog);
    Ok((summary, mods))
}

/// The mod list of a save, matched to the mods installed now.
pub fn mods(path: &Path, catalog: &Catalog) -> Res<Vec<ProfileEntry>> {
    details(path, None, catalog).map(|(_, mods)| mods)
}

/// Matches a save's mod ids to the mods installed now. A save can name a mod by an id that
/// no longer matches: the game adds `_steam` to a Workshop copy when a local copy of the same
/// mod exists, and mods sometimes change their package id but keep their Workshop item.
pub fn resolve(entries: Vec<ProfileEntry>, catalog: &Catalog) -> Vec<ProfileEntry> {
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .filter_map(|mut e| {
            if catalog.get(&e.id).is_none() {
                let found = e
                    .id
                    .strip_suffix("_steam")
                    .and_then(|base| catalog.get(base))
                    .or_else(|| catalog.find(&e.id))
                    .or_else(|| e.workshop_id.as_deref().and_then(|ws| catalog.by_workshop_id(ws)));
                if let Some(m) = found {
                    e.id = m.id.clone();
                }
            }
            seen.insert(e.id.clone()).then_some(e)
        })
        .collect()
}

fn basics(path: &Path, profile_id: Option<String>) -> SaveSummary {
    let preview = data_dir_of(path).and_then(|d| {
        let stem = path.file_stem()?;
        let jpg = previews_dir(&d).join(stem).with_extension("jpg");
        jpg.is_file().then(|| jpg.display().to_string())
    });
    SaveSummary {
        path: path.display().to_string(),
        name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        profile_id,
        size: fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        modified: mtime(path),
        preview,
        ..Default::default()
    }
}

fn summarize(path: &Path, profile_id: Option<String>, head: &Head) -> SaveSummary {
    let mut s = basics(path, profile_id);
    let meta = match head.meta() {
        Ok(m) => m,
        Err(e) => {
            s.problem = Some(e);
            return s;
        }
    };
    s.game_version = tag_text(meta, "gameVersion", 0).map(|(t, _)| t);
    match import::entries_from_xml(meta) {
        Ok(mods) => s.mod_count = mods.len(),
        Err(e) => s.problem = Some(e),
    }
    let game = head.game();
    s.play_seconds = tag_text(game, "realPlayTimeInteracting", 0).and_then(|(t, _)| t.parse().ok());
    s.days = tag_text(game, "ticksGame", 0).and_then(|(t, _)| t.parse::<u64>().ok()).map(|t| t / TICKS_PER_DAY);
    if let Some(at) = game.find("<scenario>") {
        s.scenario = next_text(game, at + "<scenario>".len(), "name").map(|(t, _)| t);
    }
    if let Some(at) = game.find("<storyteller>") {
        if let Some((def, end)) = next_text(game, at + "<storyteller>".len(), "def") {
            s.difficulty = next_text(game, end, "difficulty").map(|(d, _)| difficulty_label(&d));
            s.storyteller = Some(storyteller_label(&def));
        }
    }
    s
}

fn storyteller_label(def: &str) -> String {
    match def {
        "Cassandra" => "Cassandra Classic",
        "Phoebe" => "Phoebe Chillax",
        "Randy" => "Randy Random",
        other => other,
    }
    .to_string()
}

fn difficulty_label(def: &str) -> String {
    match def {
        "Peaceful" => "Peaceful",
        "Easy" => "Community builder",
        "Medium" => "Adventure story",
        "Rough" => "Strive to survive",
        "Hard" => "Blood and dust",
        "Extreme" => "Losing is fun",
        other => other,
    }
    .to_string()
}

/// The start of a save, up to the storyteller.
pub struct Head {
    text: String,
}

impl Head {
    pub fn read(path: &Path) -> Res<Head> {
        let mut file = File::open(path).ctx(|| format!("Could not open {}", path.display()))?;
        let mut buf = Vec::with_capacity(CHUNK);
        let mut chunk = vec![0u8; CHUNK];
        let mut meta_end = None;
        loop {
            let n = file.read(&mut chunk).ctx(|| format!("Could not read {}", path.display()))?;
            if n == 0 {
                break;
            }
            // Markers can straddle two chunks.
            let from = buf.len().saturating_sub(32);
            buf.extend_from_slice(&chunk[..n]);
            if meta_end.is_none() {
                meta_end = find(&buf, b"</meta>", from);
            }
            if let Some(end) = meta_end {
                if find(&buf, b"</storyteller>", from.max(end)).is_some() || buf.len() > end + GAME_INFO_SPAN {
                    break;
                }
            }
            if buf.len() >= LIMIT {
                break;
            }
        }
        Ok(Head { text: String::from_utf8_lossy(&buf).into_owned() })
    }

    pub fn meta(&self) -> Res<&str> {
        let start = self.text.find("<meta>").ok_or("This save has no <meta> section.")?;
        let end = self.text[start..].find("</meta>").ok_or("This save's <meta> section is cut off.")? + start;
        Ok(&self.text[start..end + "</meta>".len()])
    }

    fn game(&self) -> &str {
        self.text.find("</meta>").map(|i| &self.text[i..]).unwrap_or("")
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// The text of the first `<tag>…</tag>` at or after `from`, and where its closing tag starts.
fn tag_text(s: &str, tag: &str, from: usize) -> Option<(String, usize)> {
    let open = format!("<{tag}>");
    let start = s.get(from..)?.find(&open)? + from + open.len();
    let end = s[start..].find(&format!("</{tag}>"))? + start;
    Some((unescape(s[start..end].trim()), end + tag.len() + 3))
}

/// Like [`tag_text`], but only if `<tag>` is the next element after `from`.
fn next_text(s: &str, from: usize, tag: &str) -> Option<(String, usize)> {
    let rest = s.get(from..)?;
    let skipped = rest.len() - rest.trim_start().len();
    rest.trim_start().starts_with(&format!("<{tag}>")).then(|| tag_text(s, tag, from + skipped))?
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::rimworld::model::ModInfo;
    use crate::games::rimworld::sorter::tests::m;

    const SAVE: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>
<savegame>
\t<meta>
\t\t<gameVersion>1.6.4633 rev1261</gameVersion>
\t\t<modIds><li>brrainz.harmony</li><li>ludeon.rimworld</li><li>some.mod_steam</li><li>old.name</li></modIds>
\t\t<modSteamIds><li>2009463077</li><li>0</li><li>111</li><li>222</li></modSteamIds>
\t\t<modNames><li>Harmony</li><li>Core</li><li>Some Mod</li><li>Renamed</li></modNames>
\t</meta>
\t<game>
\t\t<info><realPlayTimeInteracting>15283.5</realPlayTimeInteracting></info>
\t\t<scenario>
\t\t\t<name>Rich &amp; Explorer</name>
\t\t\t<parts><li><name>not this</name></li></parts>
\t\t</scenario>
\t\t<tickManager><ticksGame>1284961</ticksGame></tickManager>
\t\t<storyteller>
\t\t\t<def>Cassandra</def>
\t\t\t<difficulty>Rough</difficulty>
\t\t</storyteller>
\t\t<world>lots more</world>";

    fn tmp_save(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-saves-{}-{name}", std::process::id())).join("Saves");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.rws"));
        fs::write(&path, text).unwrap();
        path
    }

    fn installed(id: &str, ws: Option<&str>) -> ModInfo {
        ModInfo { workshop_id: ws.map(Into::into), ..m(id, id) }
    }

    #[test]
    fn summarizes_a_save() {
        let path = tmp_save("colony", SAVE);
        let s = summarize(&path, None, &Head::read(&path).unwrap());
        assert_eq!(s.name, "colony");
        assert_eq!(s.game_version.as_deref(), Some("1.6.4633 rev1261"));
        assert_eq!(s.mod_count, 4);
        assert_eq!(s.scenario.as_deref(), Some("Rich & Explorer"));
        assert_eq!(s.storyteller.as_deref(), Some("Cassandra Classic"));
        assert_eq!(s.difficulty.as_deref(), Some("Strive to survive"));
        assert_eq!(s.days, Some(21));
        assert_eq!(s.play_seconds, Some(15283.5));
        assert!(s.problem.is_none());
        assert_eq!(data_dir_of(&path).unwrap(), path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn reads_markers_across_chunks_and_stops_early() {
        // Put the storyteller past the first chunk, and lots of world after it.
        let padded = SAVE.replace("<tickManager>", &format!("<pad>{}</pad><tickManager>", "x".repeat(CHUNK)))
            + &"<thing/>".repeat(CHUNK);
        let path = tmp_save("big", &padded);
        let head = Head::read(&path).unwrap();
        assert!(head.text.len() < padded.len());
        let s = summarize(&path, None, &head);
        assert_eq!(s.difficulty.as_deref(), Some("Strive to survive"));
        assert_eq!(s.days, Some(21));
    }

    #[test]
    fn a_save_without_meta_is_reported() {
        let path = tmp_save("broken", "<savegame><game></game></savegame>");
        let all = list(&[SaveFolder { data_dir: data_dir_of(&path).unwrap(), profile_id: None }]);
        assert_eq!(all.len(), 1);
        assert!(all[0].problem.is_some());
    }

    #[test]
    fn matches_save_ids_to_installed_mods() {
        let catalog = Catalog::new(vec![
            installed("brrainz.harmony", Some("2009463077")),
            installed("some.mod", Some("111")),
            installed("new.name", Some("222")),
        ]);
        let entries = import::entries_from_xml(&SAVE[SAVE.find("<meta>").unwrap()..SAVE.find("<game>").unwrap()]).unwrap();
        let ids: Vec<String> = resolve(entries, &catalog).into_iter().map(|e| e.id).collect();
        // Core is not installed in this catalog, so it keeps its id and shows as missing.
        assert_eq!(ids, ["brrainz.harmony", "ludeon.rimworld", "some.mod", "new.name"]);
    }

    #[test]
    fn finds_the_profile_of_a_save() {
        let app = Path::new("C:/app/rimworld");
        let p = app.join("profiles").join("medieval").join("data").join("Saves").join("a.rws");
        assert_eq!(profile_of(&p, app).as_deref(), Some("medieval"));
        assert_eq!(profile_of(Path::new("C:/elsewhere/Saves/a.rws"), app), None);
    }
}
