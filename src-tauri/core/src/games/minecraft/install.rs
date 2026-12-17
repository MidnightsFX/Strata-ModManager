//! Installing from Modrinth and CurseForge: the version that fits the profile's Minecraft
//! version and loader, the mods it needs, and putting the files in the profile folder.

use super::game::Setup;
use super::scan::{path_of, Installed, Slot};
use crate::common::mods::{ModRef, ProgressFn};
use crate::sources::curseforge::{self, CURSEFORGE};
use crate::sources::modrinth::{self, MODRINTH};
use crate::sources::pending::Pending;
use crate::sources::resolve::{Plan, PlanItem, Reason, Request};
use crate::sources::{Acquire, Fitting};
use crate::util::{now, Ctx, Res};
use sha2::{Digest, Sha512};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// What a profile installs for.
pub struct Target<'a> {
    pub setup: &'a Setup,
    /// The sources turned on.
    pub on: Vec<&'static str>,
    pub curseforge_key: Option<String>,
    /// The mod ids the profile's jars have or provide, on or off.
    pub provided: HashSet<String>,
}

impl Target<'_> {
    fn check(&self, source: &str) -> Res<()> {
        if self.on.contains(&source) {
            Ok(())
        } else {
            Err(format!("{source} is turned off for Minecraft in Settings → Mod sources."))
        }
    }

    fn for_what(&self) -> String {
        format!("Minecraft {} with {}", self.setup.version, self.setup.loader.name())
    }
}

/// A file a plan installs, as Strata will record it.
#[derive(Debug, Clone)]
pub struct Planned {
    pub record: Installed,
    /// `sha512:<hex>` or `murmur2:<number>`, to check the download against.
    pub hash: Option<String>,
}

enum Offer {
    File { planned: Planned, url: String, size: u64, needs: Vec<Request> },
    /// Only the user can download it, on the source's site.
    Pending { planned: Planned, pending: Pending, needs: Vec<Request> },
    /// It has no version for the profile.
    Nothing(String),
    /// A mod the user put in the profile by hand already is it.
    Present,
}

/// A name for a file from a source, refused if it could reach outside its folder.
fn file_name(name: &str) -> Res<&str> {
    let ok = !name.is_empty() && Path::new(name).file_name().is_some_and(|n| n == name) && !name.contains(['/', '\\', ':']);
    if ok {
        Ok(name)
    } else {
        Err(format!("The file name {name:?} is not one Strata will write."))
    }
}

const NO_LOADER: &str = "This profile runs no mod loader. Choose one under Profiles → Version and loader first.";

/// What installing without a version picks: the newest release, else the newest.
fn pick<T>(list: &[T], release: impl Fn(&T) -> bool) -> Option<&T> {
    list.iter().find(|x| release(x)).or_else(|| list.first())
}

fn modrinth_fits(t: &Target, p: &modrinth::Project, slot: Slot) -> Res<Vec<modrinth::Version>> {
    let loaders = if slot == Slot::Mods { t.setup.loader.modrinth() } else { &[] };
    if slot == Slot::Mods && loaders.is_empty() {
        return Err(NO_LOADER.into());
    }
    modrinth::versions(&p.id, loaders, &[&t.setup.version])
}

/// One list per loader whose mods the profile loads, its own loader first.
fn curseforge_fits(t: &Target, key: &str, id: u64, slot: Slot) -> Res<Vec<Vec<curseforge::File>>> {
    let types: Vec<Option<u8>> = if slot == Slot::Mods { t.setup.loader.curseforge().iter().map(|l| Some(*l)).collect() } else { vec![None] };
    if types.is_empty() {
        return Err(NO_LOADER.into());
    }
    types.into_iter().map(|ty| curseforge::files_for(key, id, &t.setup.version, ty)).collect()
}

