//! The user's Nexus Mods, CurseForge and Steam Web API keys, Modrinth token and Strata Mod Host
//! sign-ins, which every game shares.

use strata_core::sources::{curseforge, modhost, modrinth, nexus};
use strata_core::steam::webapi;
use super::blocking;
use strata_core::util::Res;
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

fn root(app: &AppHandle) -> std::path::PathBuf {
    crate::app::core(app).root_dir().to_path_buf()
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NexusStatus {
    has_key: bool,
    account: Option<nexus::Account>,
    /// The app handles nxm:// links.
    links: bool,
    rate: nexus::RateLimit,
}

fn status(app: &AppHandle, account: Option<nexus::Account>) -> NexusStatus {
    NexusStatus {
        has_key: nexus::load_key(&root(app)).is_some(),
        account,
        links: crate::app::nxm_registered(),
        rate: nexus::rate_limit(),
    }
}

/// With `check`, asks Nexus Mods whose key it is.
#[tauri::command]
pub async fn nexus_status(app: AppHandle, check: bool) -> Res<NexusStatus> {
    blocking(move || {
        let account = match nexus::load_key(&root(&app)).filter(|_| check) {
            Some(k) => Some(nexus::validate(&k)?),
            None => None,
        };
        Ok(status(&app, account))
    })
    .await
}

/// Saves the API key after Nexus accepts it (or forgets it, with None).
#[tauri::command]
pub async fn nexus_set_key(app: AppHandle, key: Option<String>) -> Res<NexusStatus> {
    blocking(move || {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        let account = match &key {
            Some(k) => Some(nexus::validate(k)?),
            None => None,
        };
        nexus::save_key(&root(&app), key.as_deref())?;
        Ok(status(&app, account))
    })
    .await
}

#[tauri::command]
pub async fn nexus_set_links(app: AppHandle, on: bool) -> Res<NexusStatus> {
    blocking(move || {
        crate::app::set_nxm_handler(&crate::app::core(&app), on)?;
        Ok(status(&app, None))
    })
    .await
}

/// Whether a CurseForge key is saved; with `check`, whether CurseForge still takes it.
#[tauri::command]
pub async fn curseforge_status(app: AppHandle, check: bool) -> Res<bool> {
    blocking(move || match curseforge::load_key(&root(&app)) {
        Some(k) if check => curseforge::validate(&k).map(|_| true),
        k => Ok(k.is_some()),
    })
    .await
}

/// Saves the API key after CurseForge accepts it (or forgets it, with None).
#[tauri::command]
pub async fn curseforge_set_key(app: AppHandle, key: Option<String>) -> Res<bool> {
    blocking(move || {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        if let Some(k) = &key {
            curseforge::validate(k)?;
        }
        curseforge::save_key(&root(&app), key.as_deref())?;
        Ok(key.is_some())
    })
    .await
}

/// Whether a Steam Web API key is saved; with `check`, whether Steam still takes it.
#[tauri::command]
pub async fn steam_key_status(app: AppHandle, check: bool) -> Res<bool> {
    blocking(move || match webapi::load_key(&root(&app)) {
        Some(k) if check => webapi::check_key(&k).map(|_| true),
        k => Ok(k.is_some()),
    })
    .await
}

/// Saves the Steam Web API key after Steam accepts it (or forgets it, with None).
#[tauri::command]
pub async fn steam_set_key(app: AppHandle, key: Option<String>) -> Res<bool> {
    blocking(move || {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        if let Some(k) = &key {
            webapi::check_key(k)?;
        }
        webapi::save_key(&root(&app), key.as_deref())?;
        Ok(key.is_some())
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModrinthStatus {
    has_token: bool,
    /// The token's account, when Modrinth was asked.
    user: Option<String>,
}

/// With `check`, asks Modrinth whose token it is.
#[tauri::command]
pub async fn modrinth_status(app: AppHandle, check: bool) -> Res<ModrinthStatus> {
    blocking(move || {
        let token = modrinth::load_token(&root(&app));
        let user = match token.as_deref().filter(|_| check) {
            Some(t) => Some(modrinth::validate(t)?),
            None => None,
        };
        Ok(ModrinthStatus { has_token: token.is_some(), user })
    })
    .await
}

/// Saves the token after Modrinth accepts it (or forgets it, with None).
#[tauri::command]
pub async fn modrinth_set_token(app: AppHandle, token: Option<String>) -> Res<ModrinthStatus> {
    blocking(move || {
        let token = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let user = token.as_deref().map(modrinth::validate).transpose()?;
        modrinth::save_token(&root(&app), token.as_deref())?;
        Ok(ModrinthStatus { has_token: token.is_some(), user })
    })
    .await
}

#[tauri::command]
pub async fn modhost_accounts(app: AppHandle) -> Res<Vec<modhost::Account>> {
    blocking(move || Ok(modhost::accounts(&root(&app)))).await
}

/// Opens the Strata Mod Host server's approval page in the browser; returns the sign-in's `state`.
#[tauri::command]
pub async fn modhost_sign_in(app: AppHandle, server: String) -> Res<String> {
    let device = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "this computer".into());
    let (url, state) = modhost::start_sign_in(&server, &device)?;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())?;
    Ok(state)
}

/// Finishes a sign-in with the `strata://auth` link the page opened, or the code it showed.
#[tauri::command]
pub async fn modhost_finish_sign_in(app: AppHandle, state: Option<String>, code: String) -> Res<modhost::Account> {
    blocking(move || {
        let (code, state) = if code.trim().to_ascii_lowercase().starts_with("strata://") {
            modhost::parse_auth_link(&code)?
        } else {
            (code, state.ok_or("Start signing in first.")?)
        };
        modhost::finish_sign_in(&root(&app), &state, &code)
    })
    .await
}

#[tauri::command]
pub async fn modhost_set_token(app: AppHandle, server: String, token: String) -> Res<modhost::Account> {
    blocking(move || modhost::set_token(&root(&app), &server, &token)).await
}

#[tauri::command]
pub async fn modhost_sign_out(app: AppHandle, server: String) -> Res<()> {
    blocking(move || modhost::sign_out(&root(&app), &server)).await
}

#[tauri::command]
pub async fn modhost_servers(app: AppHandle) -> Res<Vec<modhost::ServerEntry>> {
    blocking(move || Ok(modhost::server_entries(&root(&app)))).await
}

/// Adds a Strata Mod Host server; returns the games it has modpacks for.
#[tauri::command]
pub async fn modhost_add_server(app: AppHandle, server: String) -> Res<Vec<String>> {
    blocking(move || modhost::add_server(&root(&app), &server)).await
}

#[tauri::command]
pub async fn modhost_remove_server(app: AppHandle, server: String) -> Res<()> {
    blocking(move || modhost::forget_server(&root(&app), &server)).await
}
