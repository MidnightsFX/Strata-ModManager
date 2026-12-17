use url::Url;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModArg {
    /// None when the source was left out, so any of the game's sources may have it.
    pub source: Option<String>,
    pub id: String,
    pub version: Option<String>,
    /// The game a page's address is for: Nexus Mods' domain, a Thunderstore community.
    pub site_game: Option<String>,
    /// The whole nxm:// link, whose key lets a free Nexus Mods account download.
    pub nxm: Option<String>,
}

pub fn parse(arg: &str) -> Result<ModArg, String> {
    let arg = arg.trim();
    if arg.is_empty() {
        return Err("A mod's name is empty.".into());
    }
    let lower = arg.to_ascii_lowercase();
    if lower.starts_with("nxm://") {
        let link = strata_core::sources::nexus::parse_nxm(arg)?;
        return Ok(ModArg {
            source: Some("nexus".into()),
            id: link.mod_id.to_string(),
            version: Some(link.file_id.to_string()),
            site_game: Some(link.game),
            nxm: Some(arg.to_string()),
        });
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return page(arg);
    }
    if let Some((source, rest)) = arg.split_once(':') {
        if !source.is_empty() && !rest.is_empty() && source.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            let (id, version) = split_version(rest);
            return Ok(ModArg { source: Some(source.to_ascii_lowercase()), id, version, ..Default::default() });
        }
    }
    if let Some((id, version)) = dependency_string(arg) {
        return Ok(ModArg { id, version: Some(version), ..Default::default() });
    }
    let (id, version) = split_version(arg);
    Ok(ModArg { id, version, ..Default::default() })
}

fn split_version(s: &str) -> (String, Option<String>) {
    match s.rsplit_once('@') {
        Some((id, v)) if !id.is_empty() && !v.is_empty() => (id.to_string(), Some(v.to_string())),
        _ => (s.to_string(), None),
    }
}

/// `Owner-Name-1.2.3`, as Thunderstore manifests list dependencies.
fn dependency_string(s: &str) -> Option<(String, String)> {
    let (rest, version) = s.rsplit_once('-')?;
    let parts: Vec<&str> = version.split('.').collect();
    let numeric = parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let (owner, name) = rest.split_once('-')?;
    (numeric && !owner.is_empty() && !name.is_empty() && !name.contains('-')).then(|| (rest.to_string(), version.to_string()))
}

