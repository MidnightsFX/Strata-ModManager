//! `ConanSandbox/Mods/modlist.txt`: the paks the game loads, one per line in load order.

use crate::util::{write_atomic, Ctx, Res};
use std::fs;
use std::path::{Path, PathBuf};

pub const FILE: &str = "modlist.txt";
/// The list Strata first replaced, kept so the user can go back to it.
const ORIGINAL: &str = "modlist.txt.strata-original";

/// The paks a list names, in order. A `*` before a path is how the game writes its lines.
pub fn parse(text: &str) -> Vec<PathBuf> {
    text.lines().map(|l| l.trim().trim_start_matches('*').trim()).filter(|l| !l.is_empty()).map(PathBuf::from).collect()
}

pub fn read(path: &Path) -> Res<Vec<PathBuf>> {
    Ok(parse(&fs::read_to_string(path).ctx(|| format!("Could not read {}", path.display()))?))
}

/// The list as the game writes it: `*`, the pak's folder, `/` and its file name, CRLF between
/// lines and none after the last.
pub fn render(paks: &[PathBuf]) -> String {
    paks.iter()
        .map(|p| match (p.parent(), p.file_name()) {
            (Some(dir), Some(name)) if !dir.as_os_str().is_empty() => format!("*{}/{}", dir.display(), name.to_string_lossy()),
            _ => format!("*{}", p.display()),
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// Writes the list to `path`, first keeping the list there as `modlist.txt.strata-original`
/// if Strata never replaced one there before.
pub fn write(path: &Path, paks: &[PathBuf]) -> Res<()> {
    let original = path.with_file_name(ORIGINAL);
    if path.is_file() && !original.exists() {
        fs::copy(path, &original).ctx(|| format!("Could not keep a copy of {}", path.display()))?;
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ctx(|| format!("Could not create {}", dir.display()))?;
    }
    write_atomic(path, render(paks).as_bytes())
}

/// The same file, whichever slashes and case a path uses.
pub fn same(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "*C:\\Program Files (x86)\\Steam\\steamapps\\workshop\\content\\440900\\3719513784/Simple_Minimap.pak\r\n*C:\\Program Files (x86)\\Steam\\steamapps\\workshop\\content\\440900\\3723101055/SortingBox.pak";

    #[test]
    fn writes_the_list_the_way_the_game_does() {
        let paks = parse(GAME);
        assert_eq!(paks.len(), 2);
        assert!(same(&paks[1], Path::new(r"c:\program files (x86)\steam\steamapps\workshop\content\440900\3723101055\SortingBox.pak")));
        let dir = PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\workshop\content\440900");
        let built = [dir.join("3719513784").join("Simple_Minimap.pak"), dir.join("3723101055").join("SortingBox.pak")];
        if cfg!(windows) {
            assert_eq!(render(&built), GAME);
        }
        assert_eq!(parse("\r\n  *Loose.pak \r\n\r\n"), vec![PathBuf::from("Loose.pak")]);
        assert_eq!(render(&[PathBuf::from("Loose.pak")]), "*Loose.pak");
    }

    #[test]
    fn keeps_the_first_list_it_replaces() {
        let dir = std::env::temp_dir().join(format!("strata-conan-modlist-{}", std::process::id()));
        let path = dir.join(FILE);
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "*Theirs.pak").unwrap();
        write(&path, &[PathBuf::from("A.pak")]).unwrap();
        write(&path, &[PathBuf::from("B.pak")]).unwrap();
        assert_eq!(fs::read_to_string(dir.join(ORIGINAL)).unwrap(), "*Theirs.pak");
        assert_eq!(fs::read_to_string(&path).unwrap(), "*B.pak");
        fs::remove_dir_all(&dir).unwrap();
    }
}
