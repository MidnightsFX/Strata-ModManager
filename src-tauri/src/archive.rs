//! Unpacks mod archives, refusing entries that would land outside the target folder.

use crate::util::{Ctx, Res};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Total unpacked size allowed for one archive: more than the largest Skyrim texture packs,
/// less than an archive bomb.
const MAX_UNPACKED: u64 = 32 << 30;

/// Joins an archive entry's name onto `dest`, or None if it is absolute or climbs out.
pub fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let mut out = dest.to_path_buf();
    let mut depth = 0;
    for c in Path::new(&name.replace('\\', "/")).components() {
        match c {
            Component::Normal(p) => {
                out.push(p);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (depth > 0).then_some(out)
}

fn magic(path: &Path) -> Res<[u8; 6]> {
    let mut m = [0u8; 6];
    let mut f = File::open(path).ctx(|| format!("Could not open {}", path.display()))?;
    let _ = f.read(&mut m);
    Ok(m)
}

/// Unpacks a zip, 7z or rar archive into `dest` (created if missing).
pub fn extract(archive: &Path, dest: &Path) -> Res<()> {
    fs::create_dir_all(dest).ctx(|| format!("Could not create {}", dest.display()))?;
    let m = magic(archive)?;
    if m.starts_with(b"PK") {
        extract_zip(archive, dest)
    } else if m == [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C] {
        // Windows' tar reads the 7z methods the built-in reader lacks, such as BCJ2.
        extract_7z(archive, dest).or_else(|e| extract_with_tar(archive, dest).map_err(|_| e))
    } else if m.starts_with(b"Rar!") {
        extract_with_tar(archive, dest)
    } else {
        Err(format!("{} is not a zip, 7z or rar archive", archive.display()))
    }
}

fn extract_zip(archive: &Path, dest: &Path) -> Res<()> {
    let file = File::open(archive).ctx(|| format!("Could not open {}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).ctx(|| format!("{} is not a valid zip", archive.display()))?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).ctx(|| format!("Could not read {}", archive.display()))?;
        let name = entry.name().map(|n| n.into_owned()).ctx(|| format!("Could not read {}", archive.display()))?;
        let Some(out) = safe_join(dest, &name) else {
            return Err(format!("{} has an unsafe path: {name}", archive.display()));
        };
        if entry.is_dir() {
            fs::create_dir_all(&out).ctx(|| format!("Could not create {}", out.display()))?;
            continue;
        }
        total += entry.size();
        if total > MAX_UNPACKED {
            return Err(format!("{} unpacks to more than 32 GB", archive.display()));
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
        }
        let mut f = File::create(&out).ctx(|| format!("Could not write {}", out.display()))?;
        std::io::copy(&mut entry, &mut f).ctx(|| format!("Could not unpack {name}"))?;
    }
    Ok(())
}

fn extract_7z(archive: &Path, dest: &Path) -> Res<()> {
    let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty()).map_err(|e| format!("{} is not a 7z archive this app can read: {e}", archive.display()))?;
    let mut total = 0u64;
    let mut refused: Option<String> = None;
    let result = reader.for_each_entries(|entry, data| {
        let Some(out) = safe_join(dest, entry.name()) else {
            refused = Some(format!("{} has an unsafe path: {}", archive.display(), entry.name()));
            return Ok(false);
        };
        if entry.is_directory() {
            fs::create_dir_all(&out)?;
            return Ok(true);
        }
        total += entry.size();
        if total > MAX_UNPACKED {
            refused = Some(format!("{} unpacks to more than 32 GB", archive.display()));
            return Ok(false);
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        std::io::copy(data, &mut File::create(&out)?)?;
        Ok(true)
    });
    if let Some(r) = refused {
        return Err(r);
    }
    result.map_err(|e| format!("Could not unpack {}: {e}", archive.display()))
}

/// Windows' own `tar` (libarchive) reads rar archives.
fn extract_with_tar(archive: &Path, dest: &Path) -> Res<()> {
    let out = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .output()
        .map_err(|e| format!("Could not run tar to unpack {}: {e}", archive.display()))?;
    if !out.status.success() {
        return Err(format!("Could not unpack {}: {}", archive.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    // tar has its own checks, but make sure nothing escaped through a link.
    for f in crate::files::walk(dest) {
        if fs::symlink_metadata(&f).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            let _ = fs::remove_file(&f);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unsafe_names_are_refused() {
        let d = Path::new("/x");
        assert!(safe_join(d, "../evil.dll").is_none());
        assert!(safe_join(d, "a/../../evil.dll").is_none());
        assert!(safe_join(d, "/abs.dll").is_none());
        assert!(safe_join(d, "").is_none());
        assert_eq!(safe_join(d, "plugins\\a.dll").unwrap(), Path::new("/x/plugins/a.dll"));
        assert_eq!(safe_join(d, "./a/b.txt").unwrap(), Path::new("/x/a/b.txt"));
    }

    /// Windows' tar (libarchive) can write 7z, which makes a real archive to read back.
    #[test]
    #[cfg(windows)]
    fn seven_zip_unpacks() {
        let dir = std::env::temp_dir().join(format!("strata-7z-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/plugins")).unwrap();
        fs::write(dir.join("src/plugins/Mod.dll"), "dll bytes").unwrap();
        fs::write(dir.join("src/manifest.json"), "{}").unwrap();
        let made = std::process::Command::new("tar").args(["--format", "7zip", "-cf"]).arg(dir.join("m.7z")).arg("-C").arg(dir.join("src")).args(["plugins", "manifest.json"]).status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("tar cannot write 7z here; skipped");
            return;
        }
        extract(&dir.join("m.7z"), &dir.join("out")).unwrap();
        assert_eq!(fs::read_to_string(dir.join("out/plugins/Mod.dll")).unwrap(), "dll bytes");
        assert!(dir.join("out/manifest.json").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn zip_slip_is_rejected_and_good_zips_unpack() {
        let dir = std::env::temp_dir().join(format!("strata-archive-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, entries: &[(&str, &str)]| {
            let path = dir.join(name);
            let mut w = zip::ZipWriter::new(File::create(&path).unwrap());
            for (n, body) in entries {
                w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
            path
        };
        let good = make("good.zip", &[("manifest.json", "{}"), ("plugins/a.dll", "x")]);
        extract(&good, &dir.join("out")).unwrap();
        assert!(dir.join("out/plugins/a.dll").is_file());
        let bad = make("bad.zip", &[("../escape.txt", "x")]);
        assert!(extract(&bad, &dir.join("out2")).is_err());
        assert!(!dir.join("escape.txt").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
