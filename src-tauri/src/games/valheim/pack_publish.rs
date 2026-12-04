//! Publishing a profile as a modpack on a Strata Mod Host server, and keeping the modpack in step with
//! the profile.

use super::commands::profile_dir;
use super::modpack::{self, AuthorStatus, Definition, Edits, Origin, PackContents, PackLink, PublishRequest, PushOutcome, ShareFile, ShareMod, Snapshot, CONFIG_DIR};
use super::profile::{self, VProfile};
use super::{process, ValheimState, COMMUNITY};
use crate::sources::modhost::{self, PackRef, Pushed};
use crate::sources::SourceConfig;
use crate::util::Res;
use std::fs;

fn custom_sources(st: &ValheimState) -> Vec<SourceConfig> {
    st.all_sources().into_iter().map(|(s, _)| s).collect()
}

pub(super) fn pack_contents(st: &ValheimState, id: &str) -> Res<PackContents> {
    let p = profile::load(&st.data_dir, id)?;
    let sources = custom_sources(st);
    let mut mods: Vec<ShareMod> = p
        .mods
        .iter()
        .map(|m| ShareMod { key: modpack::local_key(m), name: m.display_name.clone().unwrap_or_else(|| m.full_name.clone()), version: m.version.clone(), unshareable: modpack::unshareable(m, &sources) })
        .collect();
    mods.sort_by_key(|m| m.name.to_lowercase());
    let dir = profile_dir(st, id)?;
    let mut files: Vec<ShareFile> = crate::files::walk(&dir.join(CONFIG_DIR))
        .into_iter()
        .filter_map(|f| {
            let path = crate::files::rel(&dir, &f);
            modpack::is_config_path(&path).then(|| ShareFile { size: fs::metadata(&f).map_or(0, |m| m.len()), path })
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(PackContents { mods, files })
}

fn author_link(p: &VProfile) -> Res<(&PackLink, &PackRef)> {
    match p.header.modpack.as_ref() {
        Some(l @ PackLink { author: true, origin: Origin::Modhost(r), .. }) => Ok((l, r)),
        _ => Err("This profile does not publish a modpack.".into()),
    }
}

/// The profile as it would be published now, and how that differs from the last revision.
fn author_plan(st: &ValheimState, p: &VProfile, link: &PackLink) -> Res<(Snapshot, Definition, Edits)> {
    let dir = profile_dir(st, &p.header.id)?;
    let snap = modpack::snapshot(&dir, COMMUNITY, &p.mods, &custom_sources(st), &link.exclude_mods, &link.exclude_files, &link.exclude_settings)?;
    let (d, edits) = modpack::to_publish(&link.base, &snap, |sha| modpack::read_blob(&st.data_dir, sha));
    Ok((snap, d, edits))
}

fn signed_in(st: &ValheimState, server: &str) -> Res<String> {
    modhost::token(&st.root_dir, server).ok_or_else(|| format!("Sign in to {server} first."))
}

pub(super) fn pack_author_status(st: &ValheimState, id: &str) -> Res<Option<AuthorStatus>> {
    let p = profile::load(&st.data_dir, id)?;
    let Ok((link, r)) = author_link(&p) else { return Ok(None) };
    let (snap, _, edits) = author_plan(st, &p, link)?;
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
        in_use: profile_dir(st, id).is_ok_and(|d| process::profile_in_use(&d)),
        signed_in: modhost::token(&st.root_dir, &r.server).is_some(),
        unshareable: snap.unshareable,
        too_big: snap.too_big,
    }))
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
    p.header.modpack = Some(link(d));
    profile::save(&st.data_dir, &mut p)?;
    Ok(PushOutcome::Published { revision, page_url })
}

pub(super) fn pack_publish(st: &ValheimState, q: PublishRequest) -> Res<PushOutcome> {
    let p = profile::load(&st.data_dir, &q.id)?;
    if p.header.modpack.is_some() {
        return Err("This profile already follows or publishes a modpack.".into());
    }
    let r = PackRef { server: q.server.trim().trim_end_matches('/').to_string(), community: COMMUNITY.into(), owner: q.owner.trim().to_string(), name: q.name.trim().to_string() };
    modhost::check(&r)?;
    let empty = Definition { format: modpack::FORMAT, community: COMMUNITY.into(), ..Default::default() };
    let dir = profile_dir(st, &q.id)?;
    let snap = modpack::snapshot(&dir, COMMUNITY, &p.mods, &custom_sources(st), &q.exclude_mods, &q.exclude_files, &[])?;
    let (d, _) = modpack::to_publish(&empty, &snap, |_| None);
    let description = q.description.trim();
    match push(st, &r, None, &d, &snap, ("", Some(description)), q.overwrite)? {
        Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
        Pushed::Stored { revision, page_url } => published(st, &q.id, d, &snap, revision, page_url, |base| PackLink {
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
}

pub(super) fn pack_push(st: &ValheimState, id: &str, changelog: &str, overwrite: bool) -> Res<PushOutcome> {
    let p = profile::load(&st.data_dir, id)?;
    let (link, r) = author_link(&p)?;
    let (snap, d, edits) = author_plan(st, &p, link)?;
    if edits.is_empty() {
        return Ok(PushOutcome::Unchanged);
    }
    let base = link.applied.parse::<i64>().ok();
    match push(st, r, base, &d, &snap, (changelog.trim(), None), overwrite)? {
        Pushed::Taken { latest } => Ok(PushOutcome::Taken { latest }),
        Pushed::Stored { revision, page_url } => {
            let link = link.clone();
            published(st, id, d, &snap, revision, page_url, |base| PackLink { applied: revision.to_string(), base, ..link })
        }
    }
}
