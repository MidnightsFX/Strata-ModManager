//! The Steam Workshop website, shown in a child webview over the Workshop page of the UI.
//!
//! The webview loads remote pages, so it gets no access to the app's commands (capabilities
//! are granted to the `main` webview only). It may only show Steam's own sites; any other link
//! opens in the system browser. The UI learns where the page went through `workshop-nav` events.

use strata_core::util::Res;
use serde::Serialize;
use std::sync::Mutex;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl};
use tauri_plugin_opener::OpenerExt;

pub const LABEL: &str = "workshop";

pub fn home_url(app_id: u32) -> String {
    format!("https://steamcommunity.com/app/{app_id}/workshop/")
}

const ALLOWED_HOSTS: [&str; 5] = [
    "steamcommunity.com",
    "store.steampowered.com",
    "login.steampowered.com",
    "help.steampowered.com",
    "checkout.steampowered.com",
];

fn allowed(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NavEvent {
    url: String,
    loading: bool,
}

/// The page asks for the webview twice as it opens (its first layout and the resize observer's
/// first call); without this both calls would try to create it and one would fail.
static SHOWING: Mutex<()> = Mutex::new(());

pub fn show(app: &AppHandle, x: f64, y: f64, w: f64, h: f64, start_url: String) -> Res<()> {
    let _one_at_a_time = SHOWING.lock().unwrap_or_else(|e| e.into_inner());
    let pos = LogicalPosition::new(x, y);
    let size = LogicalSize::new(w.max(1.0), h.max(1.0));
    if let Some(wv) = app.get_webview(LABEL) {
        wv.set_position(pos).map_err(|e| e.to_string())?;
        wv.set_size(size).map_err(|e| e.to_string())?;
        wv.show().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let window = app.get_window("main").ok_or("The main window is gone.")?;
    let url: Url = start_url.parse().map_err(|_| format!("Bad URL {start_url}"))?;

    let nav_app = app.clone();
    let load_app = app.clone();
    let popup_app = app.clone();
    let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(url))
        .on_navigation(move |url| {
            if allowed(url) || url.scheme() == "about" {
                return true;
            }
            if matches!(url.scheme(), "https" | "http" | "steam") {
                let _ = nav_app.opener().open_url(url.as_str(), None::<&str>);
            }
            false
        })
        .on_new_window(move |url, _features| {
            if allowed(&url) {
                if let Some(wv) = popup_app.get_webview(LABEL) {
                    let _ = wv.navigate(url);
                }
            } else if matches!(url.scheme(), "https" | "http" | "steam") {
                let _ = popup_app.opener().open_url(url.as_str(), None::<&str>);
            }
            NewWindowResponse::Deny
        })
        .on_page_load(move |_wv, payload| {
            let _ = load_app.emit(
                "workshop-nav",
                NavEvent { url: payload.url().to_string(), loading: matches!(payload.event(), PageLoadEvent::Started) },
            );
        });
    window.add_child(builder, pos, size).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn hide(app: &AppHandle) -> Res<()> {
    if let Some(wv) = app.get_webview(LABEL) {
        wv.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn navigate(app: &AppHandle, url: &str) -> Res<()> {
    let url: Url = url.parse().map_err(|_| format!("Bad URL {url}"))?;
    if !allowed(&url) {
        return Err("Only Steam pages can be shown here.".into());
    }
    let wv = app.get_webview(LABEL).ok_or("The Workshop page is not open.")?;
    wv.navigate(url).map_err(|e| e.to_string())
}

pub fn history(app: &AppHandle, action: &str) -> Res<()> {
    let wv = app.get_webview(LABEL).ok_or("The Workshop page is not open.")?;
    match action {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        _ => return Err(format!("Unknown action {action}")),
    }
    .map_err(|e| e.to_string())
}
