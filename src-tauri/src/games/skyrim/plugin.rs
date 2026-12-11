//! What a plugin (.esm, .esp, .esl) says about itself in its TES4 header record.

use super::Edition;
use crate::formats::cp1252;
use crate::util::{Ctx, Res};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MASTER: u32 = 0x1;
/// Only Skyrim Special Edition knows light plugins; the original game ignores the flag.
const LIGHT: u32 = 0x200;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    pub master_flag: bool,
    pub light_flag: bool,
    /// 43 for the original game's Creation Kit, 44 for Special Edition's.
    pub form_version: u16,
    pub author: String,
    pub description: String,
    pub masters: Vec<String>,
}

pub fn is_plugin(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".esp") || lower.ends_with(".esm") || lower.ends_with(".esl")
}

fn ext_is(name: &str, ext: &str) -> bool {
    name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(ext)
}

impl Header {
    /// The game loads it with the masters, before every plugin that is not one. Special Edition
    /// treats .esm and .esl files as masters whatever their flag says.
    pub fn is_master(&self, name: &str, edition: Edition) -> bool {
        self.master_flag || (edition == Edition::Se && (ext_is(name, ".esm") || ext_is(name, ".esl")))
    }

    /// It takes no full load order slot (Special Edition only).
    pub fn is_light(&self, name: &str, edition: Edition) -> bool {
        edition == Edition::Se && (self.light_flag || ext_is(name, ".esl"))
    }
}

fn zstring(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    cp1252::decode(&data[..end])
}

pub fn parse(bytes: &[u8]) -> Res<Header> {
    if bytes.len() < 24 || &bytes[..4] != b"TES4" {
        return Err("it is not a Skyrim plugin".into());
    }
    let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let size = u32_at(4) as usize;
    let flags = u32_at(8);
    let form_version = u16::from_le_bytes([bytes[20], bytes[21]]);
    let body = bytes.get(24..24 + size).ok_or("its header is cut short")?;
    let mut h = Header { master_flag: flags & MASTER != 0, light_flag: flags & LIGHT != 0, form_version, ..Default::default() };
    let mut at = 0;
    let mut next_size: Option<usize> = None;
    while at + 6 <= body.len() {
        let kind = &body[at..at + 4];
        let len = next_size.take().unwrap_or(u16::from_le_bytes([body[at + 4], body[at + 5]]) as usize);
        let data = body.get(at + 6..at + 6 + len).ok_or("its header is cut short")?;
        match kind {
            b"XXXX" if len == 4 => next_size = Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize),
            b"MAST" => h.masters.push(zstring(data)),
            b"CNAM" => h.author = zstring(data),
            b"SNAM" => h.description = zstring(data),
            _ => {}
        }
        at += 6 + len;
    }
    Ok(h)
}

/// Reads only the header record, however big the plugin is.
pub fn read(path: &Path) -> Res<Header> {
    let mut f = File::open(path).ctx(|| format!("Could not open {}", path.display()))?;
    let mut head = [0u8; 24];
    f.read_exact(&mut head).map_err(|_| "it is not a Skyrim plugin".to_string())?;
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if &head[..4] != b"TES4" || size > 1 << 24 {
        return Err("it is not a Skyrim plugin".into());
    }
    let mut bytes = head.to_vec();
    bytes.resize(24 + size, 0);
    f.read_exact(&mut bytes[24..]).map_err(|_| "its header is cut short".to_string())?;
    parse(&bytes)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A plugin header with these flags, form version and masters.
    pub fn make(flags: u32, form: u16, masters: &[&str], author: &str) -> Vec<u8> {
        let mut body = Vec::new();
        let mut sub = |kind: &[u8], data: &[u8]| {
            body.extend_from_slice(kind);
            body.extend_from_slice(&(data.len() as u16).to_le_bytes());
            body.extend_from_slice(data);
        };
        sub(b"HEDR", &[0x9a, 0x99, 0xd9, 0x3f, 1, 0, 0, 0, 0, 8, 0, 0]);
        sub(b"CNAM", &[cp1252::encode(author).unwrap(), vec![0]].concat());
        sub(b"SNAM", b"A test plugin\0");
        for m in masters {
            sub(b"MAST", format!("{m}\0").as_bytes());
            sub(b"DATA", &[0; 8]);
        }
        let mut out = b"TES4".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&form.to_le_bytes());
        out.extend_from_slice(&[0; 2]);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn headers_name_their_masters_and_flags() {
        let h = parse(&make(MASTER | LIGHT, 44, &["Skyrim.esm", "Update.esm"], "Jöe")).unwrap();
        assert_eq!(h.masters, ["Skyrim.esm", "Update.esm"]);
        assert!(h.master_flag && h.light_flag);
        assert_eq!((h.form_version, h.author.as_str(), h.description.as_str()), (44, "Jöe", "A test plugin"));

        let esp = parse(&make(0, 43, &[], "")).unwrap();
        assert!(!esp.is_master("Mod.esp", Edition::Se) && esp.is_master("Mod.esm", Edition::Se) && !esp.is_master("Mod.esm", Edition::Le));
        assert!(esp.is_light("Mod.esl", Edition::Se) && !esp.is_light("Mod.esl", Edition::Le));
        assert!(parse(b"TES3 not skyrim at all, really").is_err());
        assert!(parse(&make(0, 44, &["A.esm"], "x")[..30]).is_err());
    }
}
