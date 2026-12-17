use crate::args::{DownloadArgs, Fomod, InstallArgs, ListArgs, ModsArgs, UpdateArgs};
use crate::host::Installers;
use crate::modarg::{self, ModArg};
use crate::out::{size, table, Done, Fail};
use crate::search::{find, source};
use crate::Ctx;
use serde::Serialize;
use std::path::{Path, PathBuf};
use strata_core::common::bepinex::commands as bepinex;
use strata_core::common::game::{Game, GameId};
use strata_core::common::mods::{InstallResult, Issue, ModRow, ModsOps, Scan};
use strata_core::common::Severity;
use strata_core::sources::pending::{self, Pending};
use strata_core::sources::resolve::{Plan, Reason};
use strata_core::sources::{nexus, Acquire};

pub fn ops(g: &dyn Game) -> Result<&dyn ModsOps, Fail> {
    g.mods().ok_or_else(|| Fail::Error(format!("Strata does not install {} mods into profiles.", g.def().name)))
}

pub fn issue_rows(issues: &[Issue]) -> Vec<Vec<String>> {
    issues
        .iter()
        .map(|i| {
            let level = match i.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "info",
            };
            vec![level.into(), i.key.clone().unwrap_or_default(), i.message.clone()]
        })
        .collect()
}

fn from(r: &ModRow) -> String {
    match &r.fetch {
        Some(f) => format!("{}:{}", f.source, f.id),
        None => r.key.clone(),
    }
}

pub fn list(ctx: &Ctx, a: ListArgs) -> Done {
    let g = ctx.game()?;
    let p = ctx.profile(g, None)?;
    let ops = ops(g)?;
    if a.updates {
        ctx.prepare(g);
        let plan = ops.plan_updates(&ctx.core, &p.id, None)?;
        ctx.out.json(&plan);
        if plan.items.is_empty() && plan.pending.is_empty() {
            ctx.out.note(format!("Every mod in {} is up to date.", p.name));
        } else {
            show_plan(ctx, &plan);
        }
        return Ok(());
    }
    let scan = ops.scan(&ctx.core, &p.id)?;
    if a.issues {
        ctx.out.json(&scan.issues);
        if scan.issues.is_empty() {
            ctx.out.note(format!("{} has no problems Strata knows of.", p.name));
        }
        if !scan.issues.is_empty() {
            ctx.out.line(table(&["LEVEL", "MOD", "PROBLEM"], &issue_rows(&scan.issues)));
        }
        return Ok(());
    }
    let mods: Vec<&ModRow> = scan.mods.iter().filter(|m| m.enabled || !a.on).collect();
    if ctx.out.json {
        let mut scan = scan.clone();
        scan.mods.retain(|m| m.enabled || !a.on);
        ctx.out.json(&scan);
        return Ok(());
    }
    let rows: Vec<Vec<String>> = mods
        .iter()
        .map(|m| {
            let mut name = m.name.clone();
            if m.problem.is_some() {
                name.push_str(" (!)");
            }
            let version = match (&m.version, &m.latest) {
                (Some(v), Some(l)) if l != v => format!("{v} → {l}"),
                (v, _) => v.clone().unwrap_or_default(),
            };
            vec![if m.enabled { "on" } else { "off" }.into(), name, version, from(m)]
        })
        .collect();
    if rows.is_empty() {
        ctx.out.note(format!("{} has no mods.", p.name));
    } else {
        ctx.out.line(table(&["", "NAME", "VERSION", "FROM"], &rows));
        let on = scan.mods.iter().filter(|m| m.enabled).count();
        ctx.out.note(format!("{}, {on} on, in {}.", crate::out::mods(scan.mods.len()), p.name));
    }
    if !scan.issues.is_empty() {
        let n = scan.issues.len();
        ctx.out.note(format!("{n} problem{}: strata-cli list --issues", if n == 1 { "" } else { "s" }));
    }
    Ok(())
}

