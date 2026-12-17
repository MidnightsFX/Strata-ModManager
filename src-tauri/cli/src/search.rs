use crate::args::{InfoArgs, SearchArgs, SortBy};
use crate::modarg::{self, ModArg};
use crate::out::{count, date, table, Done, Fail};
use crate::Ctx;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;
use strata_core::common::game::{source_name, Game};
use strata_core::common::mods::ModsOps;
use strata_core::sources::search::Sort;
use strata_core::sources::{Doc, ModSource, SearchQuery, SourceMod, SourceVersion};

/// A mod as its source describes it, and the version a `@version` picked.
pub struct Found {
    pub source: Arc<dyn ModSource>,
    pub m: SourceMod,
    pub version: Option<SourceVersion>,
}

impl Found {
    /// What `ModsOps::plan` takes: the newest version unless one was picked.
    pub fn request(&self, arg: &ModArg) -> strata_core::sources::resolve::Request {
        strata_core::sources::resolve::Request {
            source: self.m.fetch.source.clone(),
            full_name: self.m.fetch.id.clone(),
            version: self.version.as_ref().map(|v| v.id.clone()).or_else(|| arg.version.clone()),
        }
    }
}

fn source_list(sources: &[Arc<dyn ModSource>]) -> String {
    sources.iter().map(|s| s.id().to_string()).collect::<Vec<_>>().join(", ")
}

pub fn source(ctx: &Ctx, g: &dyn Game, id: &str) -> Result<Arc<dyn ModSource>, Fail> {
    let sources = g.sources(&ctx.core);
    if let Some(s) = sources.iter().find(|s| s.id().eq_ignore_ascii_case(id)) {
        return Ok(s.clone());
    }
    if g.sources_off(&ctx.core).iter().any(|o| o.eq_ignore_ascii_case(id)) {
        return Err(Fail::Error(format!("{} is turned off for {}. Turn it on with: strata-cli -g {} source enable {id}", source_name(id), g.def().name, g.def().id)));
    }
    Err(Fail::Usage(format!("{} has no source {id}. Its sources: {}.", g.def().name, source_list(&sources))))
}

/// Looks the mod up in its source, or with no source named, in the first of the game's sources
/// that has it.
pub fn find(ctx: &Ctx, g: &dyn Game, arg: &ModArg) -> Result<Found, Fail> {
    let def = g.def();
    if let Some(site) = &arg.site_game {
        let ours = match arg.source.as_deref() {
            Some("nexus") => def.nexus().map(|n| n.domain),
            _ => def.community,
        };
        if ours.is_some_and(|o| !o.eq_ignore_ascii_case(site)) {
            return Err(Fail::Usage(format!("That mod is for {site}, not {}.", def.name)));
        }
    }
    let candidates = match &arg.source {
        Some(s) => vec![source(ctx, g, s)?],
        None => g.sources(&ctx.core),
    };
    let mut errors = Vec::new();
    let mut found = None;
    for s in &candidates {
        match s.details(&arg.id) {
            Ok(Some(m)) => {
                found = Some((s.clone(), m));
                break;
            }
            Ok(None) => {}
            Err(e) => errors.push(format!("{}: {e}", source_name(s.id()))),
        }
    }
    let Some((source, m)) = found else {
        let where_ = match &arg.source {
            Some(s) => source_name(s).to_string(),
            None => format!("any of {}'s sources", def.name),
        };
        let mut msg = format!("No mod {} on {where_}.", arg.id);
        if !errors.is_empty() {
            msg.push_str(&format!(" ({})", errors.join("; ")));
        }
        return Err(Fail::Error(msg));
    };
    let version = match &arg.version {
        Some(v) if !m.versions.is_empty() => Some(
            m.versions
                .iter()
                .find(|x| x.id == *v || x.version.eq_ignore_ascii_case(v))
                .cloned()
                .ok_or_else(|| Fail::Error(format!("{} has no version {v}. Its newest: {}.", m.name, m.versions.iter().take(5).map(|x| x.version.as_str()).collect::<Vec<_>>().join(", "))))?,
        ),
        _ => None,
    };
    Ok(Found { source, m, version })
}