/// The update for the installed version among versions that fit, newest first: the newest one
/// published after it, leaving out betas and alphas unless the installed version is one.
fn update_among<'a, T>(list: &'a [T], installed: Option<&str>, id: impl Fn(&T) -> String, date: impl Fn(&T) -> i64, release: impl Fn(&T) -> bool) -> Option<&'a T> {
    let current = installed.and_then(|i| list.iter().find(|x| id(x) == i));
    let since = current.map_or(i64::MIN, &date);
    let releases_only = current.is_none_or(&release);
    list.iter().find(|x| date(x) > since && (!releases_only || release(x)))
}

/// The pick among the files of the first loader that has any.
fn curseforge_pick(fits: &[Vec<curseforge::File>]) -> Option<&curseforge::File> {
    pick(fits.iter().find(|l| !l.is_empty())?, |f| f.release_type == 1)
}

fn modrinth_offer(t: &Target, req: &Request, reason: Reason) -> Res<Offer> {
    let p = modrinth::project(&req.full_name)?.ok_or_else(|| format!("Modrinth has no project {}.", req.full_name))?;
    let slot = Slot::of_type(&p.project_type).ok_or_else(|| format!("{} is a {}, which Strata does not install.", p.title, p.project_type))?;
    if reason == Reason::Dependency && slot == Slot::Mods && t.provided.contains(&p.slug) {
        return Ok(Offer::Present);
    }
    let v = match &req.version {
        Some(id) => modrinth::version(id)?,
        None => match pick(&modrinth_fits(t, &p, slot)?, |v| v.version_type == "release") {
            Some(v) => v.clone(),
            None => return Ok(Offer::Nothing(p.title)),
        },
    };
    let f = v.file().ok_or_else(|| format!("{} {} has no file.", p.title, v.version_number))?;
    let mut needs = Vec::new();
    for d in v.dependencies.iter().filter(|d| d.dependency_type == "required") {
        let project = match (&d.project_id, &d.version_id) {
            (Some(p), _) => p.clone(),
            (None, Some(v)) => modrinth::version(v)?.project_id,
            (None, None) => continue,
        };
        needs.push(Request { source: MODRINTH.into(), full_name: project, version: None });
    }
    let record = Installed {
        file: format!("{}/{}", slot.dir(), file_name(&f.filename)?),
        fetch: ModRef::new(MODRINTH, &p.id, Some(v.id.clone())),
        name: p.title,
        version: v.version_number.clone(),
        game_versions: v.game_versions.clone(),
        installed_at: 0,
        page: None,
    };
    let planned = Planned { record, hash: f.hashes.get("sha512").map(|h| format!("sha512:{h}")) };
    Ok(Offer::File { planned, url: f.url.clone(), size: f.size, needs })
}

fn curseforge_offer(t: &Target, req: &Request) -> Res<Offer> {
    let key = t.curseforge_key.as_deref().ok_or("Add your CurseForge API key in Settings first.")?;
    let bad = || format!("Not a CurseForge project or file: {} {}", req.full_name, req.version.as_deref().unwrap_or_default());
    let id: u64 = req.full_name.parse().map_err(|_| bad())?;
    let m = curseforge::project(key, id)?.ok_or_else(|| format!("CurseForge has no project {id}."))?;
    let slot = m.class_id.and_then(Slot::of_class).ok_or_else(|| format!("{} is content Strata does not install.", m.name))?;
    let f = match &req.version {
        Some(file) => curseforge::file(key, id, file.parse().map_err(|_| bad())?)?,
        None => match curseforge_pick(&curseforge_fits(t, key, id, slot)?) {
            Some(f) => f.clone(),
            None => return Ok(Offer::Nothing(m.name)),
        },
    };
    let needs = f.needs().map(|d| Request { source: CURSEFORGE.into(), full_name: d.to_string(), version: None }).collect();
    let record = Installed {
        file: format!("{}/{}", slot.dir(), file_name(&f.file_name)?),
        fetch: curseforge::mod_ref(m.id, Some(f.id)),
        name: m.name.clone(),
        version: f.display_name.clone(),
        game_versions: f.game_versions.iter().filter(|v| v.starts_with(|c: char| c.is_ascii_digit())).cloned().collect(),
        installed_at: 0,
        page: m.links.website_url.clone(),
    };
    let planned = Planned { record, hash: Some(format!("murmur2:{}", f.file_fingerprint)) };
    match curseforge::acquire_file(key, &m, &f)? {
        Acquire::Download { url } => Ok(Offer::File { planned, url, size: f.file_length, needs }),
        Acquire::Pending(pending) => Ok(Offer::Pending { planned, pending, needs }),
        Acquire::Steam { .. } => Err(bad()),
    }
}

