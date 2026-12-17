use crate::args::{AuthCommand, KeyArgs, SourceCommand, SteamCmdCommand};
use crate::out::{table, Done, Fail};
use crate::Ctx;
use serde::Serialize;
use std::io::{BufRead, IsTerminal};
use strata_core::common::game::{source_name, Game};
use strata_core::common::ops;
use strata_core::settings::Shared;
use strata_core::sources::{curseforge, modrinth, nexus};
use strata_core::steam::{steamcmd, webapi};

#[derive(Serialize)]
struct GameRow {
    id: &'static str,
    name: &'static str,
    installed: bool,
    folder: Option<String>,
    on: bool,
    shown: bool,
}

pub fn games(ctx: &Ctx) -> Done {
    let (off, active) = {
        let s = ctx.core.state::<Shared>().settings();
        (s.disabled_games.iter().map(|g| g.to_string()).collect::<Vec<_>>(), s.active_game.as_ref().map(|g| g.to_string()))
    };
    let rows: Vec<GameRow> = ctx
        .core
        .games()
        .iter()
        .map(|g| {
            let d = g.detect(&ctx.core);
            let id = g.def().id;
            GameRow { id, name: g.def().name, installed: d.installed, folder: d.dir, on: !off.iter().any(|o| o == id), shown: active.as_deref() == Some(id) }
        })
        .collect();
    ctx.out.json(&rows);
    let lines: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            let state = match (r.on, r.installed) {
                (false, _) => "turned off",
                (true, true) => "installed",
                (true, false) => "not found",
            };
            vec![if r.shown { "*" } else { "" }.into(), r.id.into(), r.name.into(), state.into(), r.folder.clone().unwrap_or_default()]
        })
        .collect();
    ctx.out.line(table(&["", "ID", "NAME", "", "FOLDER"], &lines));
    Ok(())
}

/// A key from a hidden prompt, or the first line of stdin when it is not a terminal.
fn read_key(ctx: &Ctx, what: &str) -> Result<String, Fail> {
    let key = if std::io::stdin().is_terminal() {
        if ctx.global.no_input {
            return Err(Fail::Needs(format!("Pipe your {what} into strata-cli, or run it without --no-input.")));
        }
        dialoguer::Password::new().with_prompt(format!("Your {what}")).interact().map_err(|e| Fail::Error(e.to_string()))?
    } else {
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).map_err(|e| Fail::Error(e.to_string()))?;
        line
    };
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err(Fail::Usage(format!("The {what} is empty.")));
    }
    Ok(key)
}

#[derive(Serialize)]
struct KeyStatus {
    service: &'static str,
    saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    works: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn auth(ctx: &Ctx, c: AuthCommand) -> Done {
    let root = ctx.core.root_dir().to_path_buf();
    let set = |a: KeyArgs, what: &str, save: &dyn Fn(Option<&str>) -> Result<(), String>, check: &dyn Fn(&str) -> Result<Option<String>, String>| -> Done {
        if a.clear {
            save(None)?;
            ctx.out.json(&serde_json::json!({ "saved": false }));
            ctx.out.note(format!("Forgot your {what}."));
            return Ok(());
        }
        let key = read_key(ctx, what)?;
        let account = check(&key).map_err(|e| Fail::Error(format!("That {what} did not work: {e}")))?;
        save(Some(&key))?;
        ctx.out.json(&serde_json::json!({ "saved": true, "account": account }));
        ctx.out.note(match account {
            Some(a) => format!("Saved your {what}, for {a}."),
            None => format!("Saved your {what}."),
        });
        Ok(())
    };
    match c {
        AuthCommand::Status { check } => {
            let mut rows = Vec::new();
            let mut status = |service: &'static str, key: Option<String>, test: &dyn Fn(&str) -> Result<Option<String>, String>| {
                let mut s = KeyStatus { service, saved: key.is_some(), works: None, account: None, error: None };
                if let (true, Some(k)) = (check, &key) {
                    match test(k) {
                        Ok(a) => (s.works, s.account) = (Some(true), a),
                        Err(e) => (s.works, s.error) = (Some(false), Some(e)),
                    }
                }
                rows.push(s);
            };
            status("nexus", nexus::load_key(&root), &|k| nexus::validate(k).map(|a| Some(format!("{}{}", a.name, if a.premium { " (Premium)" } else { "" }))));
            status("curseforge", curseforge::load_key(&root), &|k| curseforge::validate(k).map(|_| None));
            status("modrinth", modrinth::load_token(&root), &|k| modrinth::validate(k).map(Some));
            status("steam", webapi::load_key(&root), &|k| webapi::check_key(k).map(|_| None));
            ctx.out.json(&rows);
            let lines: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    let state = match (r.saved, r.works) {
                        (false, _) => "not saved".to_string(),
                        (true, None) => "saved".to_string(),
                        (true, Some(true)) => format!("works{}", r.account.as_ref().map(|a| format!(", {a}")).unwrap_or_default()),
                        (true, Some(false)) => format!("does not work: {}", r.error.clone().unwrap_or_default()),
                    };
                    vec![r.service.into(), state]
                })
                .collect();
            ctx.out.line(table(&["SERVICE", "KEY"], &lines));
            Ok(())
        }
        AuthCommand::Nexus(a) => set(a, "Nexus Mods API key", &|k| nexus::save_key(&root, k), &|k| nexus::validate(k).map(|a| Some(a.name))),
        AuthCommand::Curseforge(a) => set(a, "CurseForge API key", &|k| curseforge::save_key(&root, k), &|k| curseforge::validate(k).map(|_| None)),
        AuthCommand::Modrinth(a) => set(a, "Modrinth token", &|k| modrinth::save_token(&root, k), &|k| modrinth::validate(k).map(Some)),
        AuthCommand::Steam(a) => set(a, "Steam Web API key", &|k| webapi::save_key(&root, k), &|k| webapi::check_key(k).map(|_| None)),
    }
}

