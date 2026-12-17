use crate::args::ProfileCommand;
use crate::out::{date, table, Done, Fail};
use crate::Ctx;
use serde_json::{Map, Value};
use std::path::Path;
use strata_core::common::bepinex::commands as bepinex;
use strata_core::common::game::{Game, GameId};
use strata_core::common::ops;
use strata_core::common::profiles::{self, NewProfile, ProfileSummary};
use strata_core::games::rimworld::commands::{self as rimworld, ImportRequest};

pub fn run(ctx: &Ctx, c: ProfileCommand) -> Done {
    let g = ctx.game()?;
    let writes = matches!(c, ProfileCommand::Create { .. } | ProfileCommand::Rename { .. } | ProfileCommand::Delete { .. } | ProfileCommand::Use { .. } | ProfileCommand::Import { .. });
    let result = match c {
        ProfileCommand::List => list(ctx, g),
        ProfileCommand::Show { profile } => show(ctx, g, profile.as_deref()),
        ProfileCommand::Create { name, copy_of, options, switch } => create(ctx, g, &name, copy_of.as_deref(), &options, switch),
        ProfileCommand::Rename { profile, name } => rename(ctx, g, &profile, &name),
        ProfileCommand::Delete { profile } => delete(ctx, g, &profile),
        ProfileCommand::Use { profile } => switch(ctx, g, &profile),
        ProfileCommand::Path { profile } => {
            let p = ctx.profile(g, profile.as_deref())?;
            let dir = profiles::path(&g.data_dir(&ctx.core), &p.id)?;
            ctx.out.json(&dir);
            ctx.out.line(dir.display().to_string());
            Ok(())
        }
        ProfileCommand::Export { profile, out } => export(ctx, g, profile.as_deref(), out.as_deref()),
        ProfileCommand::Import { from, name } => import(ctx, g, &from, name.as_deref()),
    };
    if writes {
        ops::mark_changed(&g.data_dir(&ctx.core));
    }
    result
}

fn list(ctx: &Ctx, g: &dyn Game) -> Done {
    let all = ctx.profiles(g);
    let active = g.active_profile(&ctx.core);
    ctx.out.json(&serde_json::json!({ "active": active, "profiles": all }));
    if all.is_empty() {
        ctx.out.note(format!("{} has no profiles yet.", g.def().name));
        return Ok(());
    }
    let rows: Vec<Vec<String>> = all
        .iter()
        .map(|p| {
            let mark = if Some(&p.id) == active.as_ref() { "*" } else { "" };
            let pack = p.modpack.as_ref().map(|_| "modpack").unwrap_or_default();
            vec![mark.into(), p.name.clone(), p.id.clone(), p.mod_count.to_string(), date(p.modified), pack.into()]
        })
        .collect();
    ctx.out.line(table(&["", "NAME", "ID", "MODS", "CHANGED", ""], &rows));
    Ok(())
}

fn show(ctx: &Ctx, g: &dyn Game, name: Option<&str>) -> Done {
    let p = ctx.profile(g, name)?;
    let dir = profiles::path(&g.data_dir(&ctx.core), &p.id)?;
    let active = g.active_profile(&ctx.core).as_deref() == Some(p.id.as_str());
    ctx.out.json(&serde_json::json!({ "profile": p, "active": active, "path": dir }));
    let mut lines = vec![format!("{}{}", p.name, if active { " (in use)" } else { "" })];
    lines.push(format!("  id          {}", p.id));
    lines.push(format!("  mods        {}", p.mod_count));
    lines.push(format!("  changed     {}", date(p.modified)));
    if let Some(l) = p.last_launched {
        lines.push(format!("  played      {}", date(l)));
    }
    if p.modpack.is_some() {
        lines.push(format!("  modpack     {}", if p.publishes { "publishes one" } else { "follows one" }));
    }
    for (k, v) in &p.extra {
        lines.push(format!("  {k:<12}{}", v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())));
    }
    lines.push(format!("  folder      {}", dir.display()));
    ctx.out.line(lines.join("\n"));
    Ok(())
}