/// The project's versions that fit the profile, newest first, and the one installing it without a
/// version would pick.
pub fn fitting(t: &Target, source: &str, id: &str) -> Res<Fitting> {
    t.check(source)?;
    match source {
        MODRINTH => {
            let p = modrinth::project(id)?.ok_or_else(|| format!("Modrinth has no project {id}."))?;
            let slot = Slot::of_type(&p.project_type).ok_or_else(|| format!("{} is a {}, which Strata does not install.", p.title, p.project_type))?;
            let list = modrinth_fits(t, &p, slot)?;
            let picked = pick(&list, |v| v.version_type == "release").map(|v| v.id.clone());
            Ok(Fitting { versions: modrinth::source_versions(&list)?, picked })
        }
        CURSEFORGE => {
            let key = t.curseforge_key.as_deref().ok_or("Add your CurseForge API key in Settings first.")?;
            let id: u64 = id.parse().map_err(|_| format!("Not a CurseForge project: {id}"))?;
            let m = curseforge::project(key, id)?.ok_or_else(|| format!("CurseForge has no project {id}."))?;
            let slot = m.class_id.and_then(Slot::of_class).ok_or_else(|| format!("{} is content Strata does not install.", m.name))?;
            let fits = curseforge_fits(t, key, id, slot)?;
            let picked = curseforge_pick(&fits).map(|f| f.id.to_string());
            let mut all: Vec<curseforge::File> = fits.into_iter().flatten().collect();
            all.sort_by_key(|f| std::cmp::Reverse((f.date(), f.id)));
            all.dedup_by_key(|f| f.id);
            Ok(Fitting { versions: curseforge::source_versions(key, &all)?, picked })
        }
        other => Err(format!("Minecraft mods do not come from {other}.")),
    }
}

fn offer(t: &Target, req: &Request, reason: Reason) -> Res<Offer> {
    t.check(&req.source)?;
    match req.source.as_str() {
        MODRINTH => modrinth_offer(t, req, reason),
        CURSEFORGE => curseforge_offer(t, req),
        other => Err(format!("Minecraft mods do not come from {other}.")),
    }
}

/// The files a plan installs, by download address or, for a pending one, by `pending_key`.
pub type Files = Vec<(String, Planned)>;

/// What installing `requests` brings along, and the files it would install.
pub fn plan(t: &Target, records: &[Installed], requests: &[Request]) -> Res<(Plan, Files)> {
    plan_with(t, records, requests, None)
}

/// Requests that cannot be installed, with why.
pub type Failed = Vec<(Request, String)>;

/// Like [`plan`], but a request that cannot be installed goes into [`Failed`] instead of
/// failing the plan.
pub fn plan_each(t: &Target, records: &[Installed], requests: &[Request]) -> Res<(Plan, Files, Failed)> {
    let mut failed = Vec::new();
    let (plan, files) = plan_with(t, records, requests, Some(&mut failed))?;
    Ok((plan, files, failed))
}