/// The installed mod `arg` names: by key, `source:id`, name, or package.
pub fn installed<'a>(scan: &'a Scan, arg: &str) -> Result<&'a ModRow, Fail> {
    if let Some(r) = scan.mods.iter().find(|r| r.key == arg) {
        return Ok(r);
    }
    let parsed = modarg::parse(arg).ok();
    let by_ref = |r: &&ModRow| {
        let (Some(f), Some(a)) = (&r.fetch, &parsed) else { return false };
        a.source.as_deref().is_none_or(|s| s.eq_ignore_ascii_case(&f.source)) && a.id.eq_ignore_ascii_case(&f.id)
    };
    let mut hits: Vec<&ModRow> = scan.mods.iter().filter(by_ref).collect();
    if hits.is_empty() {
        hits = scan.mods.iter().filter(|r| r.key.eq_ignore_ascii_case(arg) || r.name.eq_ignore_ascii_case(arg) || r.package.eq_ignore_ascii_case(arg)).collect();
    }
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(Fail::Error(format!("The profile has no mod {arg}."))),
        _ => Err(Fail::Usage(format!("{arg} could be any of: {}. Name one by its key.", hits.iter().map(|r| r.key.as_str()).collect::<Vec<_>>().join(", ")))),
    }
}

fn keys(scan: &Scan, args: &[String]) -> Result<Vec<String>, Fail> {
    args.iter().map(|a| installed(scan, a).map(|r| r.key.clone())).collect()
}

fn show_plan(ctx: &Ctx, plan: &Plan) {
    if ctx.out.json {
        return;
    }
    if !plan.items.is_empty() {
        let rows: Vec<Vec<String>> = plan
            .items
            .iter()
            .map(|i| {
                let why = match i.reason {
                    Reason::Requested => "install",
                    Reason::Dependency => "needed",
                    Reason::Update => "update",
                };
                let version = match &i.replaces {
                    Some(old) => format!("{old} → {}", i.version),
                    None => i.version.clone(),
                };
                let size = if i.size > 0 { size(i.size) } else { String::new() };
                vec![why.into(), i.name.clone().unwrap_or_else(|| i.full_name.clone()), version, i.source.clone(), size]
            })
            .collect();
        ctx.out.line(table(&["", "MOD", "VERSION", "SOURCE", "SIZE"], &rows));
    }
    for m in &plan.missing {
        ctx.out.warn(format!("No source has {m}, which is needed."));
    }
    for p in &plan.pending {
        ctx.out.note(format!("Only you can download {}: {}", p.name, p.page_url));
    }
}

#[derive(Serialize)]
struct Installed<'a> {
    plan: &'a Plan,
    errors: Vec<String>,
    /// Downloads only the user can start, still to do.
    pending: Vec<Pending>,
}

fn carry_out(ctx: &Ctx, g: &dyn Game, profile: &str, plan: Plan, fomod: Fomod, dry_run: bool, done_note: &str) -> Done {
    let verb = if plan.items.iter().all(|i| i.reason == Reason::Update) { "Updated" } else { "Installed" };
    show_plan(ctx, &plan);
    if plan.items.is_empty() && plan.pending.is_empty() {
        ctx.out.json(&Installed { plan: &plan, errors: Vec::new(), pending: Vec::new() });
        if !plan.missing.is_empty() {
            return Err(Fail::Error(format!("Not found in any source: {}.", plan.missing.join(", "))));
        }
        ctx.out.note(done_note);
        return Ok(());
    }
    if dry_run {
        ctx.out.json(&Installed { plan: &plan, errors: Vec::new(), pending: plan.pending.clone() });
        return Ok(());
    }
    if (plan.items.len() > 1 || !plan.missing.is_empty()) && !ctx.confirm(&format!("Go ahead with these {} mods?", plan.items.len()))? {
        return Err(Fail::Error("Nothing was installed.".into()));
    }
    answer_installers(ctx, fomod);
    let ops = ops(g)?;
    let mut errors = Vec::new();
    let mut count = 0;
    if !plan.items.is_empty() {
        let r: InstallResult = match ops.install(&ctx.core, profile, &plan.items) {
            Ok(r) => r,
            Err(e) => {
                ctx.host.clear();
                unanswered(ctx)?;
                return Err(e.into());
            }
        };
        count += plan.items.len().saturating_sub(r.errors.len());
        errors.extend(r.errors);
    }
    let mut pending = Vec::new();
    if !plan.pending.is_empty() {
        let files = pending::downloads_dir().map(|d| pending::find(&d, &plan.pending)).unwrap_or_default();
        for (i, p) in plan.pending.iter().enumerate() {
            match files.get(i).cloned().flatten() {
                Some(file) => {
                    ctx.out.note(format!("Installing {} from {}", p.name, file.display()));
                    match ops.install_file(&ctx.core, profile, &p.mod_ref, &file) {
                        Ok(r) if r.errors.is_empty() => count += 1,
                        Ok(r) => errors.extend(r.errors),
                        Err(e) => errors.push(format!("{}: {e}", p.name)),
                    }
                }
                None => pending.push(p.clone()),
            }
        }
    }
    ctx.host.clear();
    ctx.out.json(&Installed { plan: &plan, errors: errors.clone(), pending: pending.clone() });
    if count > 0 {
        ctx.out.note(format!("{verb} {}.", crate::out::mods(count)));
    }
    for e in &errors {
        ctx.out.warn(e);
    }
    if !pending.is_empty() {
        let mut lines = vec!["These downloads only you can start, on the source's site:".to_string()];
        for p in &pending {
            lines.push(format!("  {}: {}", p.name, p.page_url));
        }
        lines.push("Download them, then run the same command again: Strata finds them in your Downloads folder.".into());
        if pending.iter().any(|p| p.mod_ref.source == strata_core::common::mods::NEXUS) {
            lines.push("On Nexus Mods, \"Mod Manager Download\" gives an nxm:// link you can pass to strata-cli install instead.".into());
        }
        ctx.out.note(lines.join("\n"));
    }
    unanswered(ctx)?;
    match (errors.is_empty(), count > 0, pending.is_empty()) {
        (true, _, true) => Ok(()),
        (true, _, false) => Err(Fail::Needs(String::new())),
        (false, true, _) => Err(Fail::Partly(String::new())),
        (false, false, _) => Err(Fail::Error("Nothing was installed.".into())),
    }
}

