//! FOMOD installers: the `fomod/ModuleConfig.xml` many Nexus Mods archives carry, which asks the user
//! which of the archive's files to install. This reads the installer, works out what each step
//! shows for the choices made so far, and lists the files those choices install.

use crate::util::{Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodGroupKind")]
pub enum GroupKind {
    ExactlyOne,
    AtMostOne,
    AtLeastOne,
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodOptionKind")]
pub enum OptKind {
    Required,
    Optional,
    Recommended,
    NotUsable,
    CouldBeUsable,
}

impl OptKind {
    fn parse(s: &str) -> OptKind {
        match s {
            "Required" => OptKind::Required,
            "Recommended" => OptKind::Recommended,
            "NotUsable" => OptKind::NotUsable,
            "CouldBeUsable" => OptKind::CouldBeUsable,
            _ => OptKind::Optional,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Cond {
    All(Vec<Cond>),
    Any(Vec<Cond>),
    File { name: String, state: String },
    Flag { name: String, value: String },
    /// Game, script extender and mod manager versions, which Strata does not hold mods to.
    Always,
}

#[derive(Debug, Clone, PartialEq)]
struct FileItem {
    source: String,
    /// Relative to the mod's folder; None installs it at its source path.
    destination: Option<String>,
    /// The destination ends in a slash: a folder to put the file in, under its own name.
    into: bool,
    folder: bool,
    priority: i64,
    always: bool,
    if_usable: bool,
}

#[derive(Debug, Clone)]
struct Opt {
    name: String,
    description: String,
    image: Option<String>,
    files: Vec<FileItem>,
    flags: Vec<(String, String)>,
    default: OptKind,
    patterns: Vec<(Cond, OptKind)>,
}

#[derive(Debug, Clone)]
struct Group {
    name: String,
    kind: GroupKind,
    options: Vec<Opt>,
}

#[derive(Debug, Clone)]
struct Step {
    name: String,
    visible: Option<Cond>,
    groups: Vec<Group>,
}

/// A parsed installer, and the folder its paths are relative to.
#[derive(Debug, Clone)]
pub struct Installer {
    pub base: PathBuf,
    name: String,
    image: Option<String>,
    needs: Option<Cond>,
    required: Vec<FileItem>,
    steps: Vec<Step>,
    conditional: Vec<(Cond, Vec<FileItem>)>,
}

/// What the installer's conditions ask about the profile.
pub trait Context {
    /// `Active`, `Inactive` or `Missing`, for a plugin or any other file of the game's.
    fn file_state(&self, name: &str) -> &'static str;
}

/// What the profile has, as installers ask about it.
#[derive(Debug, Clone)]
pub struct FilesCtx {
    /// The plugins it loads, and those it has but does not load, by lowercase name.
    pub active: HashSet<String>,
    pub present: HashSet<String>,
    /// Folders whose files are there for the game: its own and the profile's enabled mods'.
    pub dirs: Vec<PathBuf>,
    /// Whether a name is a plugin, which only `active` and `present` answer for.
    pub is_plugin: fn(&str) -> bool,
}

impl Default for FilesCtx {
    fn default() -> Self {
        FilesCtx { active: HashSet::new(), present: HashSet::new(), dirs: Vec::new(), is_plugin: |_| false }
    }
}

impl Context for FilesCtx {
    fn file_state(&self, name: &str) -> &'static str {
        let k = name.replace('\\', "/").to_lowercase();
        if self.active.contains(&k) {
            "Active"
        } else if self.present.contains(&k) {
            "Inactive"
        } else if !(self.is_plugin)(&k) && self.dirs.iter().any(|d| d.join(&k).exists()) {
            "Active"
        } else {
            "Missing"
        }
    }
}

/// The options chosen in each group, by "step.group" (indexes into the installer's own lists).
pub type Selections = HashMap<String, Vec<usize>>;

/// A step's index, with each of its groups' options: their kind and whether they are chosen.
type WalkedStep = (usize, Vec<Vec<(OptKind, bool)>>);

fn sel_key(step: usize, group: usize) -> String {
    format!("{step}.{group}")
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodOptionView")]
pub struct OptView {
    pub name: String,
    pub description: String,
    /// The image's path on disk.
    pub image: Option<String>,
    pub kind: OptKind,
    pub selected: bool,
    /// The user cannot change it: it is required, not usable, or its group takes all.
    pub locked: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodGroupView")]
pub struct GroupView {
    pub name: String,
    pub kind: GroupKind,
    pub options: Vec<OptView>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodStepView")]
pub struct StepView {
    /// Its place among all the installer's steps, which `Selections` keys use.
    pub index: usize,
    pub name: String,
    pub groups: Vec<GroupView>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodView")]
pub struct View {
    pub name: String,
    pub image: Option<String>,
    /// The steps the choices so far make visible, in order.
    pub steps: Vec<StepView>,
    /// The choices with every rule applied: defaults filled in, required options on.
    pub selections: Selections,
    /// What the installer says the mod needs and the profile does not have.
    pub unmet: Option<String>,
}

/// A name the user picked, kept with the mod so a reinstall or update can pick it again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "FomodChoice")]
pub struct Choice {
    pub step: String,
    pub group: String,
    pub options: Vec<String>,
}

/// Finds `fomod/ModuleConfig.xml` under an unpacked archive, in any case, up to two folders down.
pub fn find(dir: &Path) -> Option<PathBuf> {
    fn child(dir: &Path, name: &str) -> Option<PathBuf> {
        fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)))
    }
    let mut dirs = vec![dir.to_path_buf()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for d in &dirs {
            if let Some(cfg) = child(d, "fomod").filter(|f| f.is_dir()).and_then(|f| child(&f, "ModuleConfig.xml")) {
                return Some(cfg);
            }
            next.extend(fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        dirs = next;
    }
    None
}

/// Installers come in UTF-16 or UTF-8, with or without a byte order mark, or in Windows-1252.
fn decode(bytes: &[u8]) -> String {
    let utf16 = |le: bool, b: &[u8]| -> String {
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) }).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(true, rest),
        [0xfe, 0xff, rest @ ..] => utf16(false, rest),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [b'<', 0, ..] => utf16(true, bytes),
        [0, b'<', ..] => utf16(false, bytes),
        _ => String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| crate::formats::cp1252::decode(bytes)),
    }
}

/// Paths in installers use backslashes and may start with one.
fn clean_path(p: &str) -> String {
    p.replace('\\', "/").trim().trim_matches('/').to_string()
}

fn children<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &'a str) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> + 'a {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == tag)
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == tag)
}

fn text(n: Option<roxmltree::Node>) -> String {
    n.and_then(|n| n.text()).unwrap_or_default().trim().to_string()
}

fn parse_cond(n: roxmltree::Node) -> Cond {
    let mut items = Vec::new();
    for c in n.children().filter(|c| c.is_element()) {
        items.push(match c.tag_name().name() {
            "fileDependency" => Cond::File { name: clean_path(c.attribute("file").unwrap_or_default()), state: c.attribute("state").unwrap_or("Active").to_string() },
            "flagDependency" => Cond::Flag { name: c.attribute("flag").unwrap_or_default().to_string(), value: c.attribute("value").unwrap_or_default().to_string() },
            "dependencies" => parse_cond(c),
            _ => Cond::Always,
        });
    }
    if n.attribute("operator") == Some("Or") {
        Cond::Any(items)
    } else {
        Cond::All(items)
    }
}

fn parse_files(n: Option<roxmltree::Node>) -> Vec<FileItem> {
    let Some(n) = n else { return Vec::new() };
    n.children()
        .filter(|c| c.is_element() && matches!(c.tag_name().name(), "file" | "folder"))
        .map(|c| FileItem {
            source: clean_path(c.attribute("source").unwrap_or_default()),
            destination: c.attribute("destination").map(clean_path),
            into: c.attribute("destination").is_some_and(|d| d.trim().ends_with(['/', '\\'])),
            folder: c.tag_name().name() == "folder",
            priority: c.attribute("priority").and_then(|p| p.parse().ok()).unwrap_or(0),
            always: c.attribute("alwaysInstall") == Some("true"),
            if_usable: c.attribute("installIfUsable") == Some("true"),
        })
        .collect()
}

/// Lists keep the order the installer asks for: as written, or sorted by name.
fn ordered<T>(mut items: Vec<T>, order: Option<&str>, name: impl Fn(&T) -> String) -> Vec<T> {
    match order {
        Some("Explicit") => items,
        Some("Descending") => {
            items.sort_by_key(|i| std::cmp::Reverse(name(i).to_lowercase()));
            items
        }
        _ => {
            items.sort_by_key(|i| name(i).to_lowercase());
            items
        }
    }
}

fn parse_option(n: roxmltree::Node) -> Opt {
    let type_desc = child(n, "typeDescriptor");
    let (default, patterns) = match type_desc.and_then(|t| child(t, "dependencyType")) {
        Some(dt) => {
            let default = OptKind::parse(child(dt, "defaultType").and_then(|d| d.attribute("name")).unwrap_or("Optional"));
            let patterns = child(dt, "patterns")
                .map(|ps| children(ps, "pattern").map(|p| (child(p, "dependencies").map(parse_cond).unwrap_or(Cond::Always), OptKind::parse(child(p, "type").and_then(|t| t.attribute("name")).unwrap_or("Optional")))).collect())
                .unwrap_or_default();
            (default, patterns)
        }
        None => (OptKind::parse(type_desc.and_then(|t| child(t, "type")).and_then(|t| t.attribute("name")).unwrap_or("Optional")), Vec::new()),
    };
    Opt {
        name: n.attribute("name").unwrap_or_default().trim().to_string(),
        description: text(child(n, "description")),
        image: child(n, "image").and_then(|i| i.attribute("path")).map(clean_path).filter(|p| !p.is_empty()),
        files: parse_files(child(n, "files")),
        flags: child(n, "conditionFlags").map(|f| children(f, "flag").map(|f| (f.attribute("name").unwrap_or_default().to_string(), f.text().unwrap_or_default().to_string())).collect()).unwrap_or_default(),
        default,
        patterns,
    }
}

fn parse_group(n: roxmltree::Node) -> Group {
    let kind = match n.attribute("type").unwrap_or("SelectAny") {
        "SelectExactlyOne" => GroupKind::ExactlyOne,
        "SelectAtMostOne" => GroupKind::AtMostOne,
        "SelectAtLeastOne" => GroupKind::AtLeastOne,
        "SelectAll" => GroupKind::All,
        _ => GroupKind::Any,
    };
    let plugins = child(n, "plugins");
    let options = plugins.map(|p| ordered(children(p, "plugin").map(parse_option).collect(), p.attribute("order"), |o: &Opt| o.name.clone())).unwrap_or_default();
    Group { name: n.attribute("name").unwrap_or_default().trim().to_string(), kind, options }
}

pub fn parse(config: &Path) -> Res<Installer> {
    let bytes = fs::read(config).ctx(|| format!("Could not read {}", config.display()))?;
    let xml = decode(&bytes);
    let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).ctx(|| "The mod's installer could not be read".to_string())?;
    let root = doc.root_element();
    let base = config.parent().and_then(Path::parent).ok_or("The installer is in no folder")?.to_path_buf();
    let steps = child(root, "installSteps")
        .map(|s| {
            let list = children(s, "installStep")
                .map(|st| Step {
                    name: st.attribute("name").unwrap_or_default().trim().to_string(),
                    visible: child(st, "visible").map(parse_cond),
                    groups: child(st, "optionalFileGroups").map(|g| ordered(children(g, "group").map(parse_group).collect(), g.attribute("order"), |g: &Group| g.name.clone())).unwrap_or_default(),
                })
                .collect();
            ordered(list, s.attribute("order"), |s: &Step| s.name.clone())
        })
        .unwrap_or_default();
    let conditional = child(root, "conditionalFileInstalls")
        .and_then(|c| child(c, "patterns"))
        .map(|ps| children(ps, "pattern").map(|p| (child(p, "dependencies").map(parse_cond).unwrap_or(Cond::Always), parse_files(child(p, "files")))).collect())
        .unwrap_or_default();
    Ok(Installer {
        base,
        name: text(child(root, "moduleName")),
        image: child(root, "moduleImage").and_then(|i| i.attribute("path")).map(clean_path).filter(|p| !p.is_empty()),
        needs: child(root, "moduleDependencies").map(parse_cond),
        required: parse_files(child(root, "requiredInstallFiles")),
        steps,
        conditional,
    })
}

