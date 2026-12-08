//! What a mod's `.pak` says about itself.
//!
//! An Enhanced Workshop pak wraps the client and server paks with a `modinfo.json`, which the
//! devkit stores uncompressed among the first or the last files, so it is read from either end
//! of the pak without unpacking it.

use serde::Deserialize;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much of each end of the pak is searched for `modinfo.json`.
const END: u64 = 64 * 1024;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModInfo {
    pub name: String,
    pub description: String,
    pub author: String,
    pub author_url: String,
    pub version_major: u32,
    pub version_minor: u32,
    pub version_build: u32,
    /// For a mod ported from Legacy, its Legacy Workshop item.
    pub steam_published_file_id: String,
    pub steam_workshop_file_ids: FileIds,
    /// The mod's folder in the game's content, which two mods cannot share.
    pub folder_name: String,
    /// `Enhanced` for a mod made with the Enhanced devkit.
    pub minimum_version: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FileIds {
    pub main_client: String,
}

impl ModInfo {
    pub fn version(&self) -> String {
        format!("{}.{}.{}", self.version_major, self.version_minor, self.version_build)
    }

    pub fn for_enhanced(&self) -> bool {
        self.minimum_version.eq_ignore_ascii_case("enhanced")
    }

    /// The Legacy Workshop item this mod replaces.
    pub fn ported_from(&self) -> Option<&str> {
        let id = self.steam_published_file_id.trim();
        (!id.is_empty() && id != self.steam_workshop_file_ids.main_client.trim()).then_some(id)
    }
}

pub fn read(path: &Path) -> Option<ModInfo> {
    let mut f = File::open(path).ok()?;
    let mut head = Vec::new();
    (&mut f).take(END).read_to_end(&mut head).ok()?;
    if let Some(info) = find(&head) {
        return Some(info);
    }
    let size = f.metadata().ok()?.len();
    if size <= END {
        return None;
    }
    let mut tail = Vec::new();
    f.seek(SeekFrom::Start(size.saturating_sub(END).max(END))).ok()?;
    f.read_to_end(&mut tail).ok()?;
    find(&tail)
}

/// The first JSON object in `bytes` that has a `folderName`.
fn find(bytes: &[u8]) -> Option<ModInfo> {
    let mut at = 0;
    while let Some(i) = bytes[at..].iter().position(|&b| b == b'{') {
        let start = at + i;
        let mut values = serde_json::Deserializer::from_slice(&bytes[start..]).into_iter::<Value>();
        match values.next() {
            Some(Ok(v)) if v.get("folderName").is_some() => return serde_json::from_value(v).ok(),
            Some(Ok(_)) => at = start + values.byte_offset(),
            _ => at = start + 1,
        }
    }
    None
}

const TAGS: [&str; 20] = ["b", "i", "u", "s", "strike", "url", "h1", "h2", "h3", "list", "olist", "*", "quote", "code", "spoiler", "noparse", "hr", "table", "tr", "td"];

/// Steam's BBCode as plain text: tags and images dropped, links kept as their text.
pub fn plain(bbcode: &str) -> String {
    let mut out = String::with_capacity(bbcode.len());
    let mut rest = bbcode;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find(']') else {
            out.push_str(after);
            return tidy(&out);
        };
        let tag = after[1..close].to_ascii_lowercase();
        let name = tag.trim_start_matches('/').split('=').next().unwrap_or_default();
        rest = &after[close + 1..];
        if tag == "img" || tag.starts_with("previewyoutube") {
            let end = if tag == "img" { "[/img]" } else { "[/previewyoutube]" };
            rest = rest.find(end).map_or("", |i| &rest[i + end.len()..]);
        } else if !TAGS.contains(&name) {
            out.push_str(&after[..=close]);
        }
    }
    out.push_str(rest);
    tidy(&out)
}

fn tidy(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    let mut out = String::new();
    let mut blank = 0;
    for line in s.lines().map(str::trim_end) {
        blank = if line.is_empty() { blank + 1 } else { 0 };
        if blank < 2 {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_modinfo_among_other_files() {
        let manifest = br#"{"<xxh128>": {"A-Windows.pak": "1"}, "modinfo.json": "2"}"#;
        let info = br#"{ "name": "Simple Minimap v5.3.1", "author": "Xevyr", "versionMajor": 5, "versionMinor": 3, "versionBuild": 1,
            "steamPublishedFileId": "2898150544", "steamWorkshopFileIds": { "mainClient": "3719513784" },
            "folderName": "Simple_Minimap", "minimumVersion": "Enhanced", "fileSize": -559302544 }"#;
        let mut pak = vec![0u8, 0, 0, 0, 0xbd, 5, b'{'];
        pak.extend_from_slice(manifest);
        pak.extend_from_slice(&[0, 0x8f, 0x12]);
        pak.extend_from_slice(info);
        pak.extend_from_slice(&[0xff, 0, b'{', 1]);
        let m = find(&pak).unwrap();
        assert_eq!((m.name.as_str(), m.folder_name.as_str(), m.version().as_str()), ("Simple Minimap v5.3.1", "Simple_Minimap", "5.3.1"));
        assert!(m.for_enhanced());
        assert_eq!(m.ported_from(), Some("2898150544"));
        assert_eq!(find(&pak[..40]), None);
    }

    #[test]
    fn reads_modinfo_at_either_end_of_a_pak() {
        let info = br#"{"name": "Late", "folderName": "Late", "minimumVersion": "Enhanced"}"#;
        let path = std::env::temp_dir().join(format!("strata-conan-pak-{}.pak", std::process::id()));
        std::fs::write(&path, [vec![0u8; 200_000], info.to_vec(), vec![0u8; 10]].concat()).unwrap();
        assert_eq!(read(&path).map(|m| m.folder_name), Some("Late".into()));
        std::fs::write(&path, vec![0u8; 200_000]).unwrap();
        assert_eq!(read(&path), None);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn bbcode_becomes_plain_text() {
        let s = "Adds a chest.\r\n[img]https://x/y.gif[/img]\r\n\r\n\r\n[b]Bold[/b] and [url=https://a]a link[/url] [h1]Hi[/h1] [1, 2] [Note: kept]";
        assert_eq!(plain(s), "Adds a chest.\n\nBold and a link Hi [1, 2] [Note: kept]");
    }
}
