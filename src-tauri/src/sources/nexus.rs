//! Nexus Mods. Browsing uses the public GraphQL API (no key needed). Downloading needs the
//! user's personal API key: Premium accounts get links from the API, others through the nxm://
//! link the site's "Mod Manager Download" button sends to the app.

use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::sync::Mutex;

const API: &str = "https://api.nexusmods.com";
const GRAPHQL: &str = "https://api.nexusmods.com/v2/graphql";

/// Nexus asks every app to name itself on each request.
fn request(method: &str, url: &str, key: Option<&str>) -> ureq::Request {
    let mut r = crate::net::agent()
        .request(method, url)
        .set("Application-Name", "Strata")
        .set("Application-Version", env!("CARGO_PKG_VERSION"))
        .set("Accept", "application/json");
    if let Some(k) = key {
        r = r.set("apikey", k);
    }
    r
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimit {
    pub daily_remaining: Option<u32>,
    pub hourly_remaining: Option<u32>,
}

static RATE: Mutex<RateLimit> = Mutex::new(RateLimit { daily_remaining: None, hourly_remaining: None });

pub fn rate_limit() -> RateLimit {
    RATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn call(req: ureq::Request, body: Option<serde_json::Value>) -> Res<String> {
    let url = req.url().to_string();
    let resp = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
        None => req.call(),
    };
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(401, _)) => return Err("Nexus Mods did not accept the API key. Check it in Settings.".into()),
        Err(ureq::Error::Status(403, _)) => return Err("Nexus Mods only gives direct downloads to Premium members. Use the Download on Nexus button instead.".into()),
        Err(ureq::Error::Status(410, _)) => return Err("That download link has expired. Click Mod Manager Download on the site again.".into()),
        Err(ureq::Error::Status(429, _)) => return Err("Nexus Mods' request limit is used up for now. Try again in an hour.".into()),
        Err(ureq::Error::Status(code, _)) => return Err(format!("Nexus Mods answered {code} for {url}")),
        Err(ureq::Error::Transport(t)) => return Err(format!("Could not reach Nexus Mods: {t}")),
    };
    {
        let mut rate = RATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = resp.header("X-RL-Daily-Remaining").and_then(|v| v.parse().ok()) {
            rate.daily_remaining = Some(v);
        }
        if let Some(v) = resp.header("X-RL-Hourly-Remaining").and_then(|v| v.parse().ok()) {
            rate.hourly_remaining = Some(v);
        }
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| format!("Could not read Nexus Mods' answer: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn graphql<T: for<'de> Deserialize<'de>>(query: &str, variables: serde_json::Value) -> Res<T> {
    #[derive(Deserialize)]
    struct Answer<T> {
        data: Option<T>,
        #[serde(default)]
        errors: Vec<serde_json::Value>,
    }
    let text = call(request("POST", GRAPHQL, None), Some(json!({ "query": query, "variables": variables })))?;
    let a: Answer<T> = serde_json::from_str(&text).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    match a.data {
        Some(d) if a.errors.is_empty() => Ok(d),
        _ => Err(format!("Nexus Mods could not answer: {}", a.errors.first().and_then(|e| e["message"].as_str()).unwrap_or("no data"))),
    }
}

#[cfg(windows)]
fn entry() -> Res<keyring::Entry> {
    keyring::Entry::new("Strata", "nexusmods-api-key").map_err(|e| e.to_string())
}

/// The saved key: in Windows' Credential Manager, elsewhere in a file only the user can read.
pub fn load_key(data: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        let _ = data;
        entry().ok()?.get_password().ok().filter(|k| !k.is_empty())
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string(data.join("nexus-key")).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }
}

