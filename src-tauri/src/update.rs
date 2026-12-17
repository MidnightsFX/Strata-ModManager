//! Updating the app in place. The Release workflow signs each file it publishes and lists them in
//! the release's `latest.json`, which `plugins.updater` in tauri.conf.json reads from the latest
//! GitHub release; pre-releases are never "latest", so only full releases are offered.

use strata_core::sources::markdown;
use strata_core::util::Res;
use semver::Version;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use ts_rs::TS;

/// Builds made with `tauri dev` never update: the installer would replace the installed app, not
/// the one running.
pub const SUPPORTED: bool = !cfg!(debug_assertions);

/// The update the last check found, which `app_update_install` installs.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

/// A newer version on GitHub.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AppUpdate {
    pub version: String,
    /// What each version after the running one changed, newest first.
    pub changes: Vec<VersionChanges>,
}

/// One version's section of CHANGELOG.md.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct VersionChanges {
    pub version: String,
    /// Its bullets, as HTML that is safe to show.
    pub notes: String,
}

/// The sections of `notes` for the versions after `current`. The Release workflow puts CHANGELOG.md
/// from the new version's `**x.y.z**` line down into latest.json, so a copy that skipped releases
/// sees each of them; notes without such lines are all `latest`'s.
fn changes(notes: &str, current: &str, latest: &str) -> Vec<VersionChanges> {
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in notes.lines() {
        let heading = line.trim().strip_prefix("**").and_then(|l| l.strip_suffix("**")).filter(|v| Version::parse(v).is_ok());
        match (heading, sections.last_mut()) {
            (Some(v), _) => sections.push((v.to_string(), String::new())),
            (None, Some((_, text))) => text.push_str(&format!("{line}\n")),
            (None, None) => sections.push((latest.to_string(), format!("{line}\n"))),
        }
    }
    let newer = |v: &str| match (Version::parse(v), Version::parse(current)) {
        (Ok(v), Ok(c)) => v > c,
        _ => true,
    };
    sections
        .into_iter()
        .filter(|(v, text)| newer(v) && !text.trim().is_empty())
        .map(|(version, text)| VersionChanges { version, notes: markdown::to_html(&text) })
        .collect()
}

/// How far the download is, sent as `app-update-progress` events.
#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub struct UpdateProgress {
    pub done: u64,
    pub total: Option<u64>,
}

fn text(e: Error) -> String {
    match e {
        Error::Reqwest(e) => format!("Could not reach GitHub: {e}"),
        Error::ReleaseNotFound => "Could not read the latest release on GitHub.".into(),
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => "The latest release has no update for this system. Download it from the release page instead.".into(),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => "The update is not signed with Strata's key, so it was not installed.".into(),
        Error::SignedVersionMismatch { signed, announced } => format!("The update is signed as version {signed}, not {announced}, so it was not installed."),
        Error::MissingSignedVersion => "The update's signature does not say which version it is, so it was not installed.".into(),
        Error::AuthenticationFailed => "The update was not installed: the password prompt was cancelled.".into(),
        e => e.to_string(),
    }
}

#[tauri::command]
pub async fn app_update_check(app: AppHandle, found: State<'_, Found>) -> Res<Option<AppUpdate>> {
    if !SUPPORTED {
        return Err("A copy started with `npm run dev` does not update itself.".into());
    }
    let update = app.updater().map_err(text)?.check().await.map_err(text)?;
    let info = update.as_ref().map(|u| AppUpdate { version: u.version.clone(), changes: changes(u.body.as_deref().unwrap_or_default(), &u.current_version, &u.version) });
    *found.0.lock().unwrap_or_else(|e| e.into_inner()) = update;
    Ok(info)
}

/// Downloads the update the last check found, checks its signature, installs it and starts the
/// new version. On Windows the installer closes the app first and starts it again when it is done,
/// so this never returns there.
#[tauri::command]
pub async fn app_update_install(app: AppHandle, found: State<'_, Found>) -> Res<()> {
    let update = found.0.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("No update was found. Check for updates again.")?;
    let (mut done, mut sent) = (0u64, 0u64);
    update
        .download_and_install(
            |chunk, total| {
                done += chunk as u64;
                // A few hundred events for the whole download rather than one per chunk.
                if done - sent >= 256 * 1024 || total == Some(done) {
                    sent = done;
                    let _ = app.emit("app-update-progress", UpdateProgress { done, total });
                }
            },
            || {},
        )
        .await
        .map_err(text)?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "**0.6.0**\n- Six.\n\n**0.5.0**\n- Five.\n- More five.\n\n**0.4.0**\n- Four.\n";

    fn versions(c: &[VersionChanges]) -> Vec<&str> {
        c.iter().map(|c| c.version.as_str()).collect()
    }

    #[test]
    fn each_version_after_the_running_one_shows_newest_first() {
        let c = changes(NOTES, "0.4.0", "0.6.0");
        assert_eq!(versions(&c), ["0.6.0", "0.5.0"]);
        assert!(c[1].notes.contains("<li>More five.</li>"), "{}", c[1].notes);
        assert_eq!(versions(&changes(NOTES, "0.5.0", "0.6.0")), ["0.6.0"]);
    }

    #[test]
    fn a_pre_release_counts_as_older_than_its_release() {
        assert_eq!(versions(&changes(NOTES, "0.6.0-beta.1", "0.6.0")), ["0.6.0"]);
    }

    #[test]
    fn notes_without_version_lines_belong_to_the_new_version() {
        let c = changes("- Fixed it.\n", "0.4.0", "0.4.1");
        assert_eq!(versions(&c), ["0.4.1"]);
        assert!(changes("", "0.4.0", "0.4.1").is_empty());
    }
}
