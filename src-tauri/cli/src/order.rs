use crate::args::SortArgs;
use crate::mods::issue_rows;
use crate::out::{mods, table, Done, Fail};
use crate::Ctx;
use serde::Serialize;
use std::collections::HashMap;
use strata_core::common::game::Game;
use strata_core::common::mods::{Issue, RuleSource};
use strata_core::common::order::SortResult;

#[derive(Serialize)]
struct Sorted<'a> {
    #[serde(flatten)]
    sort: &'a SortResult,
    saved: bool,
    issues: Vec<Issue>,
}

pub fn sort(ctx: &Ctx, g: &dyn Game, a: SortArgs) -> Done {
    let name = g.def().name;
    let order = g.load_order().ok_or_else(|| Fail::Usage(format!("{name}'s mods have no load order to sort.")))?;
    ctx.prepare(g);
    let p = ctx.profile(g, None)?;
    // LOOT opens a window of its own, which can wait for someone to close it, and puts the profile
    // into the game folder while it sorts: it runs only when asked for, and never as a dry run.
    let method = match (a.method.as_deref(), g.def().id) {
        (None, "skyrimse" | "skyrim") => Some("masters"),
        (m, _) => m,
    };
    if a.dry_run && method == Some("loot") {
        return Err(Fail::Usage("LOOT cannot sort as a dry run: it changes the game folder while it sorts. Try --method masters.".into()));
    }
    let keys = order.order(&ctx.core, &p.id)?;
    let r = order.sort(&ctx.core, &keys, method)?;
    let before: Vec<usize> = r.order.iter().map(|k| keys.iter().position(|o| o.eq_ignore_ascii_case(k)).unwrap_or(usize::MAX)).collect();
    let moved = moved(&before);
    let save = !a.dry_run && !moved.is_empty();
    if save {
        order.save_order(&ctx.core, &p.id, &r.order)?;
    }
    let issues = order.check(&ctx.core, &r.order)?;
    if ctx.out.json {
        ctx.out.json(&Sorted { sort: &r, saved: save, issues });
        return Ok(());
    }

    let names: HashMap<String, String> = g
        .mods()
        .and_then(|m| m.scan(&ctx.core, &p.id).ok())
        .map(|s| s.mods.into_iter().map(|m| (m.key.to_lowercase(), m.name)).collect())
        .unwrap_or_default();
    let label = |k: &str| names.get(&k.to_lowercase()).cloned().unwrap_or_else(|| k.to_string());
    let rows: Vec<Vec<String>> = moved.iter().map(|&to| vec![before[to].saturating_add(1).to_string(), (to + 1).to_string(), label(&r.order[to])]).collect();
    if !rows.is_empty() {
        ctx.out.line(table(&["FROM", "TO", "MOD"], &rows));
    }
    for rule in &r.ignored {
        let from = match rule.source {
            RuleSource::Community => "a community rule",
            RuleSource::Dependency => "a dependency",
            RuleSource::About => "the mod's own description",
            RuleSource::User => "your own rule",
            RuleSource::Builtin => "Strata's own rule",
        };
        ctx.out.warn(format!("Left out {from} that {} loads after {}: it contradicted stronger rules.", label(&rule.after), label(&rule.before)));
    }
    ctx.out.note(match (moved.len(), save) {
        (0, _) => format!("{} is already in order.", p.name),
        (n, true) => format!("Sorted {}: {} of {} moved.", p.name, mods(n), keys.len()),
        (n, false) => format!("Sorting {} would move {} of {}.", p.name, mods(n), keys.len()),
    });
    if !issues.is_empty() {
        ctx.out.line(table(&["LEVEL", "MOD", "PROBLEM"], &issue_rows(&issues)));
    }
    Ok(())
}

/// The positions in the new order of the mods that moved: all but the longest run of mods that
/// kept their order. `before[i]` is where the mod now at `i` was.
fn moved(before: &[usize]) -> Vec<usize> {
    // Longest increasing subsequence, by patience sorting.
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; before.len()];
    for (i, &b) in before.iter().enumerate() {
        let at = tails.partition_point(|&t| before[t] < b);
        if at > 0 {
            prev[i] = tails[at - 1];
        }
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut kept = vec![false; before.len()];
    let mut i = tails.last().copied().unwrap_or(usize::MAX);
    while i != usize::MAX {
        kept[i] = true;
        i = prev[i];
    }
    (0..before.len()).filter(|&i| !kept[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn only_the_mods_that_moved() {
        assert!(moved(&[0, 1, 2]).is_empty());
        // The last mod went to the front: everything else only shifted.
        assert_eq!(moved(&[3, 0, 1, 2]), vec![0]);
        assert_eq!(moved(&[1, 0]), vec![0]);
        assert_eq!(moved(&[0, 4, 1, 2, 3, 5]), vec![1]);
    }
}
