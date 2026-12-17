use crate::out::json_line;
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect, Select};
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use strata_core::common::deploy::fomod::{GroupKind, GroupView, OptKind, Selections};
use strata_core::common::deploy::{DeployOps, Waiting};
use strata_core::context::{Core, Event, Host};
use strata_core::steam::client::WorkerEvent;
use strata_core::util::Res;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Installers {
    Ask,
    Defaults,
    /// Cancel: nobody is there to answer.
    Cancel,
}

pub struct Shared {
    json: bool,
    verbose: bool,
    bars: MultiProgress,
    shown: Mutex<HashMap<String, ProgressBar>>,
    core: OnceLock<Core>,
    installers: Mutex<Installers>,
    /// Mods whose installer was cancelled because nobody could answer it.
    unanswered: Mutex<Vec<String>>,
    asking: Mutex<()>,
}

#[derive(Clone)]
pub struct CliHost(pub Arc<Shared>);

impl CliHost {
    pub fn new(json: bool, quiet: bool, verbose: bool) -> Self {
        let bars = MultiProgress::with_draw_target(if json || quiet { ProgressDrawTarget::hidden() } else { ProgressDrawTarget::stderr() });
        CliHost(Arc::new(Shared {
            json,
            verbose,
            bars,
            shown: Mutex::default(),
            core: OnceLock::new(),
            installers: Mutex::new(Installers::Cancel),
            unanswered: Mutex::default(),
            asking: Mutex::default(),
        }))
    }

    /// The core this host serves, which answering an installer needs.
    pub fn attach(&self, core: &Core) {
        let _ = self.0.core.set(core.clone());
    }

    pub fn installers(&self, how: Installers) {
        *self.0.installers.lock().unwrap() = how;
    }

    pub fn take_unanswered(&self) -> Vec<String> {
        std::mem::take(&mut self.0.unanswered.lock().unwrap())
    }

    /// Runs `f` with the progress bars out of the way, for a prompt or a printed line.
    pub fn suspend<R>(&self, f: impl FnOnce() -> R) -> R {
        self.0.bars.suspend(f)
    }

    pub fn clear(&self) {
        for (_, b) in self.0.shown.lock().unwrap().drain() {
            b.finish_and_clear();
        }
    }

    fn bar(&self, key: &str, label: &str) -> ProgressBar {
        let mut shown = self.0.shown.lock().unwrap();
        shown
            .entry(key.to_string())
            .or_insert_with(|| {
                let b = self.0.bars.add(ProgressBar::new_spinner());
                b.set_style(ProgressStyle::with_template("{spinner} {prefix:.bold} {msg}").unwrap());
                b.set_prefix(label.to_string());
                b.enable_steady_tick(std::time::Duration::from_millis(120));
                b
            })
            .clone()
    }

    pub fn done(&self, key: &str) {
        if let Some(b) = self.0.shown.lock().unwrap().remove(key) {
            b.finish_and_clear();
        }
    }

    pub fn bytes(&self, key: &str, label: &str, done: u64, total: Option<u64>) {
        let b = self.bar(key, label);
        match total.filter(|t| *t > 0) {
            Some(t) => {
                if b.length() != Some(t) {
                    b.set_length(t);
                    b.set_style(ProgressStyle::with_template("{spinner} {prefix:.bold} [{bar:30}] {bytes}/{total_bytes}").unwrap().progress_chars("=> "));
                }
                b.set_position(done);
            }
            None => b.set_message(format!("{}", indicatif::HumanBytes(done))),
        }
    }

    fn answer(&self, core: &Core, w: &Waiting) {
        let Ok(g) = core.games().get(&w.game) else { return };
        let Some(d) = g.deploy(core) else { return };
        let how = *self.0.installers.lock().unwrap();
        let answer = match how {
            Installers::Defaults => d.fomod_view(w.session, &w.selections).map(|v| Some(v.selections)),
            Installers::Ask => {
                let _one = self.0.asking.lock().unwrap();
                self.suspend(|| ask(d, w))
            }
            Installers::Cancel => {
                self.0.unanswered.lock().unwrap().push(w.name.clone());
                Ok(None)
            }
        };
        let answer = answer.unwrap_or_else(|e| {
            eprintln!("{e}");
            None
        });
        let _ = d.fomod_answer(w.session, answer);
    }
}

