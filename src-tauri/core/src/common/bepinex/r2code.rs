//! Making r2modman and Gale codes: an `.r2z` uploaded to Thunderstore, whose answer is the code.
//! r2modman gets mods and codes only from there, so Hexium is used only for a profile with a mod
//! Thunderstore does not have, as Gale does.

use super::commands::profile_dir;
use super::import::{write_r2z, R2Version, R2x, R2xMod};
use super::modpack::share_mods;
use super::profile::{self, InstalledMod, Profile};
use super::BepState;
use crate::common::mods::NEXUS;
use crate::files::{rel, walk};
use crate::modpack::code::Shared;
use crate::modpack::{ShareMod, ShareRequest};
use crate::sources::index::{self, Index};
use crate::sources::{builtin, SourceConfig, HEXIUM, THUNDERSTORE};
use crate::util::{Ctx, Res};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

/// What uploading a profile would do.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct R2CodePlan {
    /// The site it goes to.
    pub host: String,
    /// How many mods it names, besides the mod loader.
    pub mods: usize,
    pub files: usize,
    /// The chosen mods it cannot name, and why.
    pub left_out: Vec<ShareMod>,
    /// The mods that make it go to Hexium.
    pub only_hexium: Vec<String>,
}

/// A profile as an r2modman or Gale code holds it.
pub struct R2Code {
    r2x: R2x,
    files: Vec<(String, Vec<u8>)>,
    host: SourceConfig,
    left_out: Vec<ShareMod>,
    only_hexium: Vec<String>,
}

/// A site's listing, even with that source turned off: it says what others can get.
fn listing(st: &BepState, site: &str) -> Option<Arc<Index>> {
    let s = builtin(st.def.community()).into_iter().find(|s| s.id == site)?;
    st.index(&s.id).or_else(|| index::load_cached(&st.data_dir, &s).or_else(|| index::refresh(&st.data_dir, &s, false).ok().flatten()).map(Arc::new))
}

fn has(listing: &Index, name: &str, version: &str) -> bool {
    listing.get(name).is_some_and(|p| p.versions.iter().any(|v| &*v.number == version))
}

/// The source to get a code's mod from: the first with that version, else the first with the mod.
pub fn source_of(indexes: &[Arc<Index>], name: &str, version: &str) -> String {
    let found = indexes.iter().find(|i| has(i, name, version)).or_else(|| indexes.iter().find(|i| i.get(name).is_some()));
    found.map_or_else(|| THUNDERSTORE.into(), |i| i.source.id.clone())
}

/// Gale's name for the site; r2modman ignores it.
const GALE_HEXIUM: &str = "Hexium";

fn entry(m: &InstalledMod) -> R2xMod {
    R2xMod { name: m.full_name.clone(), version: R2Version::parse(&m.version), enabled: m.enabled, source: (m.source == HEXIUM).then(|| GALE_HEXIUM.into()) }
}

/// The profile's mod loader, else the newest. A profile copied from Gale lists none, and
/// r2modman installs only what the list names.
fn loader(st: &BepState, p: &Profile, listing: &Index) -> Option<R2xMod> {
    let installed = p.mods.iter().find(|m| st.def.loader.is_loader(&m.full_name) && has(listing, &m.full_name, &m.version));
    let (name, version) = match installed {
        Some(m) => (m.full_name.as_str(), m.version.as_str()),
        None => (st.def.pack, &*listing.get(st.def.pack)?.versions[0].number),
    };
    Some(R2xMod { name: name.into(), version: R2Version::parse(version), enabled: true, source: None })
}

/// Writes the profile as an `.r2z` file, with all its config files. Local and Nexus mods have no
/// place in it. Returns how many packages it names.
pub fn export(st: &BepState, id: &str, to: &Path) -> Res<usize> {
    let p = profile::load(&st.data_dir, id)?;
    let named = p.mods.iter().filter(|m| m.source != "local" && m.source != NEXUS);
    let mut mods: Vec<R2xMod> = named.map(entry).collect();
    if !p.mods.iter().any(|m| st.def.loader.is_loader(&m.full_name)) {
        mods.extend(listing(st, THUNDERSTORE).and_then(|l| loader(st, &p, &l)));
    }
    let r2x = R2x { profile_name: p.header.name, mods };
    let config = profile_dir(st, id)?.join(st.def.loader.config_dir);
    let mut files = Vec::new();
    for f in walk(&config) {
        let body = fs::read(&f).ctx(|| format!("Could not read {}", f.display()))?;
        files.push((format!("{}{}", st.def.loader.config_dir, rel(&config, &f)), body));
    }
    write_r2z(fs::File::create(to).ctx(|| format!("Could not write {}", to.display()))?, &r2x, &files)?;
    Ok(r2x.mods.len())
}

