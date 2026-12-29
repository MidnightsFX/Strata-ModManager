use crate::args::{ProfileCommand, ShareSettings};
use crate::out::{date, table, Done, Fail};
use crate::Ctx;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use strata_core::common::bepinex::commands as bepinex;
use strata_core::common::game::{Game, GameId};
use strata_core::common::mods::ModRef;
use strata_core::common::ops;
use strata_core::common::profiles::{self, NewProfile};
use strata_core::games::rimworld::commands::{self as rimworld, ImportRequest};
use strata_core::modpack::code::Shared;
use strata_core::modpack::ModpackOps;
use strata_core::sources::pending::Pending;
use strata_core::util::write_atomic;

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
        ProfileCommand::Share { profile, settings, out } => share(ctx, g, profile.as_deref(), settings, out.as_deref()),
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

fn packs(g: &dyn Game) -> Result<&dyn ModpackOps, Fail> {
    g.modpacks().ok_or_else(|| Fail::Error(format!("Strata does not share {} profiles.", g.def().name)))
}

/// How much text a Discord message holds.
const MESSAGE: usize = 2000;

fn share(ctx: &Ctx, g: &dyn Game, which: Option<&str>, settings: ShareSettings, out: Option<&Path>) -> Done {
    let p = ctx.profile(g, which)?;
    let packs = packs(g)?;
    let options = packs.share_options(&ctx.core, &p.id)?;
    let mut req = options.defaults(&p.id);
    match settings {
        ShareSettings::Changed => {}
        ShareSettings::None => req.files.clear(),
        ShareSettings::All => req.files = options.files.iter().filter(|f| f.unshareable.is_none() && !f.leftover).map(|f| f.path.clone()).collect(),
    }
    let shared = packs.share(&ctx.core, &req)?;
    match out {
        Some(path) => {
            write_atomic(path, &shared.to_file()?)?;
            ctx.out.json(&serde_json::json!({ "file": path }));
            ctx.out.note(format!("Wrote {}.", path.display()));
        }
        None => {
            let code = shared.to_code()?;
            ctx.out.json(&serde_json::json!({ "code": code }));
            ctx.out.line(&code);
            if code.len() > MESSAGE {
                ctx.out.note(format!("The code has {} characters and a Discord message holds {MESSAGE}. To send a file instead, add --out <name>.strata", code.len()));
            }
        }
    }
    let mut left_out: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for m in &options.mods {
        if let Some(why) = m.unshareable {
            left_out.entry(why).or_default().push(&m.name);
        }
    }
    for (why, names) in left_out {
        ctx.out.note(format!("Left out: {}. {why}", names.join(", ")));
    }
    let private: Vec<&str> = options.secrets.iter().filter(|s| req.files.contains(&s.path)).map(|s| s.key.as_str()).collect();
    if !private.is_empty() {
        ctx.out.note(format!("Left out because they look private: {}.", private.join(", ")));
    }
    let whole: Vec<&str> = options.files.iter().filter(|f| f.settings.is_none() && req.files.contains(&f.path)).map(|f| f.path.as_str()).collect();
    if !whole.is_empty() {
        ctx.out.warn(format!("These files went in whole, so look through them for passwords and tokens before you share: {}", whole.join(", ")));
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
            None => return share(ctx, g, Some(&p.id), ShareSettings::None, None),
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
    Err(Fail::Error(format!("Strata has no other program's format for {} profiles. To share one with Strata: strata-cli -g {} profile share", g.def().name, g.def().id)))
}

fn safe_name(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect::<String>().trim().to_string()
}

/// What an import could not install itself.
#[derive(Default)]
struct Left {
    problems: Vec<String>,
    pending: Vec<Pending>,
}

fn import(ctx: &Ctx, g: &dyn Game, from: &str, name: Option<&str>) -> Done {
    let mut piped = String::new();
    let from = if from == "-" {
        std::io::stdin().read_to_string(&mut piped).map_err(|e| Fail::Error(e.to_string()))?;
        piped.trim()
    } else {
        from
    };
    let path = Path::new(from);
    let (id, left) = if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("strata")) {
        import_shared(ctx, g, &Shared::open(path)?, name)?
    } else if !path.exists() && Shared::is_code(from) {
        import_shared(ctx, g, &Shared::from_code(from)?, name)?
    } else {
        import_other(ctx, g, from, name)?
    };
    ctx.host.clear();
    let made = ctx.profile(g, Some(&id))?;
    ctx.out.json(&made);
    ctx.out.line(&made.id);
    ctx.out.note(format!("Made the profile {} with {}.", made.name, crate::out::mods(made.mod_count)));
    for p in &left.problems {
        ctx.out.warn(p);
    }
    if !left.pending.is_empty() {
        let mut lines = vec!["These downloads only you can start, on the source's site:".to_string()];
        lines.extend(left.pending.iter().map(|p| format!("  {}: {}", p.name, p.page_url)));
        lines.push("Download them, then run this, which finds them in your Downloads folder:".into());
        let arg = |m: &ModRef| format!("{}:{}{}", m.source, m.id, m.version.as_ref().map(|v| format!("@{v}")).unwrap_or_default());
        let mods: Vec<String> = left.pending.iter().map(|p| arg(&p.mod_ref)).collect();
        lines.push(format!("  strata-cli -g {} -p {} install {}", g.def().id, made.id, mods.join(" ")));
        ctx.out.note(lines.join("\n"));
    }
    match (left.problems.is_empty(), left.pending.is_empty()) {
        (true, true) => Ok(()),
        (true, false) => Err(Fail::Needs(String::new())),
        (false, _) => Err(Fail::Partly(String::new())),
    }
}