/// `key=value` pairs as a JSON object, where `a.b=1` sets `b` inside `a`. A value that reads as
/// JSON (true, 3) is taken as such.
fn options(pairs: &[String]) -> Result<Value, Fail> {
    let mut root = Map::new();
    for pair in pairs {
        let (k, v) = pair.split_once('=').ok_or_else(|| Fail::Usage(format!("Write --set as key=value, not {pair}.")))?;
        let value = serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_string()));
        let path: Vec<&str> = k.trim().split('.').collect();
        let mut at = &mut root;
        for part in &path[..path.len() - 1] {
            let next = at.entry(part.to_string()).or_insert_with(|| Value::Object(Map::new()));
            if !next.is_object() {
                *next = Value::Object(Map::new());
            }
            at = next.as_object_mut().unwrap();
        }
        at.insert(path[path.len() - 1].to_string(), value);
    }
    Ok(Value::Object(root))
}

fn create(ctx: &Ctx, g: &dyn Game, name: &str, copy_of: Option<&str>, pairs: &[String], then_use: bool) -> Done {
    let copy_of = copy_of.map(|c| ctx.profile(g, Some(c))).transpose()?;
    let req = NewProfile { name: name.trim().to_string(), copy_of: copy_of.map(|p| p.id), options: options(pairs)? };
    ctx.prepare(g);
    let id = g.create_profile(&ctx.core, &req)?;
    ctx.host.clear();
    if then_use {
        g.switch_profile(&ctx.core, &id)?;
    }
    let made = ctx.profile(g, Some(&id))?;
    ctx.out.json(&made);
    ctx.out.line(&made.id);
    ctx.out.note(format!("Made the profile {}{}.", made.name, if then_use { ", now in use" } else { "" }));
    Ok(())
}

fn rename(ctx: &Ctx, g: &dyn Game, which: &str, name: &str) -> Done {
    let p = ctx.profile(g, Some(which))?;
    {
        let _lock = g.profile_lock(&ctx.core);
        profiles::rename(&g.data_dir(&ctx.core), &p.id, name)?;
    }
    g.reread(&ctx.core);
    let renamed = ctx.profile(g, Some(&p.id))?;
    ctx.out.json(&renamed);
    ctx.out.note(format!("Renamed {} to {}.", p.name, renamed.name));
    Ok(())
}

fn delete(ctx: &Ctx, g: &dyn Game, which: &str) -> Done {
    let p = ctx.profile(g, Some(which))?;
    if g.active_profile(&ctx.core).as_deref() == Some(p.id.as_str()) {
        return Err(Fail::Error(format!("{} is in use. Switch to another profile first: strata-cli -g {} profile use <name>", p.name, g.def().id)));
    }
    if !ctx.confirm(&format!("Move the profile {} and its {} to Strata's trash?", p.name, crate::out::mods(p.mod_count)))? {
        return Err(Fail::Error("Nothing was deleted.".into()));
    }
    {
        let _lock = g.profile_lock(&ctx.core);
        if ctx.profiles(g).len() <= 1 {
            return Err(Fail::Error("The last profile cannot be deleted.".into()));
        }
        g.delete_profile(&ctx.core, &p.id)?;
    }
    g.reread(&ctx.core);
    ctx.out.json(&serde_json::json!({ "deleted": p.id }));
    ctx.out.note(format!("Moved {} to {}.", p.name, g.data_dir(&ctx.core).join("deleted-profiles").display()));
    Ok(())
}

fn switch(ctx: &Ctx, g: &dyn Game, which: &str) -> Done {
    let p = ctx.profile(g, Some(which))?;
    let written = g.switch_profile(&ctx.core, &p.id)?;
    ctx.out.json(&serde_json::json!({ "active": p.id, "wrote": written }));
    ctx.out.note(format!("{} now uses {}.", g.def().name, p.name));
    if let Some(w) = written {
        ctx.out.note(format!("Wrote its mod list to {w}."));
    }
    Ok(())
}