pub fn install(ctx: &Ctx, g: &dyn Game, a: InstallArgs) -> Done {
    let p = ctx.profile(g, None)?;
    if let Some(file) = &a.file {
        return install_file(ctx, g, &p.id, file, a.as_mod.as_deref(), a.fomod);
    }
    ctx.prepare(g);
    let ops = ops(g)?;
    let mut requests = Vec::new();
    for raw in &a.mods {
        let arg = modarg::parse(raw).map_err(Fail::Usage)?;
        if let Some(link) = &arg.nxm {
            if a.dry_run {
                ctx.out.line(format!("install  nexus:{}@{} from its link", arg.id, arg.version.as_deref().unwrap_or_default()));
            } else {
                install_nxm(ctx, g, &p.id, &arg, link, a.fomod)?;
            }
            continue;
        }
        let found = find(ctx, g, &arg)?;
        requests.push(found.request(&arg));
    }
    if requests.is_empty() {
        return Ok(());
    }
    let mut plan = ops.plan(&ctx.core, &p.id, &requests)?;
    if a.no_deps {
        plan.items.retain(|i| i.reason != Reason::Dependency);
        plan.missing.clear();
        plan.pending.retain(|x| requests.iter().any(|r| r.source == x.mod_ref.source && r.full_name == x.mod_ref.id));
    }
    carry_out(ctx, g, &p.id, plan, a.fomod, a.dry_run, "Already installed.")
}

fn install_file(ctx: &Ctx, g: &dyn Game, profile: &str, file: &Path, as_mod: Option<&str>, fomod: Fomod) -> Done {
    if !file.is_file() {
        return Err(Fail::Usage(format!("No such file: {}", file.display())));
    }
    let shown = file.display().to_string();
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    answer_installers(ctx, fomod);
    let r = match as_mod {
        Some(m) => {
            let arg = modarg::parse(m).map_err(Fail::Usage)?;
            ctx.prepare(g);
            let found = find(ctx, g, &arg)?;
            let mut fetch = found.m.fetch.clone();
            fetch.version = found.version.as_ref().map(|v| v.id.clone()).or(arg.version.clone());
            ops(g)?.install_file(&ctx.core, profile, &fetch, &file)
        }
        None => match g.deploy(&ctx.core) {
            Some(d) => d.install_file(&ctx.core, profile, &file),
            None => return Err(Fail::Usage(format!("Name the mod the file is with --as <mod>, so Strata knows where it came from (for example --as {}).", example(g)))),
        },
    };
    finish_one(ctx, r, &shown)
}

fn answer_installers(ctx: &Ctx, fomod: Fomod) {
    ctx.host.installers(match fomod {
        Fomod::Defaults => Installers::Defaults,
        Fomod::Ask if ctx.interactive => Installers::Ask,
        Fomod::Ask => Installers::Cancel,
    });
}

/// Stops with exit code 3 when an installer had questions nobody was there to answer.
fn unanswered(ctx: &Ctx) -> Done {
    let names = ctx.host.take_unanswered();
    if names.is_empty() {
        return Ok(());
    }
    Err(Fail::Needs(format!(
        "{} {} an installer with choices. Run again on a terminal to choose, or pass --fomod defaults to take the installer's own choices.",
        names.join(", "),
        if names.len() == 1 { "has" } else { "have" }
    )))
}

