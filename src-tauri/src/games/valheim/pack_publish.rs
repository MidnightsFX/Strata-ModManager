//! Publishing a profile as a modpack on a Strata Mod Host server, and keeping the modpack in step with
//! the profile.

use super::commands::{profile_dir, st, view, ProfileView};
use super::modpack::{self, Definition, Edits, Origin, PackLink, SettingRef, Snapshot, CONFIG_DIR};
use super::profile::{self, VProfile};
use super::{process, ValheimState, COMMUNITY};
use crate::sources::modhost::{self, Account, PackRef, Pushed};
use crate::sources::SourceConfig;
use crate::util::{blocking, Res};
use serde::{Deserialize, Serialize};
use std::fs;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn valheim_modhost_accounts(app: AppHandle) -> Res<Vec<Account>> {
    blocking(move || Ok(modhost::accounts(&st(&app).data_dir))).await
}

/// Opens the Strata Mod Host server's approval page in the browser; returns the sign-in's `state`.
#[tauri::command]
pub async fn valheim_modhost_sign_in(app: AppHandle, server: String) -> Res<String> {
    let device = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "this computer".into());
    let (url, state) = modhost::start_sign_in(&server, &device)?;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())?;
    Ok(state)
}

/// Finishes a sign-in with the `strata://auth` link the page opened, or the code it showed.
#[tauri::command]
pub async fn valheim_modhost_finish_sign_in(app: AppHandle, state: Option<String>, code: String) -> Res<Account> {
    blocking(move || {
        let (code, state) = if code.trim().to_ascii_lowercase().starts_with("strata://") {
            modhost::parse_auth_link(&code)?
        } else {
            (code, state.ok_or("Start signing in first.")?)
        };
        modhost::finish_sign_in(&st(&app).data_dir, &state, &code)
    })
    .await
}

#[tauri::command]
pub async fn valheim_modhost_set_token(app: AppHandle, server: String, token: String) -> Res<Account> {
    blocking(move || modhost::set_token(&st(&app).data_dir, &server, &token)).await
}

#[tauri::command]
pub async fn valheim_modhost_sign_out(app: AppHandle, server: String) -> Res<()> {
    blocking(move || modhost::sign_out(&st(&app).data_dir, &server)).await
}

fn custom_sources(st: &ValheimState) -> Vec<SourceConfig> {
    st.all_sources().into_iter().map(|(s, _)| s).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareMod {
    key: String,
    name: String,
    version: String,
    /// Why it cannot be in a modpack.
    unshareable: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFile {
    path: String,
    size: u64,
}

/// What a profile could put in a modpack, for choosing what to leave out.
#[derive(Serialize)]
pub struct Contents {
    mods: Vec<ShareMod>,
    files: Vec<ShareFile>,
}

#[tauri::command]
pub async fn valheim_pack_contents(app: AppHandle, id: String) -> Res<Contents> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let sources = custom_sources(&st);
        let mut mods: Vec<ShareMod> = p
            .mods
            .iter()
            .map(|m| ShareMod { key: modpack::local_key(m), name: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()), version: m.version.clone(), unshareable: modpack::unshareable(m, &sources) })
            .collect();
        mods.sort_by_key(|m| m.name.to_lowercase());
        let dir = profile_dir(&st, &id)?;
        let mut files: Vec<ShareFile> = crate::files::walk(&dir.join(CONFIG_DIR))
            .into_iter()
            .filter_map(|f| {
                let path = crate::files::rel(&dir, &f);
                modpack::is_config_path(&path).then(|| ShareFile { size: fs::metadata(&f).map_or(0, |m| m.len()), path })
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Contents { mods, files })
    })
    .await
}

fn author_link(p: &VProfile) -> Res<(&PackLink, &PackRef)> {
    match p.modpack.as_ref() {
        Some(l @ PackLink { author: true, origin: Origin::Modhost(r), .. }) => Ok((l, r)),
        _ => Err("This profile does not publish a modpack.".into()),
    }
}