fn import_shared(ctx: &Ctx, g: &dyn Game, shared: &Shared, name: Option<&str>) -> Result<(String, Left), Fail> {
    let packs = packs(g)?;
    let found = packs.read_code(&ctx.core, shared)?;
    if !found.missing_sources.is_empty() {
        let list: Vec<String> = found.missing_sources.iter().map(|s| format!("{} ({})", s.name, s.api_base)).collect();
        if !ctx.confirm(&format!("Some of its mods come from {}, which you do not have as a mod source. Add it?", list.join(", ")))? {
            return Err(Fail::Error("Nothing was imported.".into()));
        }
        bepinex::add_sources(&ctx.core, &GameId::from(g.def().id), &found.missing_sources)?;
    }
    ctx.prepare(g);
    let done = packs.import_code(&ctx.core, shared, name.map_or(found.name.as_str(), str::trim))?;
    Ok((done.profile, Left { problems: done.problems, pending: done.pending }))
}

fn import_other(ctx: &Ctx, g: &dyn Game, from: &str, name: Option<&str>) -> Result<(String, Left), Fail> {
    let path = Path::new(from);
    let game = GameId::from(g.def().id);
    if g.def().id == "rimworld" {
        let workshop = from.contains("steamcommunity.com") || (!from.is_empty() && from.bytes().all(|b| b.is_ascii_digit()));
        let kind = if path.is_file() { "file" } else if workshop { "collection" } else { "code" };
        let value = if kind == "file" { std::fs::canonicalize(path).map(|p| p.display().to_string()).unwrap_or_else(|_| from.to_string()) } else { from.to_string() };
        ctx.prepare(g);
        let change = rimworld::import_profile(&ctx.core, ImportRequest { kind: kind.into(), value, name: name.map(str::to_string), isolated: false })?;
        return Ok((change.profile.header.id, Left::default()));
    }
    if g.bepinex(&ctx.core).is_none() {
        return Err(Fail::Usage(format!("{from} is not a Strata profile code or .strata file.")));
    }
    let stem = path.file_stem().filter(|_| path.exists()).map(|s| s.to_string_lossy().to_string());
    let name = name.map(str::to_string).or(stem).unwrap_or_default();
    ctx.prepare(g);
    if path.is_dir() {
        return Ok((bepinex::import_folder(&ctx.core, game, from.to_string(), name)?.profile.header.id, Left::default()));
    }
    let imported = if path.is_file() { bepinex::import_r2z(&ctx.core, game, from.to_string(), name)? } else { bepinex::import_code(&ctx.core, game, from.trim().to_string(), name)? };
    Ok((imported.view.profile.header.id, Left { problems: imported.problems, pending: vec![] }))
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