fn example(g: &dyn Game) -> &'static str {
    if g.def().nexus().is_some() {
        "nexus:266@4321"
    } else if g.def().workshop().is_some() {
        "workshop:2009463077"
    } else {
        "modrinth:sodium"
    }
}

fn finish_one(ctx: &Ctx, r: strata_core::util::Res<InstallResult>, what: &str) -> Done {
    ctx.host.clear();
    unanswered(ctx)?;
    let r = r?;
    ctx.out.json(&serde_json::json!({ "errors": r.errors }));
    if r.errors.is_empty() {
        ctx.out.note(format!("Installed {what}."));
        Ok(())
    } else {
        Err(Fail::Error(r.errors.join("\n")))
    }
}

fn install_nxm(ctx: &Ctx, g: &dyn Game, profile: &str, arg: &ModArg, link: &str, fomod: Fomod) -> Done {
    let l = nexus::parse_nxm(link)?;
    let ours = g.def().nexus().ok_or_else(|| Fail::Error(format!("{} has no mods on Nexus Mods.", g.def().name)))?;
    if l.game != ours.domain {
        return Err(Fail::Usage(format!("That link is for {}, not {}.", l.game, g.def().name)));
    }
    source(ctx, g, "nexus")?;
    answer_installers(ctx, fomod);
    let r = match (g.deploy(&ctx.core), g.bepinex(&ctx.core)) {
        (Some(d), _) => d.nexus_install(&ctx.core, profile, l.mod_id, l.file_id, Some(link)),
        (None, Some(_)) => bepinex::nexus_install(&ctx.core, GameId::from(g.def().id), profile.to_string(), l.mod_id, l.file_id, Some(link.to_string())),
        _ => return Err(Fail::Error(format!("Strata does not install {} mods from Nexus Mods links.", g.def().name))),
    };
    finish_one(ctx, r, &format!("nexus:{}@{}", arg.id, l.file_id))
}

pub fn update(ctx: &Ctx, g: &dyn Game, a: UpdateArgs) -> Done {
    let p = ctx.profile(g, None)?;
    let ops = ops(g)?;
    ctx.prepare(g);
    let keys = if a.mods.is_empty() { None } else { Some(keys(&ops.scan(&ctx.core, &p.id)?, &a.mods)?) };
    let plan = ops.plan_updates(&ctx.core, &p.id, keys.as_deref())?;
    carry_out(ctx, g, &p.id, plan, a.fomod, a.dry_run, "Everything is up to date.")
}

pub fn remove(ctx: &Ctx, g: &dyn Game, a: ModsArgs) -> Done {
    let p = ctx.profile(g, None)?;
    let ops = ops(g)?;
    let scan = ops.scan(&ctx.core, &p.id)?;
    let keys = keys(&scan, &a.mods)?;
    let names: Vec<&str> = keys.iter().filter_map(|k| scan.mods.iter().find(|m| &m.key == k)).map(|m| m.name.as_str()).collect();
    if !ctx.confirm(&format!("Remove {} from {}?", names.join(", "), p.name))? {
        return Err(Fail::Error("Nothing was removed.".into()));
    }
    let scan = ops.remove(&ctx.core, &p.id, &keys)?;
    ctx.out.json(&scan);
    ctx.out.note(format!("Removed {}.", names.join(", ")));
    Ok(())
}

pub fn set_enabled(ctx: &Ctx, g: &dyn Game, a: ModsArgs, on: bool) -> Done {
    let p = ctx.profile(g, None)?;
    let ops = ops(g)?;
    let scan = ops.scan(&ctx.core, &p.id)?;
    let keys = keys(&scan, &a.mods)?;
    let scan = ops.set_enabled(&ctx.core, &p.id, &keys, on)?;
    ctx.out.json(&scan);
    let names: Vec<&str> = keys.iter().filter_map(|k| scan.mods.iter().find(|m| &m.key == k)).map(|m| m.name.as_str()).collect();
    ctx.out.note(format!("Turned {} {}.", if on { "on" } else { "off" }, names.join(", ")));
    Ok(())
}

#[derive(Serialize)]
struct Downloaded {
    r#mod: String,
    path: Option<String>,
    error: Option<String>,
}