/// Every source the game can use, with its name: the ones `def()` names and its own package
/// sources.
fn all_sources(ctx: &Ctx, g: &dyn Game) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    if let Some(st) = g.bepinex(&ctx.core) {
        all.extend(st.all_sources().into_iter().map(|(c, _)| (c.id, c.name)));
    }
    all.extend(g.def().sources.iter().map(|s| (s.id().to_string(), source_name(s.id()).to_string())));
    all
}

pub fn source(ctx: &Ctx, c: SourceCommand) -> Done {
    let g = ctx.game()?;
    let all = all_sources(ctx, g);
    let mut off = g.sources_off(&ctx.core);
    let (id, on) = match c {
        SourceCommand::List => {
            let rows: Vec<serde_json::Value> = all.iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name, "on": !off.contains(id) })).collect();
            ctx.out.json(&rows);
            let lines: Vec<Vec<String>> = all.iter().map(|(id, name)| vec![id.clone(), name.clone(), if off.contains(id) { "off" } else { "on" }.into()]).collect();
            ctx.out.line(table(&["ID", "NAME", ""], &lines));
            return Ok(());
        }
        SourceCommand::Enable { id } => (id, true),
        SourceCommand::Disable { id } => (id, false),
    };
    let Some((id, name)) = all.iter().find(|(s, _)| s.eq_ignore_ascii_case(&id)).cloned() else {
        return Err(Fail::Usage(format!("{} has no source {id}. Its sources: {}.", g.def().name, all.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(", "))));
    };
    off.retain(|o| o != &id);
    if !on {
        off.push(id.clone());
    }
    g.set_sources_off(&ctx.core, &off)?;
    ops::mark_changed(&g.data_dir(&ctx.core));
    ctx.out.json(&serde_json::json!({ "id": id, "on": on }));
    ctx.out.note(format!("{name} is {} for {}.", if on { "on" } else { "off" }, g.def().name));
    Ok(())
}

pub fn steamcmd(ctx: &Ctx, c: SteamCmdCommand) -> Done {
    let shared = ctx.core.state::<Shared>();
    match c {
        SteamCmdCommand::Setup => {
            ctx.out.note("Setting up SteamCMD…");
            let lines = steamcmd::emit_lines(&ctx.core);
            steamcmd::install(&shared.steamcmd_dir(), lines)?;
        }
        SteamCmdCommand::Path { path, reset } => {
            if path.is_some() || reset {
                let mut s = shared.settings().clone();
                s.steamcmd_path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
                shared.save(s)?;
            }
        }
    }
    let info = steamcmd::info(&ctx.core);
    ctx.out.json(&info);
    ctx.out.line(&info.path);
    if !info.installed {
        ctx.out.note("SteamCMD is not there yet: strata-cli steamcmd setup");
    }
    Ok(())
}