fn holds(c: &Cond, flags: &HashMap<String, String>, ctx: &dyn Context) -> bool {
    match c {
        Cond::All(items) => items.iter().all(|i| holds(i, flags, ctx)),
        Cond::Any(items) => items.iter().any(|i| holds(i, flags, ctx)),
        Cond::File { name, state } => ctx.file_state(name) == state,
        Cond::Flag { name, value } => flags.get(name).map_or("", String::as_str) == value,
        Cond::Always => true,
    }
}

fn describe(c: &Cond) -> Vec<String> {
    match c {
        Cond::All(items) | Cond::Any(items) => items.iter().flat_map(describe).collect(),
        Cond::File { name, state } if state == "Active" => vec![name.clone()],
        _ => Vec::new(),
    }
}

impl Opt {
    fn kind(&self, flags: &HashMap<String, String>, ctx: &dyn Context) -> OptKind {
        self.patterns.iter().find(|(c, _)| holds(c, flags, ctx)).map_or(self.default, |(_, k)| *k)
    }
}

impl Installer {
    fn path(&self, rel: &str) -> String {
        self.base.join(rel).display().to_string()
    }

    /// Each visible step with the choices that stand in it, in order, and the flags they leave set.
    fn walk(&self, sel: &Selections, ctx: &dyn Context) -> (Vec<WalkedStep>, HashMap<String, String>) {
        let mut flags: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        for (si, step) in self.steps.iter().enumerate() {
            if step.visible.as_ref().is_some_and(|v| !holds(v, &flags, ctx)) {
                continue;
            }
            let mut groups = Vec::new();
            for (gi, g) in step.groups.iter().enumerate() {
                let kinds: Vec<OptKind> = g.options.iter().map(|o| o.kind(&flags, ctx)).collect();
                let chosen = settle(g.kind, &kinds, sel.get(&sel_key(si, gi)).map(Vec::as_slice));
                for (o, on) in g.options.iter().zip(&chosen) {
                    if *on {
                        for (k, v) in &o.flags {
                            flags.insert(k.clone(), v.clone());
                        }
                    }
                }
                groups.push(kinds.into_iter().zip(chosen).collect());
            }
            out.push((si, groups));
        }
        (out, flags)
    }