#[derive(Serialize)]
struct SourceResults {
    source: String,
    total: usize,
    mods: Vec<SourceMod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn search(ctx: &Ctx, a: SearchArgs) -> Done {
    let g = ctx.game()?;
    ctx.prepare(g);
    let sources = match &a.source {
        Some(s) => vec![source(ctx, g, s)?],
        None => g.sources(&ctx.core),
    };
    if sources.is_empty() {
        return Err(Fail::Error(format!("Every mod source of {} is turned off.", g.def().name)));
    }
    let limit = a.limit.clamp(1, 100);
    let q = SearchQuery {
        text: a.text.join(" "),
        sort: match a.sort {
            SortBy::Relevance => Sort::Relevance,
            SortBy::Downloads => Sort::Downloads,
            SortBy::Rating => Sort::Rating,
            SortBy::Updated => Sort::Updated,
            SortBy::Created => Sort::Created,
            SortBy::Name => Sort::Name,
        },
        categories: a.categories.clone(),
        game_version: a.game_version.clone(),
        loaders: a.loaders.clone(),
        kind: a.kind.clone(),
        offset: (a.page.max(1) - 1) * limit,
        limit,
        ..Default::default()
    };
    let have = if a.installed || a.not_installed { Some(installed_refs(ctx, g)?) } else { None };
    let mut results: Vec<SourceResults> = std::thread::scope(|scope| {
        let jobs: Vec<_> = sources.iter().map(|s| (s.id().to_string(), scope.spawn(|| s.search(&q)))).collect();
        jobs.into_iter()
            .map(|(source, job)| match job.join().unwrap_or_else(|_| Err("The search stopped.".into())) {
                Ok(p) => SourceResults { source, total: p.total, mods: p.mods.into_iter().take(limit).collect(), error: None },
                Err(e) => SourceResults { source, total: 0, mods: Vec::new(), error: Some(e) },
            })
            .collect()
    });
    if let Some(have) = &have {
        for r in &mut results {
            r.mods.retain(|m| have.contains(&key(&m.fetch.source, &m.fetch.id)) == a.installed);
        }
    }
    ctx.out.json(&results);
    if ctx.out.json {
        return Ok(());
    }
    let mut shown = 0;
    for r in &results {
        let name = source_name(&r.source);
        if let Some(e) = &r.error {
            ctx.out.warn(format!("{name}: {e}"));
            continue;
        }
        if r.mods.is_empty() {
            continue;
        }
        shown += r.mods.len();
        if results.len() > 1 {
            ctx.out.line(format!("\n{name}: {} found", r.total));
        }
        let rows: Vec<Vec<String>> = r
            .mods
            .iter()
            .map(|m| {
                let mut summary = m.summary.replace('\n', " ");
                if m.deprecated {
                    summary = format!("(deprecated) {summary}");
                }
                vec![
                    format!("{}:{}", m.fetch.source, m.fetch.id),
                    m.name.clone(),
                    m.version.clone().unwrap_or_default(),
                    m.downloads.map(count).unwrap_or_default(),
                    m.updated.map(date).unwrap_or_default(),
                    summary,
                ]
            })
            .collect();
        ctx.out.line(table(&["MOD", "NAME", "VERSION", "DOWNLOADS", "UPDATED", "SUMMARY"], &rows));
    }
    if shown == 0 {
        if results.iter().all(|r| r.error.is_some()) {
            return Err(Fail::Error("No source could be searched.".into()));
        }
        ctx.out.note("Nothing found.");
    } else if results.iter().any(|r| r.total > a.page * limit) {
        ctx.out.note(format!("More on --page {}.", a.page + 1));
    }
    Ok(())
}

fn key(source: &str, id: &str) -> String {
    format!("{}:{}", source.to_ascii_lowercase(), id.to_ascii_lowercase())
}

fn installed_refs(ctx: &Ctx, g: &dyn Game) -> Result<HashSet<String>, Fail> {
    let p = ctx.profile(g, None)?;
    let ops: &dyn ModsOps = crate::mods::ops(g)?;
    Ok(ops.scan(&ctx.core, &p.id)?.mods.iter().filter_map(|r| r.fetch.as_ref()).map(|f| key(&f.source, &f.id)).collect())
}

pub fn info(ctx: &Ctx, a: InfoArgs) -> Done {
    let g = ctx.game()?;
    ctx.prepare(g);
    let arg = modarg::parse(&a.name).map_err(Fail::Usage)?;
    let f = find(ctx, g, &arg)?;
    let m = &f.m;
    let shown = f.version.clone().or_else(|| m.versions.first().cloned());
    if a.readme || a.changelog {
        let doc = if a.readme { Doc::Readme } else { Doc::Changelog };
        let mut fetch = m.fetch.clone();
        fetch.version = shown.as_ref().map(|v| v.id.clone()).or(fetch.version);
        let what = if a.readme { "README" } else { "changelog" };
        let text = f.source.document(&fetch, doc)?.or_else(|| if a.readme { m.description.clone() } else { None });
        let Some(text) = text else { return Err(Fail::Error(format!("{} has no {what}.", m.name))) };
        ctx.out.json(&serde_json::json!({ what.to_ascii_lowercase(): text }));
        ctx.out.line(text);
        return Ok(());
    }
    ctx.out.json(m);
    if ctx.out.json {
        return Ok(());
    }
    let mut lines = vec![format!("{} ({}:{})", m.name, m.fetch.source, m.fetch.id)];
    let mut field = |k: &str, v: String| {
        if !v.is_empty() {
            lines.push(format!("  {k:<12}{v}"));
        }
    };
    field("by", m.authors.join(", "));
    field("version", shown.as_ref().map(|v| v.version.clone()).or_else(|| m.version.clone()).unwrap_or_default());
    field("updated", m.updated.map(date).unwrap_or_default());
    field("downloads", m.downloads.map(count).unwrap_or_default());
    field("size", m.size.map(crate::out::size).unwrap_or_default());
    field("categories", m.categories.join(", "));
    field("page", m.page.clone().or_else(|| m.website.clone()).unwrap_or_default());
    if let Some(v) = &shown {
        let names = |deps: &[strata_core::common::mods::Dependency]| deps.iter().map(|d| d.name.clone().unwrap_or_else(|| d.key.clone())).collect::<Vec<_>>().join(", ");
        field("needs", names(&v.dependencies));
        field("works with", names(&v.optional));
        field("clashes with", names(&v.incompatible));
    }
    if m.deprecated {
        field("note", "deprecated by its author".into());
    }
    ctx.out.line(lines.join("\n"));
    if !m.summary.is_empty() {
        ctx.out.line(format!("\n{}", m.summary));
    }
    if a.versions && !m.versions.is_empty() {
        let rows: Vec<Vec<String>> = m
            .versions
            .iter()
            .map(|v| {
                vec![
                    v.version.clone(),
                    if v.id == v.version { String::new() } else { v.id.clone() },
                    v.kind.clone().unwrap_or_default(),
                    if v.date > 0 { date(v.date) } else { String::new() },
                    v.downloads.map(count).unwrap_or_default(),
                    v.name.clone().unwrap_or_default(),
                ]
            })
            .collect();
        ctx.out.line(format!("\n{}", table(&["VERSION", "ID", "KIND", "DATE", "DOWNLOADS", "FILE"], &rows)));
    } else if m.versions.len() > 1 {
        ctx.out.note(format!("{} versions; list them with --versions.", m.versions.len()));
    }
    Ok(())
}