fn export(ctx: &Ctx, g: &dyn Game, which: Option<&str>, out: Option<&Path>) -> Done {
    let p = ctx.profile(g, which)?;
    let game = GameId::from(g.def().id);
    if g.def().id == "rimworld" {
        match out {
            Some(path) => {
                rimworld::export_profile_file(&ctx.core, p.id.clone(), path.display().to_string())?;
                ctx.out.json(&serde_json::json!({ "file": path }));
                ctx.out.note(format!("Wrote {}.", path.display()));
            }
            None => {
                let code = rimworld::export_profile_code(&ctx.core, p.id.clone())?;
                ctx.out.json(&serde_json::json!({ "code": code }));
                ctx.out.line(code);
            }
        }
        return Ok(());
    }
    if g.bepinex(&ctx.core).is_some() {
        let path = out.map(Path::to_path_buf).unwrap_or_else(|| format!("{}.r2z", safe_name(&p.name)).into());
        let count = bepinex::export_r2z(&ctx.core, game, p.id.clone(), path.display().to_string())?;
        ctx.out.json(&serde_json::json!({ "file": path, "mods": count }));
        ctx.out.note(format!("Wrote {} with {}.", path.display(), crate::out::mods(count)));
        return Ok(());
    }
    Err(Fail::Error(format!("Strata does not export {} profiles.", g.def().name)))
}

fn safe_name(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect::<String>().trim().to_string()
}

fn import(ctx: &Ctx, g: &dyn Game, from: &str, name: Option<&str>) -> Done {
    let path = Path::new(from);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let game = GameId::from(g.def().id);
    let made: ProfileSummary = if g.def().id == "rimworld" {
        let workshop = from.contains("steamcommunity.com") || (!from.is_empty() && from.bytes().all(|b| b.is_ascii_digit()));
        let kind = if path.is_file() { "file" } else if workshop { "collection" } else { "code" };
        let value = if kind == "file" { std::fs::canonicalize(path).map(|p| p.display().to_string()).unwrap_or_else(|_| from.to_string()) } else { from.to_string() };
        ctx.prepare(g);
        let change = rimworld::import_profile(&ctx.core, ImportRequest { kind: kind.into(), value, name: name.map(str::to_string), isolated: false })?;
        ctx.profile(g, Some(&change.profile.header.id))?
    } else if g.bepinex(&ctx.core).is_some() {
        let name = name.map(str::to_string).or(stem.filter(|_| path.exists())).unwrap_or_else(|| "Imported".into());
        ctx.prepare(g);
        let id = if path.is_dir() {
            bepinex::import_folder(&ctx.core, game, from.to_string(), name)?.profile.header.id
        } else {
            let imported = if path.is_file() { bepinex::import_r2z(&ctx.core, game, from.to_string(), name)? } else { bepinex::import_code(&ctx.core, game, from.trim().to_string(), name)? };
            ctx.host.clear();
            for p in &imported.problems {
                ctx.out.warn(p);
            }
            imported.view.profile.header.id
        };
        ctx.profile(g, Some(&id))?
    } else {
        return Err(Fail::Error(format!("Strata does not import {} profiles.", g.def().name)));
    };
    ctx.host.clear();
    ctx.out.json(&made);
    ctx.out.line(&made.id);
    ctx.out.note(format!("Made the profile {} with {}.", made.name, crate::out::mods(made.mod_count)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_pairs() {
        let v = options(&["isolated=true".into(), "setup.version=1.21.1".into(), "setup.loader=fabric".into(), "n=3".into()]).unwrap();
        assert_eq!(v, serde_json::json!({ "isolated": true, "setup": { "version": "1.21.1", "loader": "fabric" }, "n": 3 }));
        assert!(matches!(options(&["novalue".into()]), Err(Fail::Usage(_))));
    }
}