/// The profile as it would be published now, and how that differs from the last revision.
fn author_plan(st: &ValheimState, p: &VProfile, link: &PackLink) -> Res<(Snapshot, Definition, Edits)> {
    let dir = profile_dir(st, &p.id)?;
    let snap = modpack::snapshot(&dir, COMMUNITY, &p.mods, &custom_sources(st), &link.exclude_mods, &link.exclude_files, &link.exclude_settings)?;
    let (d, edits) = modpack::to_publish(&link.base, &snap, |sha| modpack::read_blob(&st.data_dir, sha));
    Ok((snap, d, edits))
}

fn signed_in(st: &ValheimState, server: &str) -> Res<String> {
    modhost::token(&st.data_dir, server).ok_or_else(|| format!("Sign in to {server} first."))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorStatus {
    origin: Origin,
    applied: String,
    auto: bool,
    exclude_mods: Vec<String>,
    exclude_files: Vec<String>,
    exclude_settings: Vec<SettingRef>,
    /// What publishing now would change.
    edits: Edits,
    /// Settings files that would be shared for the first time: they can hold passwords, so they
    /// are never published without asking.
    new_files: Vec<String>,
    changelog: String,
    in_use: bool,
    signed_in: bool,
    unshareable: Vec<String>,
    too_big: Vec<String>,
}

/// For the profile a modpack is published from: what is not published yet (None for others).
#[tauri::command]
pub async fn valheim_pack_author_status(app: AppHandle, id: String) -> Res<Option<AuthorStatus>> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let Ok((link, r)) = author_link(&p) else { return Ok(None) };
        let (snap, _, edits) = author_plan(&st, &p, link)?;
        Ok(Some(AuthorStatus {
            origin: link.origin.clone(),
            applied: link.applied.clone(),
            auto: link.auto,
            exclude_mods: link.exclude_mods.clone(),
            exclude_files: link.exclude_files.clone(),
            exclude_settings: link.exclude_settings.clone(),
            new_files: edits.new_files(),
            changelog: modpack::changelog(&edits),
            edits,
            in_use: profile_dir(&st, &id).is_ok_and(|d| process::profile_in_use(&d)),
            signed_in: modhost::token(&st.data_dir, &r.server).is_some(),
            unshareable: snap.unshareable,
            too_big: snap.too_big,
        }))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum PushOutcome {
    #[serde(rename_all = "camelCase")]
    Published { revision: i64, page_url: String, view: Box<ProfileView> },
    /// The modpack has a newer revision than this profile published (or, for a new modpack,
    /// the name is taken).
    Taken { latest: i64 },
    Unchanged,
}

/// Pushes `d` with its (changelog, description); with `overwrite`, a newer revision on the server is replaced.
fn push(st: &ValheimState, r: &PackRef, base: Option<i64>, d: &Definition, snap: &Snapshot, (changelog, description): (&str, Option<&str>), overwrite: bool) -> Res<Pushed> {
    let token = signed_in(st, &r.server)?;
    let blob = |sha: &str| snap.blobs.get(sha).cloned().or_else(|| fs::read(modpack::blob_path(&st.data_dir, sha)).ok());
    match modhost::push(r, &token, base, d, changelog, description, blob)? {
        Pushed::Taken { latest } if overwrite => modhost::push(r, &token, Some(latest), d, changelog, description, blob),
        pushed => Ok(pushed),
    }
}

/// Records a stored revision as the profile's new base.
fn published(st: &ValheimState, id: &str, d: Definition, snap: &Snapshot, revision: i64, page_url: String, link: impl FnOnce(Definition) -> PackLink) -> Res<PushOutcome> {
    for c in &d.config {
        if let Some(bytes) = snap.blobs.get(&c.sha256) {
            modpack::store_blob(&st.data_dir, &c.sha256, bytes)?;
        }
    }
    let _ops = st.lock_ops();
    let mut p = profile::load(&st.data_dir, id)?;
    p.modpack = Some(link(d));
    profile::save(&st.data_dir, &mut p)?;
    Ok(PushOutcome::Published { revision, page_url, view: Box::new(view(st, p)?) })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    id: String,
    server: String,
    owner: String,
    name: String,
    description: String,
    auto: bool,
    exclude_mods: Vec<String>,
    exclude_files: Vec<String>,
    /// Replace a modpack of that name that exists already.
    overwrite: bool,
}

/// Publishes the profile as a new modpack; the profile is then the one it is published from.
#[tauri::command]
pub async fn valheim_pack_publish(app: AppHandle, request: PublishRequest) -> Res<PushOutcome> {
    blocking(move || {
        let st = st(&app);
        let q = request;
        let p = profile::load(&st.data_dir, &q.id)?;
        if p.modpack.is_some() {
            return Err("This profile already follows or publishes a modpack.".into());
        }
        let r = PackRef { server: q.server.trim().trim_end_matches('/').to_string(), community: COMMUNITY.into(), owner: q.owner.trim().to_string(), name: q.name.trim().to_string() };
        modhost::check(&r)?;
        let empty = Definition { format: modpack::FORMAT, community: COMMUNITY.into(), ..Default::default() };
        let dir = profile_dir(&st, &q.id)?;
        let snap = modpack::snapshot(&dir, COMMUNITY, &p.mods, &custom_sources(&st), &q.exclude_mods, &q.exclude_files, &[])?;
        let (d, _) = modpack::to_publish(&empty, &snap, |_| None);
        let description = q.description.trim();
        match push(&st, &r, None, &d, &snap, ("", Some(description)), q.overwrite)? {
            Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
            Pushed::Stored { revision, page_url } => published(&st, &q.id, d, &snap, revision, page_url, |base| PackLink {
                origin: Origin::Modhost(r),
                author: true,
                applied: revision.to_string(),
                base,
                auto: q.auto,
                mirror: false,
                exclude_mods: q.exclude_mods,
                exclude_files: q.exclude_files,
                exclude_settings: vec![],
            }),
        }
    })
    .await
}

/// Publishes what changed since the last revision.
#[tauri::command]
pub async fn valheim_pack_push(app: AppHandle, id: String, changelog: String, overwrite: bool) -> Res<PushOutcome> {
    blocking(move || {
        let st = st(&app);
        let p = profile::load(&st.data_dir, &id)?;
        let (link, r) = author_link(&p)?;
        let (snap, d, edits) = author_plan(&st, &p, link)?;
        if edits.is_empty() {
            return Ok(PushOutcome::Unchanged);
        }
        let base = link.applied.parse::<i64>().ok();
        match push(&st, r, base, &d, &snap, (changelog.trim(), None), overwrite)? {
            Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
            Pushed::Stored { revision, page_url } => {
                let link = link.clone();
                published(&st, &id, d, &snap, revision, page_url, |base| PackLink { applied: revision.to_string(), base, ..link })
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn valheim_pack_set_exclusions(app: AppHandle, id: String, exclude_mods: Vec<String>, exclude_files: Vec<String>, exclude_settings: Vec<SettingRef>) -> Res<()> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let mut p = profile::load(&st.data_dir, &id)?;
        let link = p.modpack.as_mut().filter(|l| l.author).ok_or("This profile does not publish a modpack.")?;
        link.exclude_mods = exclude_mods;
        link.exclude_files = exclude_files;
        link.exclude_settings = exclude_settings;
        profile::save(&st.data_dir, &mut p)
    })
    .await
}

/// After someone else published a newer revision: this profile follows the modpack from now
/// on, so that revision is offered as an update, and its own changes stay as local changes.
#[tauri::command]
pub async fn valheim_pack_follow_instead(app: AppHandle, id: String) -> Res<VProfile> {
    blocking(move || {
        let st = st(&app);
        let _ops = st.lock_ops();
        let mut p = profile::load(&st.data_dir, &id)?;
        let link = p.modpack.as_mut().ok_or("This profile does not publish a modpack.")?;
        link.author = false;
        link.auto = false;
        profile::save(&st.data_dir, &mut p)?;
        Ok(p)
    })
    .await
}