impl R2Code {
    /// `shared` is what a Strata code would hold for the same request: its settings files are the
    /// ones that go in.
    pub fn new(st: &BepState, req: &ShareRequest, shared: Shared) -> Res<R2Code> {
        let p = profile::load(&st.data_dir, &req.id)?;
        let ts = listing(st, THUNDERSTORE).ok_or("Could not read Thunderstore's mod list, which says what a code can name. Try again later.")?;
        let first = loader(st, &p, &ts).ok_or_else(|| format!("Thunderstore does not list {}, so no code can be made.", st.def.loader.name))?;
        let hexium = OnceCell::new();
        let (mut mods, mut left_out, mut only_hexium) = (vec![first], Vec::new(), Vec::new());
        for m in share_mods(st, &req.id)?.into_iter().filter(|m| !st.def.loader.is_loader(&m.key) && !req.exclude_mods.contains(&m.key)) {
            let why = match p.mods.iter().find(|x| x.pack_key() == m.key).filter(|_| m.unshareable.is_none()) {
                None => m.unshareable,
                Some(x) if x.nexus.is_some() => Some("It is from Nexus Mods, which these codes cannot name."),
                Some(x) if has(&ts, &x.full_name, &x.version) => {
                    mods.push(R2xMod { source: None, ..entry(x) });
                    continue;
                }
                Some(x) if hexium.get_or_init(|| listing(st, HEXIUM)).as_ref().is_some_and(|l| has(l, &x.full_name, &x.version)) => {
                    mods.push(R2xMod { source: Some(GALE_HEXIUM.into()), ..entry(x) });
                    only_hexium.push(m.name);
                    continue;
                }
                Some(_) if builtin(st.def.community()).len() > 1 => Some("Neither Thunderstore nor Hexium has this mod in this version."),
                Some(_) => Some("Thunderstore does not have this mod in this version."),
            };
            left_out.push(ShareMod { unshareable: why, ..m });
        }
        let Shared { name, definition, mut blobs } = shared;
        let files = definition.config.into_iter().filter_map(|f| blobs.remove(&f.sha256).map(|b| (f.path, b))).collect();
        let host = hexium.into_inner().flatten().filter(|_| !only_hexium.is_empty()).unwrap_or(ts).source.clone();
        Ok(R2Code { r2x: R2x { profile_name: name, mods }, files, host, left_out, only_hexium })
    }

    pub fn plan(self) -> R2CodePlan {
        R2CodePlan { host: self.host.name, mods: self.r2x.mods.len() - 1, files: self.files.len(), left_out: self.left_out, only_hexium: self.only_hexium }
    }