pub fn save_key(data: &Path, key: Option<&str>) -> Res<()> {
    #[cfg(windows)]
    {
        let _ = data;
        let e = entry()?;
        match key {
            Some(k) => e.set_password(k).map_err(|e| format!("Could not save the key: {e}")),
            None => match e.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(err) => Err(err.to_string()),
            },
        }
    }
    #[cfg(not(windows))]
    {
        let path = data.join("nexus-key");
        match key {
            Some(k) => {
                crate::util::write_atomic(&path, k.as_bytes())?;
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())
            }
            None => {
                let _ = std::fs::remove_file(path);
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub name: String,
    pub premium: bool,
}

pub fn validate(key: &str) -> Res<Account> {
    #[derive(Deserialize)]
    struct V {
        name: String,
        #[serde(default)]
        is_premium: bool,
    }
    let v: V = serde_json::from_str(&call(request("GET", &format!("{API}/v1/users/validate.json"), Some(key)), None)?).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    Ok(Account { name: v.name, premium: v.is_premium })
}

/// The GraphQL API sends `null` for empty fields (older files have no description, for
/// example), which `#[serde(default)]` alone does not accept.
fn or_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusMod {
    pub mod_id: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub summary: String,
    #[serde(default, deserialize_with = "or_default")]
    pub author: String,
    #[serde(default, deserialize_with = "or_default")]
    pub version: String,
    #[serde(default, deserialize_with = "or_default")]
    pub endorsements: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub downloads: u64,
    #[serde(default)]
    pub picture_url: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub adult_content: bool,
    #[serde(default)]
    pub mod_category: Option<Category>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusPage {
    pub total: usize,
    pub mods: Vec<NexusMod>,
}

const MOD_FIELDS: &str = "modId name summary author version endorsements downloads pictureUrl thumbnailUrl updatedAt createdAt adultContent modCategory { name }";

/// Valheim mods on Nexus: by name, newest, or most endorsed. `sort` is one of endorsements,
/// downloads, updatedAt, createdAt, name.
pub fn search(game: &str, text: &str, sort: &str, offset: usize, count: usize, adult: bool) -> Res<NexusPage> {
    #[derive(Deserialize)]
    struct D {
        mods: Mods,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Mods {
        total_count: usize,
        nodes: Vec<NexusMod>,
    }
    let sort = if ["endorsements", "downloads", "updatedAt", "createdAt", "name"].contains(&sort) { sort } else { "endorsements" };
    let direction = if sort == "name" { "ASC" } else { "DESC" };
    let mut filter = json!({ "gameDomainName": { "value": game, "op": "EQUALS" } });
    if !text.trim().is_empty() {
        filter["name"] = json!({ "value": text.trim(), "op": "WILDCARD" });
    }
    if !adult {
        filter["adultContent"] = json!({ "value": false, "op": "EQUALS" });
    }
    let query = format!("query Mods($filter: ModsFilter, $sort: [ModsSort!], $offset: Int, $count: Int) {{ mods(filter: $filter, sort: $sort, offset: $offset, count: $count) {{ totalCount nodes {{ {MOD_FIELDS} }} }} }}");
    let d: D = graphql(&query, json!({ "filter": filter, "sort": [{ sort: { "direction": direction } }], "offset": offset, "count": count.clamp(1, 100) }))?;
    Ok(NexusPage { total: d.mods.total_count, mods: d.mods.nodes })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusFile {
    pub file_id: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub version: String,
    /// MAIN, OPTIONAL, UPDATE, MISCELLANEOUS, OLD_VERSION, ARCHIVED, REMOVED.
    #[serde(default, deserialize_with = "or_default")]
    pub category: String,
    #[serde(default)]
    pub size_in_bytes: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub date: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub description: String,
    #[serde(default, deserialize_with = "or_default")]
    pub uri: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NexusDetails {
    #[serde(flatten)]
    pub info: NexusMod,
    /// The description as safe HTML.
    pub description: String,
    pub files: Vec<NexusFile>,
    pub page: String,
}

pub fn details(game: &str, game_id: u64, mod_id: u64) -> Res<NexusDetails> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Full {
        #[serde(flatten)]
        info: NexusMod,
        #[serde(default, deserialize_with = "or_default")]
        description: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct D {
        #[serde(rename = "mod")]
        m: Full,
        mod_files: Vec<NexusFile>,
    }
    let query = format!("query Mod($modId: ID!, $gameId: ID!) {{ mod(modId: $modId, gameId: $gameId) {{ {MOD_FIELDS} description }} modFiles(modId: $modId, gameId: $gameId) {{ fileId name version category sizeInBytes date description uri }} }}");
    let d: D = graphql(&query, json!({ "modId": mod_id.to_string(), "gameId": game_id.to_string() }))?;
    let mut files: Vec<NexusFile> = d.mod_files.into_iter().filter(|f| !["REMOVED", "ARCHIVED"].contains(&f.category.as_str())).collect();
    let rank = |c: &str| match c {
        "MAIN" => 0,
        "UPDATE" => 1,
        "OPTIONAL" => 2,
        "MISCELLANEOUS" => 3,
        _ => 4,
    };
    files.sort_by(|a, b| rank(&a.category).cmp(&rank(&b.category)).then(b.date.cmp(&a.date)));
    let mut info = d.m.info;
    info.name = fix_mojibake(&info.name);
    info.summary = fix_mojibake(&info.summary);
    Ok(NexusDetails {
        description: bbcode_to_html(&fix_mojibake(&d.m.description)),
        page: format!("https://www.nexusmods.com/{game}/mods/{mod_id}"),
        info,
        files,
    })
}

/// The page that offers a file's "Mod Manager Download" button (it sends an nxm:// link).
pub fn manager_download_page(game: &str, mod_id: u64, file_id: u64) -> String {
    format!("https://www.nexusmods.com/{game}/mods/{mod_id}?tab=files&file_id={file_id}&nmm=1")
}

/// A "Mod Manager Download" link: `nxm://valheim/mods/<mod>/files/<file>?key=…&expires=…&user_id=…`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NxmLink {
    pub game: String,
    pub mod_id: u64,
    pub file_id: u64,
    pub key: Option<String>,
    pub expires: Option<u64>,
}

pub fn parse_nxm(link: &str) -> Res<NxmLink> {
    let bad = || format!("Not a Nexus Mods download link: {link}");
    let rest = link.trim().strip_prefix("nxm://").or_else(|| link.trim().strip_prefix("NXM://")).ok_or_else(bad)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let [game, "mods", mod_id, "files", file_id] = parts.as_slice() else { return Err(bad()) };
    let mut out = NxmLink {
        game: game.to_ascii_lowercase(),
        mod_id: mod_id.parse().map_err(|_| bad())?,
        file_id: file_id.parse().map_err(|_| bad())?,
        key: None,
        expires: None,
    };
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("key", v)) if !v.is_empty() => out.key = Some(v.to_string()),
            Some(("expires", v)) => out.expires = v.parse().ok(),
            _ => {}
        }
    }
    Ok(out)
}

/// Where to download a file from: Premium members can ask for any file, others need the key
/// and expiry from a link the site gave them.
pub fn download_url(api_key: &str, game: &str, mod_id: u64, file_id: u64, link: Option<&NxmLink>) -> Res<String> {
    #[derive(Deserialize)]
    struct Mirror {
        #[serde(rename = "URI")]
        uri: String,
    }
    let mut url = format!("{API}/v1/games/{game}/mods/{mod_id}/files/{file_id}/download_link.json");
    if let Some(l) = link {
        if let (Some(k), Some(e)) = (&l.key, l.expires) {
            url.push_str(&format!("?key={k}&expires={e}"));
        }
    }
    let mirrors: Vec<Mirror> = serde_json::from_str(&call(request("GET", &url, Some(api_key)), None)?).ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    mirrors.into_iter().next().map(|m| m.uri).ok_or_else(|| "Nexus Mods offered no download for that file.".into())
}

/// The newest file that replaces `file_id`, following Nexus's chain of file updates.
pub fn newer_file(api_key: &str, game: &str, mod_id: u64, file_id: u64) -> Res<Option<(u64, String)>> {
    #[derive(Deserialize)]
    struct Update {
        old_file_id: u64,
        new_file_id: u64,
    }
    #[derive(Deserialize)]
    struct File {
        file_id: u64,
        #[serde(default)]
        version: Option<String>,
    }
    #[derive(Deserialize)]
    struct Files {
        files: Vec<File>,
        #[serde(default)]
        file_updates: Vec<Update>,
    }
    let f: Files = serde_json::from_str(&call(request("GET", &format!("{API}/v1/games/{game}/mods/{mod_id}/files.json"), Some(api_key)), None)?)
        .ctx(|| "Unexpected answer from Nexus Mods".to_string())?;
    let mut current = file_id;
    let mut steps = 0;
    while let Some(u) = f.file_updates.iter().find(|u| u.old_file_id == current) {
        current = u.new_file_id;
        steps += 1;
        if steps > 1000 {
            break;
        }
    }
    if current == file_id {
        return Ok(None);
    }
    let version = f.files.iter().find(|x| x.file_id == current).and_then(|x| x.version.clone()).unwrap_or_default();
    Ok(Some((current, version)))
}

/// Nexus often serves text that was UTF-8 read as Windows-1252 ("JÃ¶tunn"). This undoes that
/// when the whole text maps back cleanly, and otherwise leaves it.
pub fn fix_mojibake(s: &str) -> String {
    if !s.contains(['Ã', 'Â', 'Ë', 'Ê', 'Ð', 'â']) {
        return s.to_string();
    }
    const CP1252: [(char, u8); 27] = [
        ('€', 0x80), ('‚', 0x82), ('ƒ', 0x83), ('„', 0x84), ('…', 0x85), ('†', 0x86), ('‡', 0x87), ('ˆ', 0x88), ('‰', 0x89),
        ('Š', 0x8A), ('‹', 0x8B), ('Œ', 0x8C), ('Ž', 0x8E), ('‘', 0x91), ('’', 0x92), ('“', 0x93), ('”', 0x94), ('•', 0x95),
        ('–', 0x96), ('—', 0x97), ('˜', 0x98), ('™', 0x99), ('š', 0x9A), ('›', 0x9B), ('œ', 0x9C), ('ž', 0x9E), ('Ÿ', 0x9F),
    ];
    let mut bytes = Vec::with_capacity(s.len());
    for c in s.chars() {
        let b = if (c as u32) < 0x100 {
            c as u32 as u8
        } else if let Some((_, b)) = CP1252.iter().find(|(x, _)| *x == c) {
            *b
        } else {
            return s.to_string();
        };
        bytes.push(b);
    }
    String::from_utf8(bytes).unwrap_or_else(|_| s.to_string())
}

/// Nexus descriptions mix BBCode and HTML; this turns the BBCode into HTML and sanitizes all of it.
pub fn bbcode_to_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + src.len() / 4);
    let mut rest = src;
    let mut open_heading: Vec<&'static str> = Vec::new();
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(']') else {
            out.push_str(after);
            rest = "";
            break;
        };
        let tag = &after[1..end];
        let (name, arg) = match tag.split_once('=') {
            Some((n, a)) => (n.trim().to_ascii_lowercase(), Some(a.trim().trim_matches(['"', '\'']))),
            None => (tag.trim().to_ascii_lowercase(), None),
        };
        let mut consumed = end + 1;
        let html: Option<String> = match (name.as_str(), arg) {
            ("b", _) => Some("<b>".into()),
            ("/b", _) => Some("</b>".into()),
            ("i", _) => Some("<i>".into()),
            ("/i", _) => Some("</i>".into()),
            ("u", _) => Some("<u>".into()),
            ("/u", _) => Some("</u>".into()),
            ("s", _) => Some("<s>".into()),
            ("/s", _) => Some("</s>".into()),
            ("size", Some(n)) => {
                let h = match n.parse::<u32>().unwrap_or(3) {
                    6.. => "h2",
                    5 => "h3",
                    4 => "h4",
                    _ => "span",
                };
                open_heading.push(h);
                Some(format!("<{h}>"))
            }
            ("/size", _) => Some(format!("</{}>", open_heading.pop().unwrap_or("span"))),
            ("heading", _) => Some("<h3>".into()),
            ("/heading", _) => Some("</h3>".into()),
            ("color" | "font" | "highlight", _) => Some("<span>".into()),
            ("/color" | "/font" | "/highlight", _) => Some("</span>".into()),
            ("center" | "left" | "right" | "justify", _) => Some("<div>".into()),
            ("/center" | "/left" | "/right" | "/justify", _) => Some("</div>".into()),
            ("quote", _) => Some("<blockquote>".into()),
            ("/quote", _) => Some("</blockquote>".into()),
            ("code", _) => Some("<pre><code>".into()),
            ("/code", _) => Some("</code></pre>".into()),
            ("spoiler", _) => Some("<details><summary>Spoiler</summary>".into()),
            ("/spoiler", _) => Some("</details>".into()),
            ("list", Some("1")) => Some("<ol>".into()),
            ("list", _) => Some("<ul>".into()),
            ("/list", _) => Some("</ul>".into()),
            ("*", _) => Some("<li>".into()),
            ("line" | "hr", _) => Some("<hr>".into()),
            ("url", Some(href)) => Some(format!("<a href=\"{}\">", attr(href))),
            ("/url", _) => Some("</a>".into()),
            ("url" | "img" | "youtube", None) => {
                let close = format!("[/{name}]");
                match after[end + 1..].to_ascii_lowercase().find(&close) {
                    Some(i) => {
                        let inner = after[end + 1..end + 1 + i].trim();
                        consumed = end + 1 + i + close.len();
                        Some(match name.as_str() {
                            "img" => format!("<img src=\"{}\">", attr(inner)),
                            "youtube" => format!("<a href=\"https://www.youtube.com/watch?v={}\">A video on YouTube</a>", attr(inner)),
                            _ => format!("<a href=\"{0}\">{0}</a>", attr(inner)),
                        })
                    }
                    None => None,
                }
            }
            _ => None,
        };
        match html {
            Some(h) => out.push_str(&h),
            None => {
                out.push('[');
                consumed = 1;
            }
        }
        rest = &after[consumed..];
    }
    out.push_str(rest);
    super::markdown::sanitize(&out)
}

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nxm_links() {
        let l = parse_nxm("nxm://valheim/mods/1138/files/9001?key=abcDEF&expires=1700000000&user_id=5").unwrap();
        assert_eq!(l, NxmLink { game: "valheim".into(), mod_id: 1138, file_id: 9001, key: Some("abcDEF".into()), expires: Some(1700000000) });
        let l = parse_nxm("nxm://Valheim/mods/1/files/2").unwrap();
        assert_eq!((l.game.as_str(), l.key), ("valheim", None));
        assert!(parse_nxm("nxm://valheim/collections/x/revisions/1").is_err());
        assert!(parse_nxm("https://evil/mods/1/files/2").is_err());
    }

    #[test]
    fn null_fields_are_empty() {
        let f: NexusFile = serde_json::from_str(r#"{"fileId":21232,"name":"EquipmentAndQuickSlots-3.0.0.zip","version":null,"category":"OLD_VERSION","sizeInBytes":null,"date":1787770341,"description":null,"uri":"35/be"}"#).unwrap();
        assert_eq!((f.description.as_str(), f.version.as_str(), f.size_in_bytes), ("", "", None));
        let m: NexusMod = serde_json::from_str(r#"{"modId":92,"name":"Equipment and Quick Slots","summary":null,"author":null,"endorsements":null,"modCategory":null}"#).unwrap();
        assert_eq!((m.summary.as_str(), m.endorsements), ("", 0));
    }

    #[test]
    fn mojibake_is_undone() {
        assert_eq!(fix_mojibake("JÃ¶tunn"), "Jötunn");
        assert_eq!(fix_mojibake("(/ËˆjÉ”Ë\u{90}tÊŠn/"), "(/ˈjɔːtʊn/");
        assert_eq!(fix_mojibake("plain"), "plain");
        assert_eq!(fix_mojibake("Ã and a real ✓"), "Ã and a real ✓");
    }

    #[test]
    fn bbcode() {
        let h = bbcode_to_html("[size=5][b]Title[/b][/size]\n<br />Text [url=https://a.b]link[/url] [img]https://a.b/i.png[/img] [list][*]one[*]two[/list] [color=red]red[/color] [unknown]x [url=javascript:alert(1)]bad[/url]<script>x</script>");
        assert!(h.contains("<h3><b>Title</b></h3>"), "{h}");
        assert!(h.contains(r#"<a href="https://a.b""#));
        assert!(h.contains(r#"<img src="https://a.b/i.png">"#));
        assert!(h.contains("<li>one</li>"));
        assert!(h.contains("[unknown]x"));
        assert!(!h.contains("javascript") && !h.contains("<script"));
    }
}