    pub fn view(&self, sel: &Selections, ctx: &dyn Context) -> View {
        let (walked, _) = self.walk(sel, ctx);
        let mut selections = Selections::new();
        let steps = walked
            .into_iter()
            .map(|(si, groups)| {
                let step = &self.steps[si];
                StepView {
                    index: si,
                    name: step.name.clone(),
                    groups: groups
                        .into_iter()
                        .enumerate()
                        .map(|(gi, opts)| {
                            let g = &step.groups[gi];
                            selections.insert(sel_key(si, gi), opts.iter().enumerate().filter(|(_, (_, on))| *on).map(|(i, _)| i).collect());
                            GroupView {
                                name: g.name.clone(),
                                kind: g.kind,
                                options: g
                                    .options
                                    .iter()
                                    .zip(opts)
                                    .map(|(o, (kind, selected))| OptView {
                                        name: o.name.clone(),
                                        description: o.description.clone(),
                                        image: o.image.as_ref().map(|i| self.path(i)),
                                        kind,
                                        selected,
                                        locked: g.kind == GroupKind::All || matches!(kind, OptKind::Required | OptKind::NotUsable),
                                    })
                                    .collect(),
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        let unmet = self.needs.as_ref().filter(|n| !holds(n, &HashMap::new(), ctx)).map(|n| {
            let names = describe(n);
            if names.is_empty() {
                "The installer says this mod needs something the profile does not have.".to_string()
            } else {
                format!("The installer says this mod needs {}.", names.join(", "))
            }
        });
        View { name: self.name.clone(), image: self.image.as_ref().map(|i| self.path(i)), steps, selections, unmet }
    }

    /// The files the choices install, as (path in the archive, path in the mod), lowest priority
    /// first so that later ones win.
    pub fn files(&self, sel: &Selections, ctx: &dyn Context) -> Res<Vec<(PathBuf, String)>> {
        let (walked, flags) = self.walk(sel, ctx);
        let mut items: Vec<&FileItem> = self.required.iter().collect();
        for (si, groups) in &walked {
            for (gi, opts) in groups.iter().enumerate() {
                for (o, (kind, on)) in self.steps[*si].groups[gi].options.iter().zip(opts) {
                    let usable = *kind != OptKind::NotUsable;
                    items.extend(o.files.iter().filter(|f| *on || f.always || (f.if_usable && usable)));
                }
            }
        }
        // Options not shown still install what they always install.
        let shown: HashSet<usize> = walked.iter().map(|(s, _)| *s).collect();
        for (_, step) in self.steps.iter().enumerate().filter(|(si, _)| !shown.contains(si)) {
            for g in &step.groups {
                items.extend(g.options.iter().flat_map(|o| o.files.iter().filter(|f| f.always)));
            }
        }
        for (cond, files) in &self.conditional {
            if holds(cond, &flags, ctx) {
                items.extend(files);
            }
        }
        // A stable sort keeps the installer's order among files of the same priority.
        items.sort_by_key(|f| f.priority);
        let mut out: Vec<(PathBuf, String)> = Vec::new();
        for f in items {
            let src = crate::archive::safe_join(&self.base, &f.source).or_else(|| f.source.is_empty().then(|| self.base.clone())).ok_or_else(|| format!("The installer names an unsafe path: {}", f.source))?;
            let dest = match &f.destination {
                Some(d) => d.clone(),
                // A file without a destination keeps its path; a folder's contents go to the top of the mod.
                None if f.folder => String::new(),
                None => f.source.clone(),
            };
            if !dest.is_empty() && crate::archive::safe_join(Path::new("x"), &dest).is_none() {
                return Err(format!("The installer names an unsafe path: {dest}"));
            }
            if f.folder {
                let Some(dir) = find_ci(&src) else { continue };
                for file in crate::files::walk(&dir) {
                    let rel = crate::files::rel(&dir, &file);
                    out.push((file, if dest.is_empty() { rel } else { format!("{dest}/{rel}") }));
                }
            } else if let Some(file) = find_ci(&src).filter(|p| p.is_file()) {
                // A destination that ends in a slash, or is empty, keeps the file's name.
                let dest = if f.into || dest.is_empty() {
                    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if dest.is_empty() { name } else { format!("{dest}/{name}") }
                } else {
                    dest
                };
                out.push((file, dest));
            }
        }
        Ok(out)
    }

    /// The choices as names, to keep.
    pub fn choices(&self, sel: &Selections, ctx: &dyn Context) -> Vec<Choice> {
        let (walked, _) = self.walk(sel, ctx);
        walked
            .iter()
            .flat_map(|(si, groups)| {
                let step = &self.steps[*si];
                groups.iter().enumerate().map(move |(gi, opts)| Choice {
                    step: step.name.clone(),
                    group: step.groups[gi].name.clone(),
                    options: step.groups[gi].options.iter().zip(opts).filter(|(_, (_, on))| *on).map(|(o, _)| o.name.clone()).collect(),
                })
            })
            .collect()
    }

    /// Kept choices as selections of this installer, or None when it no longer has them all.
    pub fn selections_of(&self, choices: &[Choice]) -> Option<Selections> {
        let mut sel = Selections::new();
        for c in choices {
            let (si, step) = self.steps.iter().enumerate().find(|(_, s)| s.name == c.step)?;
            let (gi, g) = step.groups.iter().enumerate().find(|(_, g)| g.name == c.group)?;
            let picked: Option<Vec<usize>> = c.options.iter().map(|n| g.options.iter().position(|o| &o.name == n)).collect();
            sel.insert(sel_key(si, gi), picked?);
        }
        Some(sel)
    }
}

/// The path as it is on disk, matching each part in any case.
fn find_ci(p: &Path) -> Option<PathBuf> {
    if p.exists() {
        return Some(p.to_path_buf());
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        let next = out.join(c);
        if next.exists() || out.as_os_str().is_empty() {
            out = next;
            continue;
        }
        out = crate::util::child_ci(&out, &c.as_os_str().to_string_lossy())?;
    }
    Some(out)
}

/// The options a group ends up with: the user's choice where the rules allow it, else defaults.
fn settle(kind: GroupKind, kinds: &[OptKind], chosen: Option<&[usize]>) -> Vec<bool> {
    let usable = |i: usize| kinds[i] != OptKind::NotUsable;
    let mut on = vec![false; kinds.len()];
    match chosen {
        Some(list) => {
            for &i in list.iter().filter(|&&i| i < kinds.len() && usable(i)) {
                on[i] = true;
            }
        }
        None => {
            for (i, k) in kinds.iter().enumerate() {
                on[i] = matches!(k, OptKind::Recommended);
            }
        }
    }
    for (i, k) in kinds.iter().enumerate() {
        if *k == OptKind::Required || kind == GroupKind::All {
            on[i] = usable(i);
        }
    }
    match kind {
        GroupKind::ExactlyOne | GroupKind::AtMostOne => {
            // Keep the first required one, else the first chosen.
            let keep = (0..on.len()).find(|&i| on[i] && kinds[i] == OptKind::Required).or_else(|| (0..on.len()).find(|&i| on[i]));
            on = (0..on.len()).map(|i| Some(i) == keep).collect();
            if kind == GroupKind::ExactlyOne && keep.is_none() {
                if let Some(first) = (0..on.len()).find(|&i| usable(i)) {
                    on[first] = true;
                }
            }
        }
        GroupKind::AtLeastOne if !on.contains(&true) => {
            if let Some(first) = (0..on.len()).find(|&i| usable(i)) {
                on[first] = true;
            }
        }
        _ => {}
    }
    on
}

/// The files to install with only the last one for each destination, which wins.
pub fn sorted_files(files: Vec<(PathBuf, String)>) -> Vec<(PathBuf, String)> {
    let mut last: BTreeMap<String, usize> = BTreeMap::new();
    for (i, (_, d)) in files.iter().enumerate() {
        last.insert(d.to_lowercase(), i);
    }
    files.into_iter().enumerate().filter(|(i, (_, d))| last.get(&d.to_lowercase()) == Some(i)).map(|(_, f)| f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ctx(Vec<&'static str>);
    impl Context for Ctx {
        fn file_state(&self, name: &str) -> &'static str {
            if self.0.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                "Active"
            } else {
                "Missing"
            }
        }
    }

    const CONFIG: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <moduleName>Test Mod</moduleName>
  <moduleImage path="fomod\images\main.png" />
  <requiredInstallFiles><file source="Core\Core.esp" destination="Core.esp" /></requiredInstallFiles>
  <installSteps order="Explicit">
    <installStep name="Body">
      <optionalFileGroups order="Explicit">
        <group name="Body type" type="SelectExactlyOne">
          <plugins order="Explicit">
            <plugin name="CBBE">
              <description>For CBBE.</description>
              <image path="fomod\cbbe.png" />
              <files><folder source="CBBE" destination="" priority="0" /></files>
              <conditionFlags><flag name="body">cbbe</flag></conditionFlags>
              <typeDescriptor><type name="Optional" /></typeDescriptor>
            </plugin>
            <plugin name="UNP">
              <description>For UNP.</description>
              <files><folder source="UNP" priority="0" /></files>
              <conditionFlags><flag name="body">unp</flag></conditionFlags>
              <typeDescriptor><dependencyType><defaultType name="Optional" /><patterns><pattern><dependencies operator="And"><fileDependency file="UNP.esp" state="Active" /></dependencies><type name="Recommended" /></pattern></patterns></dependencyType></typeDescriptor>
            </plugin>
          </plugins>
        </group>
      </optionalFileGroups>
    </installStep>
    <installStep name="CBBE extras">
      <visible><flagDependency flag="body" value="cbbe" /></visible>
      <optionalFileGroups>
        <group name="Extras" type="SelectAny">
          <plugins><plugin name="Physics"><description /><files><file source="Extra\physics.ini" destination="SKSE\" priority="5" /></files><typeDescriptor><type name="Optional" /></typeDescriptor></plugin></plugins>
        </group>
      </optionalFileGroups>
    </installStep>
  </installSteps>
  <conditionalFileInstalls><patterns><pattern><dependencies><flagDependency flag="body" value="unp" /></dependencies><files><file source="Patches\unp.esp" destination="UNP Patch.esp" /></files></pattern></patterns></conditionalFileInstalls>
</config>"#;

    fn setup() -> (PathBuf, Installer) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("strata-fomod-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        for f in ["Mod/Core/Core.esp", "Mod/cbbe/meshes/body.nif", "Mod/UNP/meshes/body.nif", "Mod/Extra/physics.ini", "Mod/Patches/unp.esp"] {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, f).unwrap();
        }
        fs::create_dir_all(dir.join("Mod/fomod")).unwrap();
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(CONFIG.encode_utf16().flat_map(|u| u.to_le_bytes()));
        fs::write(dir.join("Mod/fomod/ModuleConfig.xml"), utf16).unwrap();
        let cfg = find(&dir).unwrap();
        (dir, parse(&cfg).unwrap())
    }

    fn dests(files: &[(PathBuf, String)]) -> Vec<String> {
        let mut d: Vec<String> = files.iter().map(|(_, d)| d.clone()).collect();
        d.sort();
        d
    }

    #[test]
    fn steps_follow_the_choices_and_flags() {
        let (dir, inst) = setup();
        let ctx = Ctx(vec![]);
        let v = inst.view(&Selections::new(), &ctx);
        assert_eq!(v.name, "Test Mod");
        assert_eq!(v.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Body", "CBBE extras"], "the first option is picked, which shows its step");
        assert!(v.steps[0].groups[0].options[0].selected && v.steps[0].groups[0].options[0].image.as_deref().unwrap().ends_with("cbbe.png"));
        let files = inst.files(&v.selections, &ctx).unwrap();
        assert_eq!(dests(&files), ["Core.esp", "meshes/body.nif"]);

        let mut sel = v.selections.clone();
        sel.insert("1.0".into(), vec![0]);
        let files = inst.files(&sel, &ctx).unwrap();
        assert_eq!(dests(&files), ["Core.esp", "SKSE/physics.ini", "meshes/body.nif"]);

        // UNP: its step hides the CBBE extras and a pattern adds the patch.
        sel.insert("0.0".into(), vec![1]);
        let v = inst.view(&sel, &ctx);
        assert_eq!(v.steps.len(), 1);
        let files = inst.files(&sel, &ctx).unwrap();
        assert_eq!(dests(&files), ["Core.esp", "UNP Patch.esp", "meshes/body.nif"]);
        assert!(files.iter().any(|(src, _)| src.ends_with("UNP/meshes/body.nif")));

        let kept = inst.choices(&sel, &ctx);
        assert_eq!(kept, [Choice { step: "Body".into(), group: "Body type".into(), options: vec!["UNP".into()] }]);
        assert_eq!(inst.selections_of(&kept).unwrap().get("0.0"), Some(&vec![1]));
        assert!(inst.selections_of(&[Choice { step: "Gone".into(), ..Default::default() }]).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn active_plugins_make_options_recommended() {
        let (dir, inst) = setup();
        let v = inst.view(&Selections::new(), &Ctx(vec!["unp.esp"]));
        let opts = &v.steps[0].groups[0].options;
        assert_eq!((opts[1].kind, opts[1].selected, opts[0].selected), (OptKind::Recommended, true, false));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn groups_keep_their_rules() {
        use OptKind::*;
        assert_eq!(settle(GroupKind::ExactlyOne, &[Optional, Optional], Some(&[0, 1])), [true, false]);
        assert_eq!(settle(GroupKind::ExactlyOne, &[NotUsable, Optional], Some(&[0])), [false, true]);
        assert_eq!(settle(GroupKind::AtMostOne, &[Optional, Optional], Some(&[])), [false, false]);
        assert_eq!(settle(GroupKind::AtLeastOne, &[Optional, Optional], Some(&[])), [true, false]);
        assert_eq!(settle(GroupKind::Any, &[Required, Optional, Recommended], None), [true, false, true]);
        assert_eq!(settle(GroupKind::All, &[Optional, NotUsable], Some(&[])), [true, false]);
    }

    #[test]
    fn later_files_win_their_destination() {
        let f = |s: &str, d: &str| (PathBuf::from(s), d.to_string());
        assert_eq!(sorted_files(vec![f("a", "X.esp"), f("b", "y"), f("c", "x.ESP")]), [f("b", "y"), f("c", "x.ESP")]);
    }
}