impl Host for CliHost {
    fn emit(&self, event: Event) {
        if self.0.json {
            json_line(&serde_json::json!({ "event": event.name(), "data": &event }));
        }
        match &event {
            Event::ModsProgress(p) => match p.stage.as_str() {
                "done" => self.done(&p.full_name),
                "install" => self.bar(&p.full_name, &p.full_name).set_message("installing"),
                _ => self.bytes(&p.full_name, &p.full_name, p.done, p.total),
            },
            Event::SteamProgress(WorkerEvent::Progress { id, downloaded, total }) => self.bytes(&format!("workshop:{id}"), id, *downloaded, Some(*total)),
            Event::SteamProgress(WorkerEvent::Installed { id, .. }) => self.done(&format!("workshop:{id}")),
            Event::SteamCmdLine(l) if self.0.verbose && !self.0.json => self.0.bars.println(format!("steamcmd: {}", l.line)).unwrap_or_default(),
            Event::Fomod(w) => {
                if let Some(core) = self.0.core.get() {
                    self.answer(core, w);
                }
            }
            _ => {}
        }
    }
}

/// Walks the user through the installer's steps and returns their choices, or None to cancel.
fn ask(d: &dyn DeployOps, w: &Waiting) -> Res<Option<Selections>> {
    let theme = ColorfulTheme::default();
    let mut chosen = w.selections.clone();
    eprintln!("{} has an installer with choices.", w.name);
    let mut step = 0;
    loop {
        let view = d.fomod_view(w.session, &chosen)?;
        let Some(s) = view.steps.get(step) else { break };
        eprintln!("\n{} ({} of {})", s.name, step + 1, view.steps.len());
        for (gi, group) in s.groups.iter().enumerate() {
            let key = format!("{}.{gi}", s.index);
            let now = view.selections.get(&key).cloned().unwrap_or_default();
            if let Some(pick) = ask_group(&theme, group, &now)? {
                chosen.insert(key, pick);
            }
        }
        step += 1;
    }
    let view = d.fomod_view(w.session, &chosen)?;
    if let Some(unmet) = &view.unmet {
        eprintln!("warning: {unmet}");
    }
    let go = Confirm::with_theme(&theme).with_prompt(format!("Install {} with these choices?", w.name)).default(true).interact().map_err(|e| e.to_string())?;
    Ok(go.then_some(view.selections))
}

fn label(o: &strata_core::common::deploy::fomod::OptView) -> String {
    match o.kind {
        OptKind::Recommended => format!("{} (recommended)", o.name),
        OptKind::Required => format!("{} (required)", o.name),
        OptKind::CouldBeUsable => format!("{} (may not work)", o.name),
        _ => o.name.clone(),
    }
}

/// None leaves the group as it is.
fn ask_group(theme: &ColorfulTheme, g: &GroupView, now: &[usize]) -> Res<Option<Vec<usize>>> {
    let open: Vec<usize> = (0..g.options.len()).filter(|i| !g.options[*i].locked && g.options[*i].kind != OptKind::NotUsable).collect();
    let locked_on: Vec<usize> = (0..g.options.len()).filter(|i| g.options[*i].locked && g.options[*i].selected).collect();
    if open.is_empty() || g.kind == GroupKind::All {
        let on: Vec<&str> = g.options.iter().filter(|o| o.selected).map(|o| o.name.as_str()).collect();
        if !on.is_empty() {
            eprintln!("{}: {}", g.name, on.join(", "));
        }
        return Ok(None);
    }
    let labels: Vec<String> = open.iter().map(|i| label(&g.options[*i])).collect();
    let err = |e: dialoguer::Error| e.to_string();
    match g.kind {
        GroupKind::ExactlyOne | GroupKind::AtMostOne => {
            if !locked_on.is_empty() {
                return Ok(None);
            }
            let mut items = labels.clone();
            if g.kind == GroupKind::AtMostOne {
                items.push("None".into());
            }
            let default = open.iter().position(|i| now.contains(i)).unwrap_or(if g.kind == GroupKind::AtMostOne { open.len() } else { 0 });
            let pick = Select::with_theme(theme).with_prompt(&g.name).items(&items).default(default).interact().map_err(err)?;
            Ok(Some(open.get(pick).map(|i| vec![*i]).unwrap_or_default()))
        }
        _ => loop {
            let defaults: Vec<bool> = open.iter().map(|i| now.contains(i)).collect();
            let picks = MultiSelect::with_theme(theme).with_prompt(format!("{} (space to choose, enter to go on)", g.name)).items(&labels).defaults(&defaults).interact().map_err(err)?;
            let mut all: Vec<usize> = locked_on.clone();
            all.extend(picks.iter().map(|p| open[*p]));
            all.sort_unstable();
            if g.kind == GroupKind::AtLeastOne && all.is_empty() {
                eprintln!("Choose at least one.");
                continue;
            }
            break Ok(Some(all));
        },
    }
}
