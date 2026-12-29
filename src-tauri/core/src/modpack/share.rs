//! Sharing a profile as a code and making a profile from one, for any game. The code itself is
//! in [`super::code`].

use super::code::Shared;
use super::engine::{check_for, config_files, follow, missing_sources, snapshot, Cx, Outcome, PackGame, Remote};
use super::*;
use crate::common::game::source_name;
use crate::common::mods::ProgressFn;
use crate::common::profiles::{self, AnyProfile};
use crate::formats::ini::{self, Dialect};
use crate::steam::webapi;
use std::collections::HashMap;

/// What a code's only revision is called.
pub(super) const REVISION: &str = "1";

const TOO_LARGE: &str = "It is larger than 8 MB.";
const NOT_TEXT: &str = "It is not UTF-8 text.";

/// Where the definition a code held is kept: `id` is hashed because it comes from a profile's file.
pub(super) fn code_path(data: &Path, id: &str) -> PathBuf {
    data.join("modpacks").join("revisions").join(format!("code-{}.json", &sha256_hex(id.as_bytes())[..16]))
}

/// What a code holds of a settings file: the settings not at their default where the file says
/// what that is, else all of it, less `leave_out`. None when nothing is left.
fn shared_text(dialect: Option<Dialect>, text: &str, leave_out: &[(String, String)]) -> Option<String> {
    let text = match dialect {
        Some(Dialect::Cfg) => changed_settings(text)?,
        _ => text.to_string(),
    };
    match dialect {
        Some(d) if !leave_out.is_empty() => Some(ini::remove(d, &text, leave_out)).filter(|t| !ini::entries(d, t).is_empty()),
        _ => Some(text),
    }
}

/// Whether a setting may hold something its owner would not post in a chat. A number under a
/// name such as `TokenCost` is no secret, but a password can be one.
fn looks_secret(key: &str, value: &str) -> bool {
    const PASSWORDS: [&str; 5] = ["password", "passwd", "passphrase", "passcode", "pwd"];
    const TOKENS: [&str; 7] = ["token", "webhook", "secret", "apikey", "privatekey", "accesskey", "credential"];
    let (key, value) = (key.to_lowercase().replace(|c: char| !c.is_alphanumeric(), ""), value.trim().to_lowercase());
    if value.is_empty() || value == "true" || value == "false" {
        return false;
    }
    let named = |names: &[&str]| names.iter().any(|n| key.contains(n));
    value.contains("/webhooks/") || named(&PASSWORDS) || (named(&TOKENS) && value.parse::<f64>().is_err())
}

/// What the profile's code could hold, and what of it to leave out at first. Files holding only
/// defaults are not listed.
pub fn options<G: PackGame>(g: &G, cx: &Cx<G::State>, profile: &str) -> Res<ShareOptions> {
    let own: HashSet<String> = config_files(g, &g.files_dir(cx, profile)?).into_iter().map(|(p, _)| p).collect();
    let snap = snapshot(g, cx, profile, &[], &[], &[])?;
    let refused = |path: String, size: u64, why| CodeFile { path, size, settings: None, leftover: false, unshareable: Some(why), on: false };
    let mut out = ShareOptions { mods: engine::contents(g, cx, profile)?.mods, files: vec![], secrets: vec![] };
    out.files.extend(snap.too_big.into_iter().map(|path| refused(path, MAX_FILE, TOO_LARGE)));
    let mut texts = Vec::new();
    for f in snap.definition.config.into_iter().filter(|f| own.contains(&f.path)) {
        match std::str::from_utf8(&snap.blobs[&f.sha256]) {
            Ok(text) => texts.push((f.path, text.to_string())),
            Err(_) => out.files.push(refused(f.path, f.size, NOT_TEXT)),
        }
    }
    let leftovers = g.leftovers(cx, profile, &texts)?;
    for (path, text) in texts {
        let dialect = g.dialect(&path);
        let Some(text) = shared_text(dialect, &text, &[]) else { continue };
        let entries = dialect.map(|d| ini::entries(d, &text)).unwrap_or_default();
        out.secrets.extend(entries.iter().filter(|((_, key), e)| looks_secret(key, &e.value)).map(|((section, key), _)| SettingRef { path: path.clone(), section: section.clone(), key: key.clone() }));
        let settings = (dialect == Some(Dialect::Cfg) && !entries.is_empty()).then_some(entries.len());
        let leftover = leftovers.contains(&path);
        out.files.push(CodeFile { size: text.len() as u64, settings, leftover, unshareable: None, on: settings.is_some() && !leftover, path });
    }
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    out.secrets.sort_by(|a, b| (&a.path, &a.section, &a.key).cmp(&(&b.path, &b.section, &b.key)));
    Ok(out)
}

