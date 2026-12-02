//! HTTP for mod sources: package indexes, READMEs and package downloads.

use crate::util::{Ctx, Res};
use serde::de::DeserializeOwned;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// Package indexes run to tens of MB and some mods to hundreds; this only stops a runaway server.
const MAX_BYTES: u64 = 2 << 30;

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // Read timeouts, not a whole-request timeout: a large download may take minutes.
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .user_agent(concat!("SteamModManager/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

fn describe(url: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("{url} answered {code}"),
        ureq::Error::Transport(t) => format!("Could not reach {url}: {t}"),
    }
}

pub fn get_bytes(url: &str) -> Res<Vec<u8>> {
    let resp = agent().get(url).call().map_err(|e| describe(url, e))?;
    read_all(resp)
}

fn read_all(resp: ureq::Response) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    resp.into_reader().take(MAX_BYTES).read_to_end(&mut out).map_err(|e| format!("Download failed: {e}"))?;
    Ok(out)
}

pub fn get_json<T: DeserializeOwned>(url: &str) -> Res<T> {
    let bytes = get_bytes(url)?;
    serde_json::from_slice(&gunzip_if_needed(bytes)?).ctx(|| format!("Unexpected answer from {url}"))
}

/// A GET that returns None when the server says the resource is unchanged since `since`
/// (a `Last-Modified` value from an earlier answer). Otherwise the body and its `Last-Modified`.
pub fn get_if_modified(url: &str, since: Option<&str>) -> Res<Option<(Vec<u8>, Option<String>)>> {
    let mut req = agent().get(url);
    if let Some(s) = since {
        req = req.set("If-Modified-Since", s);
    }
    let resp = req.call().map_err(|e| describe(url, e))?;
    if resp.status() == 304 {
        return Ok(None);
    }
    let last_modified = resp.header("Last-Modified").map(str::to_string);
    Ok(Some((read_all(resp)?, last_modified)))
}

/// Thunderstore serves its listing as gzip files, sometimes also with a gzip
/// `Content-Encoding` that the HTTP client already undid, so look at the bytes.
pub fn gunzip_if_needed(bytes: Vec<u8>) -> Res<Vec<u8>> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::with_capacity(bytes.len() * 8);
        flate2::read::GzDecoder::new(&bytes[..]).take(MAX_BYTES).read_to_end(&mut out).map_err(|e| format!("Bad gzip data: {e}"))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}

/// Downloads to `dest`, reporting (bytes so far, total if known) about every 256 KB.
pub fn download(url: &str, dest: &Path, mut progress: impl FnMut(u64, Option<u64>)) -> Res<u64> {
    let resp = agent().get(url).call().map_err(|e| describe(url, e))?;
    let total = resp.header("Content-Length").and_then(|v| v.parse().ok());
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    let mut file = File::create(dest).ctx(|| format!("Could not write {}", dest.display()))?;
    let mut reader = resp.into_reader().take(MAX_BYTES);
    let mut buf = vec![0u8; 64 * 1024];
    let (mut done, mut reported) = (0u64, 0u64);
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download of {url} failed: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).ctx(|| format!("Could not write {}", dest.display()))?;
        done += n as u64;
        if done - reported >= 256 * 1024 {
            reported = done;
            progress(done, total);
        }
    }
    progress(done, total);
    if let Some(t) = total.filter(|t| *t != done) {
        return Err(format!("Download of {url} stopped after {done} of {t} bytes"));
    }
    Ok(done)
}
