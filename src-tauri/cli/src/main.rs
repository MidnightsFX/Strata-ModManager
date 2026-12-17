mod args;
mod host;
mod modarg;
mod mods;
mod order;
mod out;
mod profile;
mod search;
mod setup;
#[cfg(windows)]
mod winpath;

use args::{Cli, Command, Global};
use clap::{CommandFactory, Parser};
use host::CliHost;
use out::{Done, Fail, Out};
use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use strata_core::common::game::Game;
use strata_core::common::ops;
use strata_core::common::profiles::{self, ProfileSummary};
use strata_core::context::Core;
use strata_core::settings::{self, Shared};

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    match raw.get(1).map(String::as_str) {
        Some("--add-to-path") => return winpath::run(true),
        Some("--remove-from-path") => return winpath::run(false),
        _ => {}
    }
    if let Some(code) = strata_core::helper_main(&raw) {
        std::process::exit(code);
    }
    let cli = Cli::parse();
    if let Command::Completions { shell } = cli.command {
        let mut script = Vec::new();
        clap_complete::generate(shell, &mut Cli::command(), "strata-cli", &mut script);
        out::print(String::from_utf8_lossy(&script).trim_end());
        return ExitCode::SUCCESS;
    }
    let out = Out { json: cli.global.json, quiet: cli.global.quiet };
    let ctx = match Ctx::new(cli.global) {
        Ok(c) => c,
        Err(f) => return finish(out, f),
    };
    let result = run(&ctx, cli.command);
    ctx.host.clear();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => finish(out, f),
    }
}

fn finish(out: Out, f: Fail) -> ExitCode {
    let message = out::with_hint(f.message());
    if out.json {
        out::json_line(&serde_json::json!({ "event": "error", "code": f.code(), "message": message }));
    } else if !message.is_empty() {
        eprintln!("{message}");
    }
    ExitCode::from(f.code())
}

fn run(ctx: &Ctx, command: Command) -> Done {
    match command {
        Command::Games => setup::games(ctx),
        Command::Search(a) => search::search(ctx, a),
        Command::Info(a) => search::info(ctx, a),
        Command::List(a) => mods::list(ctx, a),
        Command::Install(a) => ctx.changing(|g| mods::install(ctx, g, a)),
        Command::Update(a) => ctx.changing(|g| mods::update(ctx, g, a)),
        Command::Remove(a) => ctx.changing(|g| mods::remove(ctx, g, a)),
        Command::Enable(a) => ctx.changing(|g| mods::set_enabled(ctx, g, a, true)),
        Command::Disable(a) => ctx.changing(|g| mods::set_enabled(ctx, g, a, false)),
        Command::Download(a) => mods::download(ctx, a),
        Command::Sort(a) => ctx.changing(|g| order::sort(ctx, g, a)),
        Command::Profile(c) => profile::run(ctx, c),
        Command::Auth(c) => setup::auth(ctx, c),
        Command::Source(c) => setup::source(ctx, c),
        Command::Steamcmd(c) => setup::steamcmd(ctx, c),
        Command::Completions { .. } => Ok(()),
    }
}

pub struct Ctx {
    pub core: Core,
    pub host: CliHost,
    pub out: Out,
    pub global: Global,
    pub interactive: bool,
}

static WAITED: AtomicBool = AtomicBool::new(false);

impl Ctx {
    fn new(global: Global) -> Result<Ctx, Fail> {
        let root = match &global.data_dir {
            Some(d) => d.clone(),
            None => settings::data_root()?,
        };
        let host = CliHost::new(global.json, global.quiet, global.verbose);
        let core = Core::new(root, strata_core::games::all(), host.clone());
        host.attach(&core);
        let names: Vec<(String, String)> = core.games().iter().map(|g| (g.def().id.to_string(), g.def().name.to_string())).collect();
        let (json, limit) = (global.json, global.wait);
        ops::on_waiting(move |game, waited| {
            let name = names.iter().find(|(id, _)| id == game).map_or(game, |(_, n)| n.as_str());
            if let Some(limit) = limit.filter(|l| waited >= Duration::from_secs(*l)) {
                eprintln!("Gave up after {limit} s: Strata is still changing {name}.");
                std::process::exit(1);
            }
            if !WAITED.swap(true, Ordering::Relaxed) {
                if json {
                    out::json_line(&serde_json::json!({ "event": "waiting", "game": game }));
                } else {
                    eprintln!("Waiting for Strata to finish changing {name}…");
                }
            }
        });
        let interactive = !global.no_input && std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
        Ok(Ctx { core, host, out: Out { json: global.json, quiet: global.quiet }, global, interactive })
    }

