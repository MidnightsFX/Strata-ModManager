//! Load order: builds "A loads before B" edges from every rule source and sorts by them.
//!
//! Mods are grouped into tiers like RimSort does: tier 0 holds the base game, its expansions,
//! Harmony and Prepatcher; tier 1 holds frameworks that should load early; tier 3 holds mods
//! whose rules say they load last. Everything that must load before a tier 0/1 mod joins its
//! tier, and everything that must load after a tier 3 mod joins tier 3.
//!
//! The sort is a topological sort that always takes the best ready mod next: lowest tier first,
//! then by name ([`SortMethod::Alphabetical`]) or by current position ([`SortMethod::KeepOrder`]).
//! When rules contradict each other, the weakest rule in the loop is dropped and reported
//! instead of the sort failing.

use crate::games::rimworld::model::{Catalog, ModInfo};
use crate::games::rimworld::game::OFFICIAL_IDS;
use crate::games::rimworld::rules::Rules;
use crate::games::rimworld::settings::SortMethod;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub const TIER_ZERO: [&str; 3] = ["zetrith.prepatcher", "brrainz.harmony", "brrainz.visualexceptions"];

/// Frameworks that other mods patch, so they belong near the top (list from RimSort).
pub const TIER_ONE: [&str; 13] = [
    "adaptive.storage.framework",
    "aoba.framework",
    "aoba.exosuit.framework",
    "ebsg.framework",
    "imranfish.xmlextensions",
    "thesepeople.ritualattachableoutcomes",
    "ohno.asf.ab.local",
    "oskarpotocki.vanillafactionsexpanded.core",
    "owlchemist.cherrypicker",
    "redmattis.betterprerequisites",
    "smashphil.vehicleframework",
    "unlimitedhugs.hugslib",
    "vanillaexpanded.backgrounds",
];

/// Where a rule came from. Later variants are stronger and win when rules conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RuleSource {
    Community,
    Dependency,
    About,
    User,
    Builtin,
}

#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub before: usize,
    pub after: usize,
    pub source: RuleSource,
}

/// The key used for rule lookups: the package id without the game's `_steam` suffix.
pub fn rule_key<'a>(id: &'a str, m: Option<&'a ModInfo>) -> std::borrow::Cow<'a, str> {
    match m {
        Some(m) if m.id != m.package_id.to_lowercase() => std::borrow::Cow::Owned(m.package_id.to_lowercase()),
        _ => std::borrow::Cow::Borrowed(id),
    }
}

/// Maps package ids to positions in `ids`, also answering for the `_steam` variant.
pub struct Positions<'a> {
    map: HashMap<&'a str, usize>,
}

impl<'a> Positions<'a> {
    pub fn new(ids: &'a [String]) -> Self {
        let mut map = HashMap::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            map.entry(id.as_str()).or_insert(i);
        }
        Positions { map }
    }

    pub fn get(&self, id: &str) -> Option<usize> {
        self.map.get(id).copied().or_else(|| self.map.get(format!("{id}_steam").as_str()).copied())
    }
}