fn plan_with(t: &Target, records: &[Installed], requests: &[Request], mut failed: Option<&mut Failed>) -> Res<(Plan, Files)> {
    let mut out = Plan::default();
    let mut files = Vec::new();
    let mut queue: VecDeque<(Request, Reason)> = requests.iter().map(|r| (r.clone(), Reason::Requested)).collect();
    let mut seen = HashSet::new();
    let have = |r: &ModRef| records.iter().find(|x| x.fetch.source == r.source && x.fetch.id == r.id);
    while let Some((req, reason)) = queue.pop_front() {
        if !seen.insert((req.source.clone(), req.full_name.clone())) || (reason == Reason::Dependency && have(&ModRef::new(&req.source, &req.full_name, None)).is_some()) {
            continue;
        }
        let o = match offer(t, &req, reason) {
            Ok(o) => o,
            Err(e) if reason == Reason::Requested => match failed.as_deref_mut() {
                Some(f) => {
                    f.push((req, e));
                    continue;
                }
                None => return Err(e),
            },
            Err(e) => {
                out.missing.push(format!("{} ({e})", req.full_name));
                continue;
            }
        };
        let (planned, needs, pending, url, size) = match o {
            Offer::Present => continue,
            Offer::Nothing(name) if reason == Reason::Requested && (failed.is_some() || requests.len() == 1) => {
                let e = format!("{name} has no version for {}.", t.for_what());
                match failed.as_deref_mut() {
                    Some(f) => {
                        f.push((req, e));
                        continue;
                    }
                    None => return Err(e),
                }
            }
            Offer::Nothing(name) => {
                out.missing.push(format!("{name} for {}", t.for_what()));
                continue;
            }
            Offer::File { planned, url, size, needs } => (planned, needs, None, Some(url), size),
            Offer::Pending { planned, pending, needs } => (planned, needs, Some(pending), None, 0),
        };
        let fetch = &planned.record.fetch;
        seen.insert((fetch.source.clone(), fetch.id.clone()));
        let old = have(fetch);
        if old.is_some_and(|o| o.fetch.version == fetch.version) || (reason == Reason::Dependency && old.is_some()) {
            continue;
        }
        queue.extend(needs.into_iter().map(|n| (n, Reason::Dependency)));
        match (pending, url) {
            (Some(p), _) => {
                files.push((pending_key(fetch), planned));
                out.pending.push(p);
            }
            (None, Some(url)) => {
                out.items.push(PlanItem {
                    full_name: fetch.id.clone(),
                    name: Some(planned.record.name.clone()),
                    version: planned.record.version.clone(),
                    source: fetch.source.clone(),
                    url: url.clone(),
                    size,
                    reason,
                    replaces: old.map(|o| o.version.clone()),
                });
                files.push((url, planned));
            }
            (None, None) => {}
        }
    }
    Ok((out, files))
}

/// How a plan keeps a file only the user can download.
pub fn pending_key(r: &ModRef) -> String {
    format!("pending:{}:{}:{}", r.source, r.id, r.version.as_deref().unwrap_or_default())
}

/// The planned file for a download the user made on the source's site.
pub fn planned_for(t: &Target, fetch: &ModRef) -> Res<Planned> {
    let req = Request { source: fetch.source.clone(), full_name: fetch.id.clone(), version: fetch.version.clone() };
    match offer(t, &req, Reason::Requested)? {
        Offer::File { planned, .. } | Offer::Pending { planned, .. } => Ok(planned),
        Offer::Nothing(name) => Err(format!("{name} has no such file.")),
        Offer::Present => Err("It is installed already.".into()),
    }
}

fn slot_of(r: &Installed) -> Option<Slot> {
    let dir = r.file.split('/').next()?;
    Slot::ALL.into_iter().find(|s| s.dir() == dir)
}