pub fn download(ctx: &Ctx, a: DownloadArgs) -> Done {
    let g = ctx.game()?;
    ctx.prepare(g);
    std::fs::create_dir_all(&a.to).map_err(|e| format!("Could not create {}: {e}", a.to.display()))?;
    let mut results = Vec::new();
    let mut needs_user = false;
    for raw in &a.mods {
        let arg = modarg::parse(raw).map_err(Fail::Usage)?;
        let got = download_one(ctx, g, &arg, &a.to);
        if let Err(Fail::Needs(_)) = &got {
            needs_user = true;
        }
        match got {
            Ok(path) => {
                ctx.out.note(format!("Downloaded {}", path.display()));
                results.push(Downloaded { r#mod: raw.clone(), path: Some(path.display().to_string()), error: None });
            }
            Err(f) => {
                ctx.out.warn(format!("{raw}: {}", f.message()));
                results.push(Downloaded { r#mod: raw.clone(), path: None, error: Some(f.message().to_string()) });
            }
        }
    }
    ctx.host.clear();
    ctx.out.json(&results);
    let failed = results.iter().filter(|r| r.error.is_some()).count();
    match failed {
        0 => Ok(()),
        _ if needs_user && failed == results.len() => Err(Fail::Needs(String::new())),
        n if n < results.len() => Err(Fail::Partly(String::new())),
        _ => Err(Fail::Error(String::new())),
    }
}

fn download_one(ctx: &Ctx, g: &dyn Game, arg: &ModArg, to: &Path) -> Result<PathBuf, Fail> {
    let found = find(ctx, g, arg)?;
    let mut fetch = found.m.fetch.clone();
    fetch.version = found.version.as_ref().map(|v| v.id.clone()).or(arg.version.clone()).or_else(|| found.m.versions.first().map(|v| v.id.clone()));
    let label = format!("{}:{}", fetch.source, fetch.id);
    let link = arg.nxm.as_deref().map(nexus::parse_nxm).transpose()?;
    let acquired = match (&link, g.def().nexus()) {
        (Some(l), Some(n)) => Acquire::Download { url: nexus::download_url(&nexus::load_key(ctx.core.root_dir()).ok_or("Save your Nexus Mods API key first: strata-cli auth nexus")?, n.domain, l.mod_id, l.file_id, Some(l))? },
        _ => found.source.acquire(&fetch)?,
    };
    match acquired {
        Acquire::Download { url } => {
            let version = found.version.as_ref().map(|v| v.version.clone()).or(fetch.version.clone()).unwrap_or_default();
            let name = file_name(&url).unwrap_or_else(|| format!("{}-{version}.zip", fetch.id.replace(['/', '\\', ':'], "_")));
            let dest = to.join(name);
            strata_core::net::download(&url, &dest, |done, total| ctx.host.bytes(&label, &label, done, total))?;
            ctx.host.done(&label);
            Ok(dest)
        }
        Acquire::Steam { app, item } => {
            let shared = ctx.core.state::<strata_core::settings::Shared>();
            let exe = shared.steamcmd_exe();
            if !exe.is_file() {
                return Err(Fail::Error("Workshop items download through SteamCMD, which is not set up: strata-cli steamcmd setup".into()));
            }
            let lines = strata_core::steam::steamcmd::emit_lines(&ctx.core);
            let outcome = strata_core::steam::steamcmd::download(&exe, app, std::slice::from_ref(&item), |d| d.is_dir(), lines)?;
            if let Some(o) = outcome.iter().find(|o| !o.ok) {
                return Err(Fail::Error(o.message.clone()));
            }
            let from = strata_core::steam::steamcmd::content_dir(&exe, app).join(&item);
            let dest = to.join(&item);
            strata_core::files::copy_tree(&from, &dest)?;
            Ok(dest)
        }
        Acquire::Pending(p) => Err(Fail::Needs(format!(
            "Only you can download this, on its page: {}{}",
            p.page_url,
            if p.mod_ref.source == strata_core::common::mods::NEXUS { " (its \"Mod Manager Download\" button gives an nxm:// link strata-cli can download from)" } else { "" }
        ))),
    }
}

fn file_name(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let last = u.path_segments()?.rfind(|s| !s.is_empty())?;
    let name = url::form_urlencoded::parse(format!("x={last}").as_bytes()).next()?.1.to_string();
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && ext.bytes().any(|b| b.is_ascii_alphabetic()) && !name.contains(['/', '\\'])).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_names() {
        assert_eq!(file_name("https://cdn.example.org/files/My%20Mod-1.2.zip?token=x").as_deref(), Some("My Mod-1.2.zip"));
        assert_eq!(file_name("https://thunderstore.io/package/download/A/B/1.0.0/"), None);
        assert_eq!(file_name("https://example.org/f/pack.7z").as_deref(), Some("pack.7z"));
    }
}