fn page(address: &str) -> Result<ModArg, String> {
    let url = Url::parse(address).map_err(|e| format!("Not an address: {address} ({e})"))?;
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let segs: Vec<&str> = url.path_segments().map(|s| s.filter(|p| !p.is_empty()).collect()).unwrap_or_default();
    let query = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.to_string()).filter(|v| !v.is_empty());
    let unknown = || format!("Not a mod's page: {address}");
    let of = |source: &str, id: String, version: Option<String>, site_game: Option<String>| ModArg { source: Some(source.into()), id, version, site_game, nxm: None };

    if host == "steamcommunity.com" || host.ends_with(".steamcommunity.com") {
        let id = query("id").filter(|id| id.bytes().all(|b| b.is_ascii_digit())).ok_or_else(unknown)?;
        return Ok(of("workshop", id, None, None));
    }
    if host == "nexusmods.com" || host.ends_with(".nexusmods.com") {
        let [game, "mods", id, ..] = segs.as_slice() else { return Err(unknown()) };
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(unknown());
        }
        return Ok(of("nexus", id.to_string(), query("file_id"), Some(game.to_ascii_lowercase())));
    }
    if host == "modrinth.com" || host.ends_with(".modrinth.com") {
        let (slug, version) = match segs.as_slice() {
            [_kind, slug, "version", v, ..] => (slug, Some(v.to_string())),
            [_kind, slug, ..] => (slug, None),
            _ => return Err(unknown()),
        };
        return Ok(of("modrinth", slug.to_string(), version, None));
    }
    if host == "curseforge.com" || host.ends_with(".curseforge.com") {
        let (slug, file) = match segs.as_slice() {
            [_game, _class, slug, "files", file, ..] | [_game, _class, slug, "download", file, ..] => (slug, Some(file.to_string())),
            [_game, _class, slug, ..] => (slug, None),
            _ => return Err(unknown()),
        };
        return Ok(of("curseforge", slug.to_string(), file.filter(|f| f.bytes().all(|b| b.is_ascii_digit())), None));
    }
    // Thunderstore and sites built like it: /c/<community>/p/<owner>/<name>/v/<version>/, the old
    // <community>.thunderstore.io/package/<owner>/<name>/<version>/ and its download links.
    let source = host.ends_with("thunderstore.io").then(|| "thunderstore".to_string());
    let (community, owner, name, version) = match segs.as_slice() {
        ["c", community, "p", owner, name, "v", v, ..] => (Some(community.to_string()), owner, name, Some(v.to_string())),
        ["c", community, "p", owner, name, ..] => (Some(community.to_string()), owner, name, None),
        ["package", "download", owner, name, v, ..] => (None, owner, name, Some(v.to_string())),
        ["package", owner, name, v, ..] => (None, owner, name, Some(v.to_string())),
        ["package", owner, name] => (None, owner, name, None),
        _ => return Err(unknown()),
    };
    let community = community.or_else(|| host.strip_suffix(".thunderstore.io").filter(|c| *c != "www").map(str::to_string));
    Ok(ModArg { source, id: format!("{owner}-{name}"), version, site_game: community, nxm: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arg(source: Option<&str>, id: &str, version: Option<&str>, site_game: Option<&str>) -> ModArg {
        ModArg { source: source.map(Into::into), id: id.into(), version: version.map(Into::into), site_game: site_game.map(Into::into), nxm: None }
    }

    #[test]
    fn source_and_id() {
        assert_eq!(parse("thunderstore:Owner-Name@1.2.3").unwrap(), arg(Some("thunderstore"), "Owner-Name", Some("1.2.3"), None));
        assert_eq!(parse("Nexus:266@4321").unwrap(), arg(Some("nexus"), "266", Some("4321"), None));
        assert_eq!(parse("modrinth:sodium").unwrap(), arg(Some("modrinth"), "sodium", None, None));
        assert_eq!(parse("curseforge:238222").unwrap(), arg(Some("curseforge"), "238222", None, None));
        assert_eq!(parse("workshop:2009463077").unwrap(), arg(Some("workshop"), "2009463077", None, None));
    }

    #[test]
    fn bare() {
        assert_eq!(parse(" Owner-Name ").unwrap(), arg(None, "Owner-Name", None, None));
        assert_eq!(parse("Owner-Name@1.0.0").unwrap(), arg(None, "Owner-Name", Some("1.0.0"), None));
        assert_eq!(parse("denikson-BepInExPack_Valheim-5.4.2202").unwrap(), arg(None, "denikson-BepInExPack_Valheim", Some("5.4.2202"), None));
        assert_eq!(parse("2009463077").unwrap(), arg(None, "2009463077", None, None));
        assert_eq!(parse("Jotunn").unwrap(), arg(None, "Jotunn", None, None));
        assert_eq!(parse("Better-Archery-Plus").unwrap(), arg(None, "Better-Archery-Plus", None, None));
        assert!(parse("  ").is_err());
    }

    #[test]
    fn thunderstore_pages() {
        let want = arg(Some("thunderstore"), "ValheimModding-Jotunn", None, Some("valheim"));
        assert_eq!(parse("https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/").unwrap(), want);
        assert_eq!(parse("https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/v/2.20.1/").unwrap().version.as_deref(), Some("2.20.1"));
        assert_eq!(parse("https://valheim.thunderstore.io/package/ValheimModding/Jotunn/").unwrap(), want);
        assert_eq!(
            parse("https://thunderstore.io/package/download/ValheimModding/Jotunn/2.20.1/").unwrap(),
            arg(Some("thunderstore"), "ValheimModding-Jotunn", Some("2.20.1"), None)
        );
        assert_eq!(parse("https://example.org/c/valheim/p/A/B/").unwrap(), arg(None, "A-B", None, Some("valheim")));
    }

    #[test]
    fn other_pages() {
        assert_eq!(
            parse("https://www.nexusmods.com/skyrimspecialedition/mods/266?tab=files&file_id=4321").unwrap(),
            arg(Some("nexus"), "266", Some("4321"), Some("skyrimspecialedition"))
        );
        assert_eq!(parse("https://www.nexusmods.com/valheim/mods/387").unwrap(), arg(Some("nexus"), "387", None, Some("valheim")));
        assert_eq!(parse("https://modrinth.com/mod/sodium").unwrap(), arg(Some("modrinth"), "sodium", None, None));
        assert_eq!(parse("https://modrinth.com/mod/sodium/version/mc1.21.1-0.6.0").unwrap(), arg(Some("modrinth"), "sodium", Some("mc1.21.1-0.6.0"), None));
        assert_eq!(parse("https://www.curseforge.com/minecraft/mc-mods/jei").unwrap(), arg(Some("curseforge"), "jei", None, None));
        assert_eq!(parse("https://www.curseforge.com/minecraft/mc-mods/jei/files/5846810").unwrap(), arg(Some("curseforge"), "jei", Some("5846810"), None));
        let want = arg(Some("workshop"), "2009463077", None, None);
        assert_eq!(parse("https://steamcommunity.com/sharedfiles/filedetails/?id=2009463077").unwrap(), want);
        assert_eq!(parse("https://steamcommunity.com/workshop/filedetails/?id=2009463077&searchtext=").unwrap(), want);
        assert!(parse("https://example.org/mods/1").is_err());
        assert!(parse("https://steamcommunity.com/app/294100").is_err());
    }

    #[test]
    fn nxm_links() {
        let a = parse("nxm://skyrimspecialedition/mods/266/files/4321?key=abc&expires=99&user_id=1").unwrap();
        assert_eq!((a.source.as_deref(), a.id.as_str(), a.version.as_deref(), a.site_game.as_deref()), (Some("nexus"), "266", Some("4321"), Some("skyrimspecialedition")));
        assert!(a.nxm.is_some());
        assert!(parse("nxm://valheim/mods/x").is_err());
    }
}
