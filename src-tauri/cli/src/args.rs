use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

const MODS_HELP: &str = "\
A mod is named by its source and id, `source:id`, with `@version` to pick a version:
  thunderstore:Owner-Name@1.2.3   nexus:266@<file id>   modrinth:sodium
  curseforge:238222               workshop:2009463077
or by its page's address on Thunderstore, Nexus Mods, Modrinth, CurseForge or the Steam
Workshop, or by a Nexus Mods nxm:// link. The source can be left out when only one of the
game's sources has such an id. A mod in the profile can also be named by its name or key.

Exit codes: 0 done, 1 failed, 2 wrong arguments, 3 waiting for you (a download only you can
start, an installer with choices, a question), 4 partly done.";

#[derive(Parser)]
#[command(name = "strata-cli", version, about = "Search, install and update mods, and manage profiles, for the games Strata manages.", after_long_help = MODS_HELP)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args)]
pub struct Global {
    /// The game: valheim, vrising, hades2, grounded2, minecraft, skyrimse, skyrim, rimworld or
    /// conan.
    /// Without it, the game Strata showed last.
    #[arg(short, long, global = true, env = "STRATA_GAME", value_name = "GAME")]
    pub game: Option<String>,
    /// The profile, by name or id. Without it, the game's profile in use.
    #[arg(short, long, global = true, value_name = "PROFILE")]
    pub profile: Option<String>,
    /// Print results as JSON on stdout, and progress as JSON lines on stderr.
    #[arg(long, global = true)]
    pub json: bool,
    /// Answer yes to every question.
    #[arg(short, long, global = true)]
    pub yes: bool,
    /// Never ask anything: stop with exit code 3 where an answer is needed. On when stdin is
    /// not a terminal.
    #[arg(long, global = true)]
    pub no_input: bool,
    /// How many seconds to wait while Strata's window is changing the same game. Without it,
    /// as long as that takes.
    #[arg(long, global = true, value_name = "SECONDS")]
    pub wait: Option<u64>,
    /// Strata's data folder. Without it, STRATA_DATA_DIR, else the app's own.
    #[arg(long, global = true, value_name = "FOLDER")]
    pub data_dir: Option<PathBuf>,
    /// Print only the results.
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Also print what Steam and SteamCMD say.
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// List the games, whether each is installed, and where.
    Games,
    /// Search the game's mod sources.
    Search(SearchArgs),
    /// Show a mod as its source describes it.
    Info(InfoArgs),
    /// List the profile's mods.
    List(ListArgs),
    /// Install mods into the profile, with the mods they need.
    #[command(after_long_help = MODS_HELP)]
    Install(InstallArgs),
    /// Update the profile's mods: the ones named, or all of them.
    Update(UpdateArgs),
    /// Remove mods from the profile.
    Remove(ModsArgs),
    /// Turn mods on in the profile.
    Enable(ModsArgs),
    /// Turn mods off in the profile.
    Disable(ModsArgs),
    /// Download mods' files into a folder, without installing them.
    #[command(after_long_help = MODS_HELP)]
    Download(DownloadArgs),
    /// Put the profile's mods in load order, as the window's Auto-sort does (RimWorld, Conan
    /// Exiles, Skyrim).
    Sort(SortArgs),
    /// List, make, change and switch profiles.
    #[command(subcommand)]
    Profile(ProfileCommand),
    /// Your Nexus Mods, CurseForge and Steam Web API keys and Modrinth token.
    #[command(subcommand)]
    Auth(AuthCommand),
    /// Turn the game's mod sources on and off.
    #[command(subcommand)]
    Source(SourceCommand),
    /// The SteamCMD program that downloads Workshop mods when Steam is not running.
    #[command(subcommand)]
    Steamcmd(SteamCmdCommand),
    /// Print a shell completion script.
    Completions {
        shell: clap_complete::Shell,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SortBy {
    Relevance,
    Downloads,
    Rating,
    Updated,
    Created,
    Name,
}

#[derive(Args)]
pub struct SearchArgs {
    /// What to look for. Without it, the most popular mods.
    pub text: Vec<String>,
    /// Search only this source.
    #[arg(short, long)]
    pub source: Option<String>,
    #[arg(long, value_enum, default_value = "relevance")]
    pub sort: SortBy,
    /// Only mods in this category (a Workshop tag on the Workshop). Repeat for any of several.
    #[arg(long = "category", value_name = "CATEGORY")]
    pub categories: Vec<String>,
    /// Minecraft: only mods for this game version.
    #[arg(long, value_name = "VERSION")]
    pub game_version: Option<String>,
    /// Minecraft: only mods for this loader (fabric, forge, neoforge, quilt). Repeat for any of several.
    #[arg(long = "loader", value_name = "LOADER")]
    pub loaders: Vec<String>,
    /// The kind of content: a Modrinth project type (mod, resourcepack, shader, datapack) or a
    /// CurseForge class id.
    #[arg(long)]
    pub kind: Option<String>,
    /// How many mods per source.
    #[arg(short = 'n', long, default_value_t = 20)]
    pub limit: usize,
    /// Which page of results, from 1.
    #[arg(long, default_value_t = 1)]
    pub page: usize,
    /// Only mods the profile has.
    #[arg(long, conflicts_with = "not_installed")]
    pub installed: bool,
    /// Only mods the profile does not have.
    #[arg(long)]
    pub not_installed: bool,
}

#[derive(Args)]
pub struct InfoArgs {
    #[arg(value_name = "MOD")]
    pub name: String,
    /// List every version.
    #[arg(long)]
    pub versions: bool,
    /// Print the version's README.
    #[arg(long, conflicts_with = "changelog")]
    pub readme: bool,
    /// Print the version's changelog.
    #[arg(long)]
    pub changelog: bool,
}

#[derive(Args)]
pub struct ListArgs {
    /// Only the mods that are on.
    #[arg(long)]
    pub on: bool,
    /// Check the sources for newer versions, and list only the mods that have one.
    #[arg(long, conflicts_with = "issues")]
    pub updates: bool,
    /// List the problems the profile has instead.
    #[arg(long)]
    pub issues: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Fomod {
    /// Ask on the terminal.
    Ask,
    /// Take the installer's own choices.
    Defaults,
}

#[derive(Args)]
pub struct InstallArgs {
    #[arg(value_name = "MOD", required_unless_present = "file")]
    pub mods: Vec<String>,
    /// Leave out the mods they need.
    #[arg(long)]
    pub no_deps: bool,
    /// Only show what would be installed.
    #[arg(long)]
    pub dry_run: bool,
    /// Install from an archive or file on disk instead.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["mods", "no_deps"])]
    pub file: Option<PathBuf>,
    /// With --file: the mod the file is, so Strata can update it later.
    #[arg(long = "as", value_name = "MOD", requires = "file")]
    pub as_mod: Option<String>,
    /// How to answer a Skyrim or Grounded 2 mod's installer (FOMOD).
    #[arg(long, value_enum, default_value = "ask")]
    pub fomod: Fomod,
}

#[derive(Args)]
pub struct UpdateArgs {
    #[arg(value_name = "MOD")]
    pub mods: Vec<String>,
    /// Only show what would be updated.
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long, value_enum, default_value = "ask")]
    pub fomod: Fomod,
}

#[derive(Args)]
pub struct ModsArgs {
    #[arg(value_name = "MOD", required = true)]
    pub mods: Vec<String>,
}

#[derive(Args)]
pub struct SortArgs {
    /// RimWorld: alphabetical or keepOrder, after the rules (without it, RimWorld's setting).
    /// Skyrim, only for the profile in use: masters (the default) or loot, which opens LOOT.
    #[arg(long)]
    pub method: Option<String>,
    /// Only show what would move.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub struct DownloadArgs {
    #[arg(value_name = "MOD", required = true)]
    pub mods: Vec<String>,
    /// The folder to put them in.
    #[arg(long, value_name = "FOLDER")]
    pub to: PathBuf,
}

#[derive(Subcommand)]
pub enum ProfileCommand {
    /// List the game's profiles.
    List,
    /// Show a profile.
    Show { profile: Option<String> },
    /// Make a profile.
    Create {
        name: String,
        /// Copy this profile's mods and settings.
        #[arg(long, value_name = "PROFILE")]
        copy_of: Option<String>,
        /// A choice the game offers, such as RimWorld's isolated=true. Repeat for several.
        #[arg(long = "set", value_name = "KEY=VALUE")]
        options: Vec<String>,
        /// Also switch to it.
        #[arg(long = "use")]
        switch: bool,
    },
    /// Rename a profile.
    Rename { profile: String, name: String },
    /// Move a profile to Strata's trash.
    Delete { profile: String },
    /// Switch to a profile, as the window's profile switch does.
    Use { profile: String },
    /// Print a profile's folder.
    Path { profile: Option<String> },
    /// Print a code others can make the same profile from, or write it to a file. The code holds
    /// the profile itself, so nothing is uploaded.
    Share {
        profile: Option<String>,
        /// The settings to put in. Ones that look like a password or token always stay out.
        #[arg(long, value_enum, default_value_t = ShareSettings::Changed)]
        settings: ShareSettings,
        /// The .strata file to write, for a profile whose code is too long to paste.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Export a profile for other programs: RimWorld as a mod list, or its code without a file,
    /// Valheim, V Rising and Hades II as an r2modman .r2z file.
    Export {
        profile: Option<String>,
        /// The file to write.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Make a profile from a code or .strata file, or from the game's other forms: RimWorld mod
    /// lists, saves and Workshop collections; r2modman and Gale codes, .r2z files and profile
    /// folders for Valheim, V Rising and Hades II.
    Import {
        /// The code, file, folder or link. - reads a code from stdin.
        from: String,
        /// The new profile's name.
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ShareSettings {
    /// The settings that are not at their default.
    Changed,
    /// Only the mods.
    None,
    /// Also the files that do not say what their defaults are, whole.
    All,
}

#[derive(Subcommand)]
pub enum AuthCommand {
    /// Show which keys are saved.
    Status {
        /// Also ask each site whether it still takes its key.
        #[arg(long)]
        check: bool,
    },
    /// Save your Nexus Mods API key.
    Nexus(KeyArgs),
    /// Save your CurseForge API key.
    Curseforge(KeyArgs),
    /// Save your Modrinth personal access token.
    Modrinth(KeyArgs),
    /// Save your Steam Web API key, for Workshop search.
    Steam(KeyArgs),
}

#[derive(Args)]
pub struct KeyArgs {
    /// Forget the saved key instead. The key is read from a hidden prompt, or from stdin when
    /// stdin is not a terminal.
    #[arg(long)]
    pub clear: bool,
}

#[derive(Subcommand)]
pub enum SourceCommand {
    /// List the game's sources and whether each is on.
    List,
    /// Turn a source on.
    Enable { id: String },
    /// Turn a source off.
    Disable { id: String },
}

#[derive(Subcommand)]
pub enum SteamCmdCommand {
    /// Download or update Strata's own copy of SteamCMD.
    Setup,
    /// Print the SteamCMD program in use, or set it.
    Path {
        /// The program to use instead of Strata's own copy.
        path: Option<String>,
        /// Go back to Strata's own copy.
        #[arg(long, conflicts_with = "path")]
        reset: bool,
    },
}