/// The profile as a code holds it. What the game keeps in the profile itself, such as Skyrim's
/// plugin order, goes in whatever settings files are chosen.
pub fn share<G: PackGame>(g: &G, cx: &Cx<G::State>, req: &ShareRequest) -> Res<Shared> {
    let own: Vec<String> = config_files(g, &g.files_dir(cx, &req.id)?).into_iter().map(|(p, _)| p).collect();
    let unwanted: Vec<String> = own.iter().filter(|p| !req.files.contains(p)).cloned().collect();
    let mut snap = snapshot(g, cx, &req.id, &req.exclude_mods, &unwanted, &[])?;
    if let Some(path) = snap.too_big.first() {
        return Err(format!("{path} cannot be shared this way. {TOO_LARGE}"));
    }
    let config = std::mem::take(&mut snap.definition.config);
    let name = profiles::load::<AnyProfile>(g.data_dir(cx.st), &req.id)?.header.name;
    let mut out = Shared { name, definition: snap.definition, ..Default::default() };
    for f in config {
        let text = std::str::from_utf8(&snap.blobs[&f.sha256]).map_err(|_| format!("{} cannot be shared this way. {NOT_TEXT}", f.path))?;
        let text = if own.contains(&f.path) {
            let leave_out: Vec<(String, String)> = req.exclude_settings.iter().filter(|s| s.path == f.path).map(|s| (s.section.clone(), s.key.clone())).collect();
            shared_text(g.dialect(&f.path), text, &leave_out)
        } else {
            Some(text.to_string())
        };
        if let Some(text) = text {
            out.add_file(f.path, text);
        }
    }
    Ok(out)
}

/// Refuses a code the game cannot use.
fn check_code<G: PackGame>(g: &G, d: &Definition) -> Res<()> {
    if d.community == g.community() {
        return check_for(g, d);
    }
    let games = crate::games::all();
    let of = games.iter().map(|x| x.def()).find(|x| x.community == Some(d.community.as_str()));
    Err(match of {
        Some(x) => format!("This profile code is for {}, not {}.", x.name, g.title()),
        None => format!("This profile code is for a game this Strata does not know: {}.", d.community),
    })
}

/// A code names Workshop items by number alone, so Steam is asked what they are called. Without
/// an answer they keep their numbers.
fn name_items<S>(cx: &Cx<S>, d: &mut Definition) {
    let mut unnamed: Vec<&mut PackMod> = d.mods.iter_mut().filter(|m| m.kind() == Kind::Workshop && m.name.is_none()).collect();
    if unnamed.is_empty() || cx.app.is_none() {
        return;
    }
    let ids: Vec<String> = unnamed.iter().map(|m| m.id.clone()).collect();
    let titles: HashMap<String, String> = webapi::item_details(&ids).unwrap_or_default().into_iter().filter(|i| i.found && !i.title.is_empty()).map(|i| (i.id, i.title)).collect();
    for m in &mut unnamed {
        m.name = titles.get(&m.id).cloned();
    }
}