/// Newer versions of the installed files `which`, for the profile: the file, a request for the
/// newer version, and that version's name.
pub fn updates(t: &Target, dir: &Path, which: &[&Installed]) -> Res<Vec<(String, Request, String)>> {
    let mut out = Vec::new();
    if t.check(MODRINTH).is_ok() {
        for slot in Slot::ALL {
            let mine: Vec<(&Installed, String)> = which
                .iter()
                .filter(|r| r.fetch.source == MODRINTH && slot_of(r) == Some(slot))
                .filter_map(|r| {
                    let path = [true, false].into_iter().map(|on| path_of(dir, &r.file, on)).find(|p| p.is_file())?;
                    Some((*r, sha512_hex(&path).ok()?))
                })
                .collect();
            if mine.is_empty() {
                continue;
            }
            let loaders = if slot == Slot::Mods { t.setup.loader.modrinth() } else { &[] };
            let hashes: Vec<String> = mine.iter().map(|(_, h)| h.clone()).collect();
            let newest = modrinth::latest_by_hashes(&hashes, loaders, &[&t.setup.version])?;
            for (r, h) in mine {
                let Some(latest) = newest.get(&h).filter(|v| Some(&v.id) != r.fetch.version.as_ref()) else { continue };
                let v = if latest.version_type == "release" {
                    latest.clone()
                } else {
                    let list = modrinth::versions(&r.fetch.id, loaders, &[&t.setup.version])?;
                    match update_among(&list, r.fetch.version.as_deref(), |v| v.id.clone(), modrinth::Version::date, |v| v.version_type == "release") {
                        Some(v) => v.clone(),
                        None => continue,
                    }
                };
                out.push((r.file.clone(), Request { source: MODRINTH.into(), full_name: r.fetch.id.clone(), version: Some(v.id.clone()) }, v.version_number.clone()));
            }
        }
    }
    if let (Ok(()), Some(key)) = (t.check(CURSEFORGE), t.curseforge_key.as_deref()) {
        for r in which.iter().filter(|r| r.fetch.source == CURSEFORGE) {
            let (Ok(id), Some(slot)) = (r.fetch.id.parse::<u64>(), slot_of(r)) else { continue };
            let installed = r.fetch.version.as_deref();
            let fits = curseforge_fits(t, key, id, slot)?;
            let list = fits.iter().find(|l| l.iter().any(|f| Some(f.id.to_string().as_str()) == installed)).or_else(|| fits.iter().find(|l| !l.is_empty()));
            let Some(f) = list.and_then(|l| update_among(l, installed, |f| f.id.to_string(), curseforge::File::date, |f| f.release_type == 1)) else { continue };
            out.push((r.file.clone(), Request { source: CURSEFORGE.into(), full_name: r.fetch.id.clone(), version: Some(f.id.to_string()) }, f.display_name.clone()));
        }
    }
    Ok(out)
}

