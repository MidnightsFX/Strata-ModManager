//! Share codes: a profile's definition and settings files as text to paste in chat, or as a
//! `.strata` file when that is too long.
//!
//! Both hold the same bytes, the CRC-32 of some JSON and then the JSON deflated. A code is
//! `STRATA1-` and those bytes in base64url; a file is `STRATA1`, a line feed and the bytes.

use super::{sha256_hex, ConfigRef, Definition, Kind, PackMod, PackSource, MAX_FILE};
use crate::sources::check_url;
use crate::steam::source::item_page;
use crate::util::{Ctx, Res};
use base64::alphabet::URL_SAFE;
use base64::engine::{general_purpose::NO_PAD, GeneralPurpose};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

const MAGIC: &str = "STRATA";
const FORMAT: u32 = 1;
/// The most a code or file may unpack to, so that a small one cannot fill the memory.
const MAX_UNPACKED: u64 = 64 << 20;
const MAX_NAME: usize = 80;

/// What follows a code in a message can end up in its last character, so the spare bits there
/// say nothing.
const BASE64: GeneralPurpose = GeneralPurpose::new(&URL_SAFE, NO_PAD.with_decode_allow_trailing_bits(true));

/// A profile to share, or one read from a code.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shared {
    pub name: String,
    pub definition: Definition,
    /// The settings files' contents by SHA-256.
    pub blobs: HashMap<String, Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Payload {
    #[serde(rename = "g")]
    community: String,
    #[serde(rename = "n")]
    name: String,
    #[serde(rename = "o", default, skip_serializing_if = "is_false")]
    ordered: bool,
    #[serde(rename = "e", default, skip_serializing_if = "BTreeMap::is_empty")]
    environment: BTreeMap<String, String>,
    /// (id, name, listing URL, API base)
    #[serde(rename = "s", default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<(String, String, String, String)>,
    /// Runs of mods from the same source, which keep the load order.
    #[serde(rename = "m", default)]
    mods: Vec<(String, Vec<Entry>)>,
    /// Settings files' texts by path.
    #[serde(rename = "c", default, skip_serializing_if = "BTreeMap::is_empty")]
    config: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Entry {
    /// A Workshop item, which has no version to name.
    Number(u64),
    /// The game's own content.
    Id(String),
    Versioned(String, String),
    Detailed(String, String, Details),
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Details {
    #[serde(default, skip_serializing_if = "is_false")]
    off: bool,
    #[serde(rename = "f", default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(rename = "n", default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(rename = "s", default, skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    #[serde(rename = "u", default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !b
}

impl From<&PackMod> for Entry {
    fn from(m: &PackMod) -> Self {
        let kind = m.kind();
        // Package names say what they are, and Steam and the game know the names of theirs.
        let named = matches!(kind, Kind::Nexus | Kind::CurseForge | Kind::Modrinth);
        let details = Details {
            off: !m.enabled,
            file: m.file.clone(),
            name: m.name.clone().filter(|_| named),
            slot: m.slot.clone(),
            url: m.url.clone().filter(|_| kind != Kind::Workshop),
        };
        let version = if m.pinned() { m.version.clone() } else { String::new() };
        if details != Details::default() {
            return Entry::Detailed(m.id.clone(), version, details);
        }
        match m.id.parse::<u64>() {
            Ok(n) if kind == Kind::Workshop && n.to_string() == m.id => Entry::Number(n),
            _ if !m.pinned() => Entry::Id(m.id.clone()),
            _ => Entry::Versioned(m.id.clone(), version),
        }
    }
}

impl Entry {
    fn into_mod(self, source: &str) -> PackMod {
        let (id, version, d) = match self {
            Entry::Number(n) => (n.to_string(), String::new(), Details::default()),
            Entry::Id(id) => (id, String::new(), Details::default()),
            Entry::Versioned(id, version) => (id, version, Details::default()),
            Entry::Detailed(id, version, d) => (id, version, d),
        };
        let mut m = PackMod { source: source.to_string(), id, version, enabled: !d.off, file: d.file, name: d.name.map(|n| clean(&n)), slot: d.slot, url: d.url.filter(|u| check_url(u).is_ok()), folder: None };
        if m.kind() == Kind::Workshop {
            m.url = Some(item_page(&m.id));
        }
        m
    }
}

/// A name from someone else's code, fit to show.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_string()
}

impl Shared {
    pub fn add_file(&mut self, path: String, text: String) {
        let sha256 = sha256_hex(text.as_bytes());
        self.definition.config.push(ConfigRef { path, sha256: sha256.clone(), size: text.len() as u64 });
        self.blobs.insert(sha256, text.into_bytes());
    }

    fn pack(&self) -> Res<Vec<u8>> {
        let d = &self.definition;
        let mut mods: Vec<(String, Vec<Entry>)> = Vec::new();
        for m in &d.mods {
            match mods.last_mut() {
                Some((source, run)) if *source == m.source => run.push(m.into()),
                _ => mods.push((m.source.clone(), vec![m.into()])),
            }
        }
        let mut config = BTreeMap::new();
        for f in &d.config {
            let bytes = self.blobs.get(&f.sha256).ok_or_else(|| format!("The contents of {} are missing.", f.path))?;
            let text = std::str::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text, so it cannot be shared this way.", f.path))?;
            config.insert(f.path.clone(), text.to_string());
        }
        let sources = d.sources.iter().map(|s| (s.id.clone(), s.name.clone(), s.listing_url.clone(), s.api_base.clone())).collect();
        let payload = Payload { community: d.community.clone(), name: self.name.clone(), ordered: d.ordered, environment: d.environment.clone(), sources, mods, config };
        let json = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
        if json.len() as u64 > MAX_UNPACKED {
            return Err("The settings files are too large to share this way. Leave some out.".into());
        }
        let mut out = flate2::write::DeflateEncoder::new(crc(&json).to_vec(), flate2::Compression::best());
        out.write_all(&json).map_err(|e| e.to_string())?;
        out.finish().map_err(|e| e.to_string())
    }

    /// The profile as text to paste.
    pub fn to_code(&self) -> Res<String> {
        Ok(format!("{MAGIC}{FORMAT}-{}", BASE64.encode(self.pack()?)))
    }

    /// The profile as the contents of a `.strata` file.
    pub fn to_file(&self) -> Res<Vec<u8>> {
        let mut out = format!("{MAGIC}{FORMAT}\n").into_bytes();
        out.extend(self.pack()?);
        Ok(out)
    }

    /// Whether `text` has a Strata code in it, of this format or a newer one.
    pub fn is_code(text: &str) -> bool {
        text.match_indices(MAGIC).any(|(at, _)| split_format(&text[at + MAGIC.len()..], '-').is_some())
    }

    /// Reads the code in `text`, which may have other text around it and line breaks within it.
    /// What it holds is someone else's: `engine::check_for` says whether a game can apply it.
    pub fn from_code(text: &str) -> Res<Shared> {
        let mut problem = None;
        for (at, _) in text.match_indices(MAGIC) {
            let Some((format, body)) = split_format(&text[at + MAGIC.len()..], '-') else { continue };
            let read = check_format(format).and_then(|()| {
                let mut chars: String = body.chars().filter(|c| !c.is_whitespace()).take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
                if chars.len() % 4 == 1 {
                    chars.pop();
                }
                unpack(&BASE64.decode(chars).map_err(|_| DAMAGED)?)
            });
            match read {
                Ok(shared) => return Ok(shared),
                Err(e) => problem = problem.or(Some(e)),
            }
        }
        Err(problem.unwrap_or_else(|| "There is no Strata profile code in that text.".into()))
    }

    pub fn open(path: &Path) -> Res<Shared> {
        let size = fs::metadata(path).ctx(|| format!("Could not read {}", path.display()))?.len();
        if size > MAX_UNPACKED {
            return Err(format!("{} is too large to be a shared profile.", path.display()));
        }
        Self::from_file(&fs::read(path).ctx(|| format!("Could not read {}", path.display()))?)
    }

    /// Reads a `.strata` file, or a text file with a code in it.
    pub fn from_file(bytes: &[u8]) -> Res<Shared> {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(MAGIC.len() + 8)]);
        if let Some((format, _)) = head.strip_prefix(MAGIC).and_then(|h| split_format(h, '\n')) {
            check_format(format)?;
            let start = bytes.iter().position(|b| *b == b'\n').map_or(bytes.len(), |i| i + 1);
            return unpack(&bytes[start..]);
        }
        Self::from_code(&String::from_utf8_lossy(bytes))
    }
}