/// What importing the code would bring. Nothing is written.
pub fn preview<G: PackGame>(g: &G, cx: &Cx<G::State>, code: &Shared) -> Res<CodePreview> {
    check_code(g, &code.definition)?;
    let mut d = code.definition.clone();
    name_items(cx, &mut d);
    let source = |m: &PackMod| match d.sources.iter().find(|s| s.id == m.source) {
        Some(s) => s.name.clone(),
        None if m.kind() == Kind::Official => g.title().to_string(),
        None => source_name(&m.source).to_string(),
    };
    Ok(CodePreview {
        name: profiles::free_name(g.data_dir(cx.st), if code.name.is_empty() { "Shared profile" } else { &code.name }),
        environment: if d.environment.is_empty() { String::new() } else { g.describe_environment(&d.environment) },
        mods: d.mods.iter().map(|m| CodeMod { name: m.label().to_string(), version: m.version.clone(), enabled: m.enabled, source: source(m) }).collect(),
        files: d.config.iter().map(|f| ShareFile { path: f.path.clone(), size: f.size }).collect(),
        missing_sources: missing_sources(g, cx, &d),
    })
}

/// A new profile with what the code holds. It keeps a copy of that, so a mod that fails or waits
/// for a download can still be installed later, where the code has it.
pub fn import<G: PackGame>(g: &G, cx: &Cx<G::State>, code: &Shared, name: &str, progress: ProgressFn) -> Res<(String, Outcome)> {
    check_code(g, &code.definition)?;
    let data = g.data_dir(cx.st);
    let id = sha256_hex(&serde_json::to_vec(&code.definition).map_err(|e| e.to_string())?);
    let mut definition = code.definition.clone();
    name_items(cx, &mut definition);
    for (sha, bytes) in &code.blobs {
        store_blob(data, sha, bytes)?;
    }
    crate::util::write_json(&code_path(data, &id), &definition)?;
    let origin = Origin::Code { id, name: if code.name.is_empty() { name.trim().to_string() } else { code.name.clone() } };
    follow(g, cx, origin, false, &Remote { revision: REVISION.into(), definition }, name, progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_that_look_secret() {
        for (key, value) in [("Server Password", "1234"), ("BotToken", "abc.def"), ("api_key", "k"), ("Url", "https://discord.com/api/webhooks/1/x"), ("Webhook URL", "https://x.example")] {
            assert!(looks_secret(key, value), "{key} = {value}");
        }
        for (key, value) in [("Server Password", ""), ("Require Password", "true"), ("TokenCost", "5"), ("Compass", "On"), ("Url", "https://x.example")] {
            assert!(!looks_secret(key, value), "{key} = {value}");
        }
    }

    #[test]
    fn a_code_holds_only_what_is_left_of_a_file() {
        let cfg = "## Plugin GUID: a.b\n\n[A]\n\n# Default value: 1\nSpeed = 2\n\n# Default value: \nToken = x\n\n# Default value: 3\nSize = 3\n";
        let token = [("A".to_string(), "Token".to_string())];
        let kept = shared_text(Some(Dialect::Cfg), cfg, &token).unwrap();
        assert_eq!(ini::entries(Dialect::Cfg, &kept).into_iter().map(|((_, k), e)| (k, e.value)).collect::<Vec<_>>(), [("Speed".to_string(), "2".to_string())]);
        assert_eq!(shared_text(Some(Dialect::Cfg), "[A]\n# Default value: 1\nSpeed = 1\n", &[]), None);
        assert_eq!(shared_text(Some(Dialect::Cfg), "[A]\n# Default value: \nToken = x\n", &token), None);
        assert_eq!(shared_text(Some(Dialect::Ini), "[A]\nSpeed=1\n", &[]).as_deref(), Some("[A]\nSpeed=1\n"));
        assert_eq!(shared_text(None, "{}", &token).as_deref(), Some("{}"));
    }
}