/// Every ordering rule that applies between the mods in `ids`, strongest source kept per pair.
pub fn build_edges(ids: &[String], catalog: &Catalog, rules: &Rules) -> Vec<Edge> {
    let pos = Positions::new(ids);
    let mut best: HashMap<(usize, usize), RuleSource> = HashMap::new();
    let mut add = |before: Option<usize>, after: Option<usize>, source: RuleSource| {
        if let (Some(b), Some(a)) = (before, after) {
            if a != b {
                let e = best.entry((b, a)).or_insert(source);
                if source > *e {
                    *e = source;
                }
            }
        }
    };

    for (i, id) in ids.iter().enumerate() {
        let m = catalog.get(id);
        if let Some(m) = m {
            for d in &m.dependencies {
                let found = std::iter::once(&d.id).chain(d.alternatives.iter()).find_map(|c| pos.get(c));
                add(found, Some(i), RuleSource::Dependency);
            }
            for x in &m.load_after {
                add(pos.get(x), Some(i), RuleSource::About);
            }
            for x in &m.load_before {
                add(Some(i), pos.get(x), RuleSource::About);
            }
        }
        let key = rule_key(id, m);
        for (rule, source) in [(rules.community(&key), RuleSource::Community), (rules.user.get(key.as_ref()), RuleSource::User)] {
            if let Some(r) = rule {
                for x in &r.load_after {
                    add(pos.get(x), Some(i), source);
                }
                for x in &r.load_before {
                    add(Some(i), pos.get(x), source);
                }
            }
        }
    }

    // The base game and its expansions load in release order.
    let official: Vec<usize> = OFFICIAL_IDS.iter().filter_map(|id| pos.get(id)).collect();
    for w in official.windows(2) {
        add(Some(w[0]), Some(w[1]), RuleSource::Builtin);
    }

    let mut edges: Vec<Edge> = best.into_iter().map(|((before, after), source)| Edge { before, after, source }).collect();
    edges.sort_by_key(|e| (e.before, e.after));
    edges
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredRule {
    pub before: String,
    pub after: String,
    pub source: RuleSource,
    /// The loop the rule was part of, in load order.
    pub cycle: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortResult {
    pub order: Vec<String>,
    /// How many mods ended up in a different position.
    pub moved: usize,
    pub ignored: Vec<IgnoredRule>,
}

fn tiers(ids: &[String], catalog: &Catalog, rules: &Rules, edges: &[Edge]) -> Vec<u8> {
    let n = ids.len();
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in edges {
        preds[e.after].push(e.before);
        succs[e.before].push(e.after);
    }
    let flag = |i: usize, pick: fn(&crate::games::rimworld::rules::Rule) -> bool| -> bool {
        let key = rule_key(&ids[i], catalog.get(&ids[i]));
        rules.community(&key).is_some_and(pick) || rules.user.get(key.as_ref()).is_some_and(pick)
    };
    let spread = |seeds: Vec<usize>, next: &Vec<Vec<usize>>, tier: &mut Vec<u8>, value: u8| {
        let mut stack = seeds;
        let mut seen = HashSet::new();
        while let Some(i) = stack.pop() {
            if !seen.insert(i) || tier[i] != 2 {
                continue;
            }
            tier[i] = value;
            stack.extend(next[i].iter().copied());
        }
    };

    let mut tier = vec![2u8; n];
    let base = |i: &usize| {
        let key = rule_key(&ids[*i], catalog.get(&ids[*i]));
        (key.into_owned(), *i)
    };
    let keyed: Vec<(String, usize)> = (0..n).map(|i| base(&i)).collect();
    let zero: Vec<usize> = keyed
        .iter()
        .filter(|(k, _)| TIER_ZERO.contains(&k.as_str()) || OFFICIAL_IDS.contains(&k.as_str()))
        .map(|(_, i)| *i)
        .collect();
    spread(zero, &preds, &mut tier, 0);
    let one: Vec<usize> = keyed
        .iter()
        .filter(|(k, i)| TIER_ONE.contains(&k.as_str()) || flag(*i, |r| r.load_top))
        .map(|(_, i)| *i)
        .collect();
    spread(one, &preds, &mut tier, 1);
    let three: Vec<usize> = (0..n).filter(|i| flag(*i, |r| r.load_bottom)).collect();
    spread(three, &succs, &mut tier, 3);
    tier
}

pub fn sort(ids: &[String], catalog: &Catalog, rules: &Rules, method: SortMethod) -> SortResult {
    // Drop repeats; the first occurrence wins.
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids.iter().filter(|id| seen.insert(id.as_str())).cloned().collect();
    let n = ids.len();
    let edges = build_edges(&ids, catalog, rules);
    let tier = tiers(&ids, catalog, rules, &edges);

    let mut indeg = vec![0usize; n];
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, e) in edges.iter().enumerate() {
        indeg[e.after] += 1;
        out_edges[e.before].push(k);
        in_edges[e.after].push(k);
    }

    let names: Vec<String> = ids
        .iter()
        .map(|id| catalog.get(id).map(|m| m.name.to_lowercase()).unwrap_or_else(|| id.clone()))
        .collect();
    // Keep-order mode moves only what rules require, so the tier preferences do not apply.
    let key = |i: usize| -> Reverse<(u8, String, usize)> {
        match method {
            SortMethod::Alphabetical => Reverse((tier[i], names[i].clone(), i)),
            SortMethod::KeepOrder => Reverse((0, String::new(), i)),
        }
    };

    let mut heap: BinaryHeap<Reverse<(u8, String, usize)>> = (0..n).filter(|i| indeg[*i] == 0).map(key).collect();
    let mut done = vec![false; n];
    let mut removed = vec![false; edges.len()];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    let mut ignored = Vec::new();

    while order.len() < n {
        if let Some(Reverse((_, _, i))) = heap.pop() {
            if done[i] {
                continue;
            }
            done[i] = true;
            order.push(i);
            for &k in &out_edges[i] {
                if removed[k] {
                    continue;
                }
                let a = edges[k].after;
                indeg[a] -= 1;
                if indeg[a] == 0 {
                    heap.push(key(a));
                }
            }
            continue;
        }

        // Everything left waits on something else that is left: there is a loop. Walk
        // backwards from the best remaining mod until a mod repeats, then drop the weakest rule.
        let start = (0..n).filter(|i| !done[*i]).min_by_key(|i| key(*i).0).unwrap();
        let mut path: Vec<usize> = Vec::new();
        let mut at: HashMap<usize, usize> = HashMap::new();
        let mut v = start;
        let cycle_edges = loop {
            at.insert(v, path.len());
            let k = in_edges[v]
                .iter()
                .copied()
                .find(|k| !removed[*k] && !done[edges[*k].before])
                .expect("a remaining mod with no remaining predecessor would be ready");
            path.push(k);
            let u = edges[k].before;
            if let Some(&p) = at.get(&u) {
                break path[p..].to_vec();
            }
            v = u;
        };
        let &weakest = cycle_edges.iter().min_by_key(|k| edges[**k].source).unwrap();
        removed[weakest] = true;
        let e = edges[weakest];
        indeg[e.after] -= 1;
        if indeg[e.after] == 0 {
            heap.push(key(e.after));
        }
        let mut cycle: Vec<String> = cycle_edges.iter().rev().map(|k| ids[edges[*k].before].clone()).collect();
        cycle.dedup();
        ignored.push(IgnoredRule { before: ids[e.before].clone(), after: ids[e.after].clone(), source: e.source, cycle });
    }

    let moved = n - longest_increasing_run(&order);
    SortResult { order: order.into_iter().map(|i| ids[i].clone()).collect(), moved, ignored }
}

/// Length of the longest subsequence that kept its relative order. The rest are the mods
/// that actually moved; counting shifted positions would count every mod below one move.
fn longest_increasing_run(seq: &[usize]) -> usize {
    let mut tails: Vec<usize> = Vec::new();
    for &x in seq {
        match tails.binary_search(&x) {
            Ok(_) => {}
            Err(p) if p == tails.len() => tails.push(x),
            Err(p) => tails[p] = x,
        }
    }
    tails.len()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::games::rimworld::model::{Dependency, ModSource};
    use crate::games::rimworld::rules::Rule;

    pub fn m(id: &str, name: &str) -> ModInfo {
        ModInfo {
            id: id.into(),
            package_id: id.into(),
            name: name.into(),
            authors: vec![],
            description: String::new(),
            url: None,
            mod_version: None,
            supported_versions: vec!["1.7".into()],
            supports_current: true,
            source: ModSource::Workshop,
            path: String::new(),
            folder: String::new(),
            workshop_id: None,
            preview: None,
            icon: None,
            dependencies: vec![],
            load_after: vec![],
            load_before: vec![],
            incompatible_with: vec![],
            time_updated: None,
            size: None,
            problem: None,
        }
    }

    pub fn dep(id: &str) -> Dependency {
        Dependency { id: id.into(), ..Default::default() }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn catalog() -> Catalog {
        let mut harmony = m("brrainz.harmony", "Harmony");
        harmony.load_before = vec!["ludeon.rimworld".into()];
        let mut core = m("ludeon.rimworld", "Core");
        core.source = ModSource::Core;
        let mut biotech = m("ludeon.rimworld.biotech", "Biotech");
        biotech.source = ModSource::Dlc;
        let mut royalty = m("ludeon.rimworld.royalty", "Royalty");
        royalty.source = ModSource::Dlc;
        let hugslib = m("unlimitedhugs.hugslib", "HugsLib");
        let mut alpha = m("a.alpha", "Alpha");
        alpha.dependencies = vec![dep("z.zeta")];
        let zeta = m("z.zeta", "Zeta");
        let mut beta = m("b.beta", "Beta");
        beta.load_after = vec!["a.alpha".into()];
        let rocket = m("krkr.rocketman", "RocketMan");
        Catalog::new(vec![harmony, core, biotech, royalty, hugslib, alpha, zeta, beta, rocket])
    }

    fn rules() -> Rules {
        let mut r = Rules { use_community: true, ..Default::default() };
        r.community.insert("krkr.rocketman".into(), Rule { load_bottom: true, ..Default::default() });
        r
    }

    #[test]
    fn sorts_tiers_rules_and_names() {
        let input = ids(&[
            "krkr.rocketman",
            "b.beta",
            "ludeon.rimworld.biotech",
            "a.alpha",
            "unlimitedhugs.hugslib",
            "ludeon.rimworld",
            "z.zeta",
            "ludeon.rimworld.royalty",
            "brrainz.harmony",
        ]);
        let r = sort(&input, &catalog(), &rules(), SortMethod::Alphabetical);
        assert_eq!(
            r.order,
            ids(&[
                "brrainz.harmony",
                "ludeon.rimworld",
                "ludeon.rimworld.royalty",
                "ludeon.rimworld.biotech",
                "unlimitedhugs.hugslib",
                "z.zeta",
                "a.alpha",
                "b.beta",
                "krkr.rocketman",
            ])
        );
        assert!(r.ignored.is_empty());
    }

    #[test]
    fn keep_order_only_moves_what_rules_require() {
        let input = ids(&["ludeon.rimworld", "b.beta", "a.alpha", "z.zeta"]);
        let r = sort(&input, &catalog(), &rules(), SortMethod::KeepOrder);
        // alpha needs zeta first and beta needs alpha first; nothing else moves.
        assert_eq!(r.order, ids(&["ludeon.rimworld", "z.zeta", "a.alpha", "b.beta"]));
        assert_eq!(r.moved, 2);
        // Tiers are a preference only the alphabetical sort applies.
        let r = sort(&ids(&["b.beta", "unlimitedhugs.hugslib"]), &catalog(), &rules(), SortMethod::KeepOrder);
        assert_eq!(r.order, ids(&["b.beta", "unlimitedhugs.hugslib"]));
        assert_eq!(r.moved, 0);
    }

    #[test]
    fn breaks_loops_at_the_weakest_rule() {
        let mut cat = catalog();
        let mut zeta = m("z.zeta", "Zeta");
        zeta.load_after = vec!["a.alpha".into()]; // About rule contradicts alpha's dependency
        cat = Catalog::new(cat.mods.into_iter().filter(|x| x.id != "z.zeta").chain([zeta]).collect());
        let r = sort(&ids(&["a.alpha", "z.zeta"]), &cat, &rules(), SortMethod::Alphabetical);
        assert_eq!(r.ignored.len(), 1);
        assert_eq!(r.ignored[0].source, RuleSource::Dependency);
        assert_eq!(r.order, ids(&["a.alpha", "z.zeta"]));
    }

    #[test]
    fn unknown_mods_still_sort() {
        let r = sort(&ids(&["x.missing", "ludeon.rimworld"]), &catalog(), &rules(), SortMethod::Alphabetical);
        assert_eq!(r.order, ids(&["ludeon.rimworld", "x.missing"]));
    }

    #[test]
    fn steam_suffix_resolves() {
        let mut cat = catalog().mods;
        let mut dup = m("z.zeta_steam", "Zeta (Workshop)");
        dup.package_id = "Z.Zeta".into();
        cat.retain(|x| x.id != "z.zeta");
        cat.push(dup);
        let cat = Catalog::new(cat);
        let r = sort(&ids(&["a.alpha", "z.zeta_steam"]), &cat, &rules(), SortMethod::KeepOrder);
        assert_eq!(r.order, ids(&["z.zeta_steam", "a.alpha"]));
    }
}