    /// Uploads it to the host, where anyone with the code can read it and Strata cannot delete it.
    pub fn upload(&self) -> Res<String> {
        #[derive(Deserialize)]
        struct Created {
            key: String,
        }
        let zip = write_r2z(Cursor::new(Vec::new()), &self.r2x, &self.files)?.into_inner();
        let body = format!("#r2modman\n{}", base64::engine::general_purpose::STANDARD.encode(zip));
        let url = format!("{}/api/experimental/legacyprofile/create/", self.host.api_base);
        let host = &self.host.name;
        match crate::net::send("POST", &url, None, "application/octet-stream", body.as_bytes())? {
            (200..=299, answer) => match serde_json::from_slice::<Created>(&answer) {
                Ok(c) if !c.key.is_empty() && c.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => Ok(c.key),
                _ => Err(format!("{host} did not answer with a code.")),
            },
            (413, _) => Err(format!("The profile is too large for {host}. Leave some settings files out.")),
            (429, _) => Err(format!("{host} takes only a few codes a minute. Try again in a minute.")),
            (status, _) => Err(format!("{host} did not take the profile (it answered {status}).")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::import::{fetch_code, read_r2z};
    use super::super::profile::NexusRef;
    use super::*;
    use crate::games::valheim::{game, BEP};
    use crate::modpack::engine::Cx;
    use crate::modpack::{share, SettingRef};
    use crate::sources::index::tests::fixture;
    use crate::sources::SourceConfig;
    use crate::sources::modhost::tests::serve;

    fn listing(mods: &[(&str, &[&str])]) -> String {
        let version = |v: &&str| format!(r#"{{"version_number":"{v}","download_url":"https://h/1.zip","is_active":true}}"#);
        let package = |(n, vs): &(&str, &[&str])| {
            let (owner, name) = n.split_once('-').unwrap();
            format!(r#"{{"name":"{name}","owner":"{owner}","versions":[{}]}}"#, vs.iter().map(version).collect::<Vec<_>>().join(","))
        };
        format!("[{}]", mods.iter().map(package).collect::<Vec<_>>().join(","))
    }

    fn profile_with(name: &str, mods: Vec<InstalledMod>) -> (BepState, String, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("strata-r2code-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let st = BepState::new(&BEP, &root);
        let [ts, hex] = <[SourceConfig; 2]>::try_from(builtin("valheim")).unwrap();
        st.set_index(fixture(ts, &listing(&[(BEP.pack, &["5.4.3", "5.4.2"]), ("O-Both", &["1.0.0"]), ("O-Off", &["1.2.3"]), ("O-Newer", &["2.0.0"])])));
        st.set_index(fixture(hex, &listing(&[("O-Both", &["1.0.0"]), ("O-Hex", &["1.0.0"]), ("O-Newer", &["1.5.0"])])));
        let mut p = profile::create(BEP.loader, &st.data_dir, "Our server").unwrap();
        p.mods = mods;
        profile::save(&st.data_dir, &mut p).unwrap();
        let config = profile_dir(&st, &p.header.id).unwrap().join("BepInEx/config");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("a.cfg"), "[A]\n\n# Default value: 1\nSpeed = 2\n\n# Default value: 1\nSize = 1\n\n# Default value: \nToken = x\n").unwrap();
        fs::write(config.join("b.cfg"), "[B]\n\n# Default value: 1\nSpeed = 2\n").unwrap();
        (st, p.header.id, root)
    }

    fn installed(name: &str, version: &str, source: &str) -> InstalledMod {
        InstalledMod { full_name: name.into(), version: version.into(), source: source.into(), enabled: true, ..Default::default() }
    }

    fn code(st: &BepState, req: &ShareRequest) -> R2Code {
        R2Code::new(st, req, share::share(&game(), &Cx { app: None, st }, req).unwrap()).unwrap()
    }

    fn named(x: &R2x) -> Vec<(&str, String, bool, Option<&str>)> {
        x.mods.iter().map(|m| (m.name.as_str(), m.version.text(), m.enabled, m.source.as_deref())).collect()
    }

    #[test]
    fn a_code_names_what_the_sites_have() {
        let nexus = InstalledMod { nexus: Some(NexusRef { mod_id: 1, file_id: 2 }), ..installed("Nexus_Mod", "1.0.0", NEXUS) };
        let off = InstalledMod { enabled: false, ..installed("O-Off", "1.2.3", THUNDERSTORE) };
        let all = vec![installed("O-Both", "1.0.0", HEXIUM), off, installed("O-Hex", "1.0.0", HEXIUM), installed("O-Newer", "1.0.0", THUNDERSTORE), installed("Me-Build", "1.0.0", "local"), nexus];
        let (st, id, root) = profile_with("names", all);
        let req = ShareRequest { id: id.clone(), files: vec!["BepInEx/config/a.cfg".into()], exclude_settings: vec![SettingRef { path: "BepInEx/config/a.cfg".into(), section: "A".into(), key: "Token".into() }], ..Default::default() };

        let c = code(&st, &req);
        assert_eq!(
            named(&c.r2x),
            [(BEP.pack, "5.4.3".to_string(), true, None), ("O-Both", "1.0.0".into(), true, None), ("O-Off", "1.2.3".into(), false, None), ("O-Hex", "1.0.0".into(), true, Some("Hexium"))],
            "the loader first, though the profile does not list it"
        );
        assert_eq!(c.host.api_base, "https://hexium.gg", "one mod is only there");
        let plan = c.plan();
        assert_eq!((plan.host.as_str(), plan.mods, plan.files, plan.only_hexium.len()), ("Hexium", 3, 1, 1));
        let mut why: Vec<(&str, &str)> = plan.left_out.iter().map(|m| (m.key.as_str(), m.unshareable.unwrap())).collect();
        why.sort();
        assert_eq!(why.iter().map(|w| w.0).collect::<Vec<_>>(), ["me-build", "nexus:1", "o-newer"]);
        assert!(why[1].1.contains("Nexus") && why[2].1.contains("Neither"));

        let c = code(&st, &ShareRequest { id: id.clone(), exclude_mods: vec!["o-hex".into()], ..Default::default() });
        assert_eq!((c.host.api_base.as_str(), c.only_hexium.len()), ("https://thunderstore.io", 0), "a mod on both sites, installed from Hexium, does not need Hexium");

        let indexes = st.indexes();
        let from = |name, version| source_of(&indexes, name, version);
        assert_eq!([from("O-Both", "1.0.0"), from("O-Both", "3.0.0"), from("O-Newer", "1.5.0"), from("O-Hex", "1.0.0"), from("O-None", "1.0.0")], [THUNDERSTORE, THUNDERSTORE, HEXIUM, HEXIUM, THUNDERSTORE]);

        let mut c = code(&st, &ShareRequest { exclude_mods: vec![BEP.pack.to_lowercase()], ..req });
        assert_eq!(c.r2x.mods[0].name, BEP.pack, "a code without the loader would not start");

        // The site gets the text both apps send, and reading it back gives the same profile.
        let (server, requests) = serve(vec![("200 OK", r#"{"key":"0195c3a4-1234-7abc-8def-0123456789ab"}"#.into()), ("413 Payload Too Large", String::new()), ("429 Too Many Requests", "{}".into()), ("200 OK", r#"{"key":"../x"}"#.into())]);
        c.host.api_base = server;
        assert_eq!(c.upload().unwrap(), "0195c3a4-1234-7abc-8def-0123456789ab");
        let refused: Vec<String> = (0..3).map(|_| c.upload().unwrap_err()).collect();
        assert!(refused[0].contains("too large") && refused[1].contains("a minute") && refused[2].contains("did not answer with a code"), "{refused:?}");
        let sent = requests.join().unwrap();
        assert!(sent[0].0.starts_with("POST /api/experimental/legacyprofile/create/ HTTP/1.1") && sent[0].0.to_lowercase().contains("content-type: application/octet-stream"), "{}", sent[0].0);
        assert_eq!(sent[0].1, sent[1].1, "the same profile makes the same upload, which the site answers with the same code");

        let (server, _) = serve(vec![("200 OK", String::from_utf8(sent[0].1.clone()).unwrap())]);
        let back = read_r2z(&fetch_code("0195c3a4", &[server]).unwrap()).unwrap();
        assert_eq!((back.r2x.profile_name.as_str(), named(&back.r2x)), ("Our server", named(&c.r2x)));
        let text = |f: &(String, Vec<u8>)| (f.0.clone(), String::from_utf8(f.1.clone()).unwrap());
        let files: Vec<_> = back.files.iter().map(text).collect();
        assert_eq!(files.len(), 1);
        assert!(files[0].0 == "BepInEx/config/a.cfg" && files[0].1.contains("Speed") && !files[0].1.contains("Token") && !files[0].1.contains("Size"), "{files:?}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_export_has_the_loader_and_every_file() {
        let (st, id, root) = profile_with("export", vec![installed("O-Both", "1.0.0", THUNDERSTORE), installed("Me-Build", "1.0.0", "local")]);
        let out = root.join("out.r2z");
        assert_eq!(export(&st, &id, &out).unwrap(), 2);
        let back = read_r2z(&fs::read(&out).unwrap()).unwrap();
        assert_eq!(named(&back.r2x).iter().map(|m| (m.0, m.1.as_str())).collect::<Vec<_>>(), [("O-Both", "1.0.0"), (BEP.pack, "5.4.3")]);
        assert_eq!(back.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["BepInEx/config/a.cfg", "BepInEx/config/b.cfg"]);

        let mut p = profile::load(&st.data_dir, &id).unwrap();
        p.mods.push(installed(BEP.pack, "5.4.2", THUNDERSTORE));
        profile::save(&st.data_dir, &mut p).unwrap();
        export(&st, &id, &out).unwrap();
        assert_eq!(read_r2z(&fs::read(&out).unwrap()).unwrap().r2x.mods[1].version.text(), "5.4.2", "the installed loader");
        fs::remove_dir_all(&root).unwrap();
    }
}