const DAMAGED: &str = "The profile code is incomplete or was changed. Copy all of it again.";

/// The format number at the start of `rest` and what comes after the `end` that closes it.
fn split_format(rest: &str, end: char) -> Option<(&str, &str)> {
    rest.split_once(end).filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn check_format(n: &str) -> Res<()> {
    if n == FORMAT.to_string() {
        Ok(())
    } else {
        Err("This profile code was made by a newer Strata. Update Strata to use it.".into())
    }
}

fn crc(bytes: &[u8]) -> [u8; 4] {
    let mut c = flate2::Crc::new();
    c.update(bytes);
    c.sum().to_le_bytes()
}

fn unpack(bytes: &[u8]) -> Res<Shared> {
    let (sum, packed) = bytes.split_first_chunk::<4>().ok_or(DAMAGED)?;
    let mut json = Vec::new();
    // Deflate marks its own end, so text that follows the code does no harm.
    flate2::read::DeflateDecoder::new(packed).take(MAX_UNPACKED + 1).read_to_end(&mut json).map_err(|_| DAMAGED)?;
    if json.len() as u64 > MAX_UNPACKED {
        return Err("The profile code holds more than Strata accepts.".into());
    }
    if crc(&json) != *sum {
        return Err(DAMAGED.into());
    }
    let p: Payload = serde_json::from_slice(&json).map_err(|e| format!("The profile code could not be read: {e}"))?;

    let mut out = Shared { name: clean(&p.name), ..Default::default() };
    let d = &mut out.definition;
    (d.community, d.ordered, d.environment) = (p.community, p.ordered, p.environment);
    for (id, name, listing_url, api_base) in p.sources {
        for url in [&listing_url, &api_base].into_iter().filter(|u| !u.is_empty()) {
            check_url(url).map_err(|e| format!("The profile code names a mod source Strata will not use: {e}"))?;
        }
        d.sources.push(PackSource { id, name: clean(&name), listing_url, api_base });
    }
    d.mods = p.mods.into_iter().flat_map(|(source, run)| run.into_iter().map(move |e| e.into_mod(&source))).collect();
    for (path, text) in p.config {
        if text.len() as u64 > MAX_FILE {
            return Err(format!("The profile code's {path} is too large."));
        }
        out.add_file(path, text);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{conan::Conan, minecraft::Minecraft, rimworld::RimWorld, skyrim, valheim};
    use crate::modpack::changed_settings;
    use crate::modpack::engine::check_for;

    fn shared(json: serde_json::Value, files: &[(&str, &str)]) -> Shared {
        let mut s = Shared { name: "Our server".into(), definition: serde_json::from_value(json).unwrap(), ..Default::default() };
        for (path, text) in files {
            s.add_file(path.to_string(), text.to_string());
        }
        s
    }

    fn valheim_profile() -> Shared {
        shared(
            serde_json::json!({
                "format": 2, "community": "valheim",
                "sources": [{ "id": "ours", "name": "Ours", "listing_url": "https://o.example/c/valheim/api/v1/package-listing-index/", "api_base": "https://o.example" }],
                "mods": [
                    { "source": "thunderstore", "id": "denikson-BepInExPack_Valheim", "version": "5.4.2360", "enabled": true },
                    { "source": "thunderstore", "id": "ValheimModding-Jotunn", "version": "2.29.0", "enabled": false },
                    { "source": "ours", "id": "Team-Thing", "version": "1.0.0", "enabled": true },
                    { "source": "nexus", "id": "189", "version": "2.1", "enabled": true, "file": "4511", "name": "Better UI", "slot": "main" },
                ],
            }),
            &[("BepInEx/config/a.cfg", "[A]\nName = Grüße\n"), ("BepInEx/config/b/c.yml", "x: 1\r\n")],
        )
    }

    /// A code for any JSON, as someone else could write one.
    fn code_of(json: &str) -> String {
        let mut z = flate2::write::DeflateEncoder::new(crc(json.as_bytes()).to_vec(), flate2::Compression::best());
        z.write_all(json.as_bytes()).unwrap();
        format!("STRATA1-{}", BASE64.encode(z.finish().unwrap()))
    }

    #[test]
    fn a_profile_comes_back_the_same_from_a_code_and_a_file() {
        let s = valheim_profile();
        let code = s.to_code().unwrap();
        assert!(code.starts_with("STRATA1-") && code[8..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_eq!(Shared::from_code(&code).unwrap(), s);
        let file = s.to_file().unwrap();
        assert!(file.len() < code.len());
        assert_eq!(Shared::from_file(&file).unwrap(), s);
        assert_eq!(Shared::from_file(format!("\u{feff}{code}\r\n").as_bytes()).unwrap(), s, "a message Discord turned into a text file");
        check_for(&valheim::game(), &s.definition).unwrap();
    }

    #[test]
    fn every_kind_of_mod_keeps_what_it_needs() {
        let rimworld = shared(
            serde_json::json!({ "format": 2, "community": "rimworld", "ordered": true, "environment": { "version": "1.6" }, "mods": [
                { "source": "workshop", "id": "2009463077", "version": "1733500000", "enabled": true, "name": "Harmony", "url": item_page("2009463077") },
                { "source": "official", "id": "Ludeon.RimWorld", "version": "1.6", "enabled": true, "name": "Core" },
                { "source": "workshop", "id": "818773962", "version": "1733500001", "enabled": true },
            ] }),
            &[("Config/Mod_818773962_HugsLib.xml", "<a/>")],
        );
        let back = Shared::from_code(&rimworld.to_code().unwrap()).unwrap();
        let keys = |s: &Shared| s.definition.mods.iter().map(PackMod::key).collect::<Vec<_>>();
        assert_eq!(keys(&back), keys(&rimworld), "the load order stays, across sources");
        assert_eq!((back.definition.ordered, &back.definition.environment), (true, &rimworld.definition.environment));
        assert_eq!(back.definition.mods[0].url, rimworld.definition.mods[0].url);
        check_for(&RimWorld, &back.definition).unwrap();

        let minecraft = shared(
            serde_json::json!({ "format": 2, "community": "minecraft", "environment": { "minecraft": "1.21.1", "loader": "fabric" }, "mods": [
                { "source": "modrinth", "id": "AANobbMI", "version": "0.6.0", "enabled": true, "file": "u1OEbNKx", "name": "Sodium" },
                { "source": "curseforge", "id": "238222", "version": "19.21", "enabled": false, "file": "5846880", "name": "JEI", "url": "https://www.curseforge.com/minecraft/mc-mods/jei" },
                { "source": "modrinth", "id": "gfoGfoGf", "version": "1", "enabled": true, "file": "abcdABCD", "name": "Pack", "slot": "resourcepacks" },
            ] }),
            &[],
        );
        let back = Shared::from_code(&minecraft.to_code().unwrap()).unwrap();
        assert_eq!(back, minecraft);
        check_for(&Minecraft, &back.definition).unwrap();

        let skyrim = shared(
            serde_json::json!({ "format": 2, "community": "skyrim-special-edition", "ordered": true, "mods": [
                { "source": "nexus", "id": "12604", "version": "5.2", "enabled": true, "file": "35407", "name": "SkyUI" },
                { "source": "nexus", "id": "266", "version": "4.3", "enabled": false, "file": "1", "name": "USSEP" },
            ] }),
            &[],
        );
        let back = Shared::from_code(&skyrim.to_code().unwrap()).unwrap();
        assert_eq!(back, skyrim);
        check_for(&skyrim::PACKS_SE, &back.definition).unwrap();
        assert!(check_for(&Conan, &back.definition).is_err(), "a code for another game is refused");
    }

    #[test]
    fn a_code_is_found_in_a_message() {
        let s = valheim_profile();
        let code = s.to_code().unwrap();
        let (a, b) = code.split_at(code.len() / 2);
        for text in [
            format!("Use this STRATA1- code:\n```\n{code}\n```\nsee you there"),
            format!("{code} have fun, bring food"),
            format!("{code}\nhave fun"),
            format!("> {a}\r\n  {b}"),
        ] {
            assert_eq!(Shared::from_code(&text).as_ref(), Ok(&s), "{text}");
        }
        // Whatever the code's length, words after it are not read as part of it.
        for n in 0..6 {
            let s = Shared { name: "x".repeat(n + 1), ..Default::default() };
            for tail in ["a", " ab", "\nabc", "abcd", "-----"] {
                assert_eq!(Shared::from_code(&format!("{}{tail}", s.to_code().unwrap())).as_ref(), Ok(&s), "{n} {tail:?}");
            }
        }
    }

    #[test]
    fn damaged_and_foreign_codes_say_what_is_wrong() {
        let s = valheim_profile();
        let code = s.to_code().unwrap();
        for cut in 8..code.len() - 1 {
            assert_eq!(Shared::from_code(&code[..cut]), Err(DAMAGED.into()), "cut at {cut} of {}", code.len());
        }
        for at in 8..code.len() - 1 {
            let mut c = code.clone().into_bytes();
            c[at] = if c[at] == b'A' { b'B' } else { b'A' };
            assert!(Shared::from_code(std::str::from_utf8(&c).unwrap()).map_or(true, |got| got == s), "changed at {at}");
        }
        let file = s.to_file().unwrap();
        assert_eq!(Shared::from_file(&file[..file.len() / 2]), Err(DAMAGED.into()));
        assert!(Shared::is_code("STRATA2-abc") && Shared::from_code("STRATA2-abc").unwrap_err().contains("Update Strata"));
        assert!(Shared::from_file(b"STRATA12\n\x00\x01").unwrap_err().contains("Update Strata"));
        for none in ["", "hello", "RWMM1-abc", "018f3c2a-7d1b-4c0e-9f00-000000000000", "STRATA-1", "STRATA"] {
            assert!(!Shared::is_code(none) && Shared::from_code(none).unwrap_err().starts_with("There is no Strata profile code"), "{none}");
        }
        assert!(Shared::from_file(&[0xff, 0xfe, 0x00]).is_err() && Shared::from_file(b"").is_err());
    }

    #[test]
    fn hostile_codes_are_refused() {
        let bomb = format!(r#"{{"g":"valheim","n":"{}"}}"#, "x".repeat(MAX_UNPACKED as usize));
        assert!(Shared::from_code(&code_of(&bomb)).unwrap_err().contains("more than Strata accepts"));
        let big = format!(r#"{{"g":"valheim","n":"x","c":{{"BepInEx/config/a.cfg":"{}"}}}}"#, "x".repeat(MAX_FILE as usize + 1));
        assert!(Shared::from_code(&code_of(&big)).unwrap_err().contains("too large"));

        for url in ["http://evil.example/x", "https://mods.example@evil.example/", "file:///c:/x"] {
            for (listing, api) in [(url, ""), ("https://ok.example/", url)] {
                let json = serde_json::json!({ "g": "valheim", "n": "x", "s": [["ours", "Ours", listing, api]] });
                assert!(Shared::from_code(&code_of(&json.to_string())).unwrap_err().contains("will not use"), "{listing} {api}");
            }
        }
        for path in ["BepInEx/config/../../evil.cfg", "BepInEx/plugins/evil.dll", "BepInEx/config/evil.exe", "C:/evil.cfg", "BepInEx\\config\\a.cfg"] {
            let json = serde_json::json!({ "g": "valheim", "n": "x", "c": { path: "x" } });
            let s = Shared::from_code(&code_of(&json.to_string())).unwrap();
            assert!(check_for(&valheim::game(), &s.definition).is_err(), "{path}");
        }
        let json = serde_json::json!({ "g": "minecraft", "n": "a\n\u{7}b".to_string() + &"c".repeat(200), "m": [["curseforge", [["1", "1", { "f": "2", "u": "file:///c:/x" }]]]] });
        let s = Shared::from_code(&code_of(&json.to_string())).unwrap();
        assert!(s.name.starts_with("a") && s.name.chars().count() <= MAX_NAME && !s.name.chars().any(char::is_control));
        assert_eq!(s.definition.mods[0].url, None);
    }

    #[test]
    fn only_text_can_be_shared() {
        let mut s = shared(serde_json::json!({ "format": 2, "community": "valheim" }), &[("BepInEx/config/a.txt", "x")]);
        s.blobs.values_mut().for_each(|b| *b = vec![0xff, 0x00]);
        assert!(s.to_code().unwrap_err().contains("a.txt is not UTF-8"));
        s.blobs.clear();
        assert!(s.to_code().unwrap_err().contains("missing"));
    }

    #[test]
    fn changed_settings_are_the_ones_off_their_default() {
        let cfg = "## Settings file was created by plugin X v1.0\r\n## Plugin GUID: x\r\n\r\n[General]\r\n\r\n## On.\r\n# Setting type: Boolean\r\n# Default value: true\r\nEnabled = true\r\n\r\n# Setting type: Single\r\n# Default value: 10\r\nRange = 12.5\r\n\r\n# Setting type: Single\r\n# Default value: 1\r\nScale = 1.0\r\n\r\n[Items]\r\n\r\n# Setting type: String\r\n# Default value: \r\nEmpty = \r\n\r\nNotAskedForYet = 3\r\n";
        assert_eq!(changed_settings(cfg).as_deref(), Some("[General]\nRange=12.5\n[Items]\nNotAskedForYet=3\n"));
        assert_eq!(changed_settings("[A]\n# Default value: 1\nb = 1\n"), None);
        assert_eq!(changed_settings(""), None);
        for whole in ["{ \"a\": 1 }\n", "a = 1\nb = 2\n", "[A]\n# Default value: 1\nb = 1\nmore text\n"] {
            assert_eq!(changed_settings(whole).as_deref(), Some(whole));
        }
    }
}