    pub fn game(&self) -> Result<&dyn Game, Fail> {
        let id = match &self.global.game {
            Some(id) => id.trim().to_ascii_lowercase(),
            None => match self.core.state::<Shared>().settings().active_game.clone() {
                Some(id) => id.to_string(),
                None => return Err(Fail::Usage(format!("Name the game with --game: {}.", self.game_ids()))),
            },
        };
        self.core.games().get(&id).map_err(|_| Fail::Usage(format!("Strata does not know the game {id}. It knows {}.", self.game_ids())))
    }

    fn game_ids(&self) -> String {
        self.core.games().iter().map(|g| g.def().id).collect::<Vec<_>>().join(", ")
    }

    /// Runs a command that changes the game's mods or profiles, then tells an open window.
    fn changing(&self, f: impl FnOnce(&dyn Game) -> Done) -> Done {
        let g = self.game()?;
        let result = f(g);
        ops::mark_changed(&g.data_dir(&self.core));
        result
    }

    pub fn profiles(&self, g: &dyn Game) -> Vec<ProfileSummary> {
        profiles::summaries(&g.data_dir(&self.core), g.summary_fields())
    }

    /// The profile `name` names (by id or name), or with None the one `--profile` names, else
    /// the game's profile in use.
    pub fn profile(&self, g: &dyn Game, name: Option<&str>) -> Result<ProfileSummary, Fail> {
        let all = self.profiles(g);
        let game = g.def().name;
        if all.is_empty() {
            return Err(Fail::Error(format!("{game} has no profiles yet. Make one with: strata-cli -g {} profile create <name>", g.def().id)));
        }
        let wanted = name.or(self.global.profile.as_deref());
        let Some(wanted) = wanted.map(str::trim) else {
            let active = g.active_profile(&self.core);
            return all
                .into_iter()
                .find(|p| Some(&p.id) == active.as_ref())
                .ok_or_else(|| Fail::Error(format!("{game} has no profile in use. Name one with --profile, or switch with: strata-cli -g {} profile use <name>", g.def().id)));
        };
        if let Some(p) = all.iter().find(|p| p.id == wanted) {
            return Ok(p.clone());
        }
        let mut named: Vec<&ProfileSummary> = all.iter().filter(|p| p.name.eq_ignore_ascii_case(wanted)).collect();
        match named.len() {
            1 => Ok(named.remove(0).clone()),
            0 => Err(Fail::Error(format!("{game} has no profile {wanted}. Its profiles: {}.", all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")))),
            _ => Err(Fail::Usage(format!("Several {game} profiles are called {wanted}: name one by its id ({}).", named.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")))),
        }
    }

    /// Asks a yes/no question, which `--yes` answers. Without anyone to ask, stops with exit code 3.
    pub fn confirm(&self, question: &str) -> Result<bool, Fail> {
        if self.global.yes {
            return Ok(true);
        }
        if !self.interactive {
            return Err(Fail::Needs(format!("{question} Pass --yes to go ahead without being asked.")));
        }
        self.host
            .suspend(|| dialoguer::Confirm::with_theme(&dialoguer::theme::ColorfulTheme::default()).with_prompt(question).default(true).interact())
            .map_err(|e| Fail::Error(e.to_string()))
    }

    /// Loads what the game needs before using its sources, and says what failed to load.
    pub fn prepare(&self, g: &dyn Game) {
        for problem in g.prepare(&self.core) {
            self.out.warn(problem);
        }
    }
}