pub fn sha512_hex(path: &Path) -> Res<String> {
    let mut f = fs::File::open(path).ctx(|| format!("Could not read {}", path.display()))?;
    let mut h = Sha512::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).ctx(|| format!("Could not read {}", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn check_hash(path: &Path, hash: Option<&str>) -> Res<()> {
    let ok = match hash {
        Some(h) if h.starts_with("sha512:") => sha512_hex(path)?.eq_ignore_ascii_case(&h[7..]),
        Some(h) if h.starts_with("murmur2:") => curseforge::fingerprint(&fs::read(path).ctx(|| format!("Could not read {}", path.display()))?).to_string() == h[8..],
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{} is not the file its source describes: its hash does not match.", path.file_name().unwrap_or_default().to_string_lossy()))
    }
}

/// A download beside its final place in the profile folder, removed unless it is put in place.
pub struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Downloads a planned file into the profile folder `dir`, to put in place later.
pub fn download(dir: &Path, p: &Planned, url: &str, progress: ProgressFn) -> Res<Part> {
    let part = Part(PathBuf::from(format!("{}.part", dir.join(&p.record.file).display())));
    let name = &p.record.name;
    crate::net::download(url, &part.0, |done, total| progress(name, "download", done, total))?;
    Ok(part)
}

/// Puts a download in place as the planned file and records it.
pub fn install_part(dir: &Path, records: &mut Vec<Installed>, p: &Planned, part: Part, progress: ProgressFn) -> Res<()> {
    progress(&p.record.name, "install", 0, None);
    place(dir, records, p, &part.0, true)
}

/// Downloads a planned file into the profile folder `dir` and records it.
pub fn install(dir: &Path, records: &mut Vec<Installed>, p: &Planned, url: &str, progress: ProgressFn) -> Res<()> {
    let part = download(dir, p, url, progress)?;
    install_part(dir, records, p, part, progress)
}

/// Copies a file the user downloaded into the profile folder `dir` as the planned file.
pub fn install_downloaded(dir: &Path, records: &mut Vec<Installed>, p: &Planned, from: &Path) -> Res<()> {
    place(dir, records, p, from, false)
}

/// Puts `from` in place as the planned file, replacing the older version of the same project and
/// keeping it on or off. `owned`: `from` is Strata's own download, moved rather than copied.
fn place(dir: &Path, records: &mut Vec<Installed>, p: &Planned, from: &Path, owned: bool) -> Res<()> {
    if let Err(e) = check_hash(from, p.hash.as_deref()) {
        if owned {
            let _ = fs::remove_file(from);
        }
        return Err(e);
    }
    let mut enabled = true;
    if let Some(i) = records.iter().position(|r| r.fetch.source == p.record.fetch.source && r.fetch.id == p.record.fetch.id) {
        let old = records.remove(i);
        enabled = !path_of(dir, &old.file, false).exists();
        for on in [true, false] {
            let path = path_of(dir, &old.file, on);
            if path.is_file() {
                fs::remove_file(&path).ctx(|| format!("Could not remove {}", path.display()))?;
            }
        }
    }
    for on in [true, false] {
        let path = path_of(dir, &p.record.file, on);
        if path.is_file() {
            fs::remove_file(&path).ctx(|| format!("Could not replace {}", path.display()))?;
        }
    }
    let dest = path_of(dir, &p.record.file, enabled);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).ctx(|| format!("Could not create {}", parent.display()))?;
    }
    if owned {
        fs::rename(from, &dest).ctx(|| format!("Could not move the download to {}", dest.display()))?;
    } else {
        fs::copy(from, &dest).ctx(|| format!("Could not copy {} to {}", from.display(), dest.display()))?;
    }
    records.retain(|r| r.file != p.record.file);
    records.push(Installed { installed_at: now(), ..p.record.clone() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_keep_to_releases_unless_a_beta_is_installed() {
        // Newest first: (id, date, release).
        let list = [("b2", 4, false), ("r2", 3, true), ("b1", 2, false), ("r1", 1, true)];
        let update = |installed: Option<&str>| update_among(&list, installed, |x| x.0.to_string(), |x| x.1, |x| x.2).map(|x| x.0);
        assert_eq!(update(Some("r1")), Some("r2"));
        assert_eq!(update(Some("b1")), Some("b2"));
        assert_eq!(update(Some("r2")), None);
        assert_eq!(update(Some("b2")), None);
        assert_eq!(update(Some("gone")), Some("r2"));
    }

    #[test]
    fn file_names_stay_in_their_folder() {
        assert!(file_name("sodium-fabric-0.6.13+mc1.21.4.jar").is_ok());
        for bad in ["", "..", "../x.jar", "a/b.jar", "a\\b.jar", "C:x.jar"] {
            assert!(file_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_new_version_replaces_the_old_and_stays_off() {
        let dir = std::env::temp_dir().join(format!("strata-mc-place-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("mods/old.jar.disabled"), b"old").unwrap();
        let mut records = vec![Installed { file: "mods/old.jar".into(), fetch: ModRef::new(MODRINTH, "P", Some("V1".into())), ..Default::default() }];
        let new = dir.join("download.part");
        fs::write(&new, b"new").unwrap();
        let p = Planned { record: Installed { file: "mods/new.jar".into(), fetch: ModRef::new(MODRINTH, "P", Some("V2".into())), ..Default::default() }, hash: Some(format!("sha512:{}", sha512_hex(&new).unwrap())) };
        place(&dir, &mut records, &p, &new, true).unwrap();
        assert!(!dir.join("mods/old.jar.disabled").exists() && !new.exists());
        assert_eq!(fs::read(dir.join("mods/new.jar.disabled")).unwrap(), b"new");
        assert_eq!((records.len(), records[0].fetch.version.as_deref()), (1, Some("V2")));

        fs::write(&new, b"broken").unwrap();
        let wrong = Planned { hash: Some("sha512:00".into()), ..p };
        assert!(place(&dir, &mut records, &wrong, &new, true).unwrap_err().contains("hash does not match"));
        assert!(!new.exists() && dir.join("mods/new.jar.disabled").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
