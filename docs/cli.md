# Command line (strata-cli)

`strata-cli` does from a terminal what Strata's window does for mods and profiles: search the
game's mod sources, install and update mods with the mods they need, turn them on and off, and
make, switch, share, export and import profiles. It works on Windows, Linux and macOS, for every game
Strata manages, and it reads and writes the same data as the window, so the two can be used side
by side.

## Getting it

It comes with Strata:

- **Windows:** the installer puts `strata-cli.exe` beside Strata and adds that folder to your PATH:
  open a new terminal and type `strata-cli --help`. Uninstalling takes it off the PATH again.
- **Linux:** the `.deb` installs `/usr/bin/strata-cli`. The AppImage cannot put it where a
  terminal finds it; use the archive below.
- **macOS:** it is inside `Strata.app`. **Settings → Command line** shows the one command that
  links it into `/usr/local/bin`, with a copy button.

Each [release](https://github.com/MidnightsFX/Strata-ModManager/releases/latest) also has it alone,
for servers and computers without the app: `strata-cli_<version>_x64-windows.zip` (with
`steam_api64.dll`, which it needs to download Workshop mods through Steam),
`strata-cli_<version>_universal-macos.tar.gz`, and `strata-cli_<version>_x86_64-linux.tar.gz`,
which needs nothing installed and runs on any Linux. Unpack it anywhere; it updates by downloading
a newer one.

To build it from the source instead (in `src-tauri`): `cargo build --release -p strata-cli`.

## Picking the game and profile

Every command works on one game and one of its profiles:

- `-g`, `--game`: `valheim`, `vrising`, `hades2`, `grounded2`, `minecraft`, `skyrimse`, `skyrim`,
  `rimworld` or `conan`. Without it, `STRATA_GAME`, else the game the window showed last.
- `-p`, `--profile`: a profile's name or id. Without it, the game's profile in use.

```
strata-cli -g valheim search "epic loot"
strata-cli -g valheim -p "Modded run" install RandyKnapp-EpicLoot
```

## Commands

| Command | What it does |
|---|---|
| `games` | The games, whether each is installed, and where. |
| `search [text]` | Searches the game's sources. `--source`, `--sort relevance\|downloads\|rating\|updated\|created\|name`, `--category` (a Workshop tag on the Workshop), `--game-version` and `--loader` (Minecraft), `--kind`, `-n`/`--limit`, `--page`, `--installed`, `--not-installed`. |
| `info <mod>` | A mod as its source describes it: version, what it needs, its page. `--versions` lists every version; `--readme` and `--changelog` print them. |
| `list` | The profile's mods. `--on` only the ones that are on; `--updates` checks for newer versions; `--issues` lists the profile's problems. |
| `install <mod>...` | Installs mods with what they need. `--no-deps` leaves those out, `--dry-run` only shows what would happen. |
| `install --file <archive> [--as <mod>]` | Installs a file you downloaded. `--as` says which mod it is, so Strata can update it later; Skyrim and Grounded 2 take files from no source too. |
| `update [<mod>...]` | Updates the mods named, or every mod. `--dry-run` only shows what would change. |
| `remove <mod>...` | Takes mods out of the profile. |
| `enable <mod>...`, `disable <mod>...` | Turns mods on or off. |
| `download <mod>... --to <folder>` | Saves mods' files into a folder without installing them. Workshop items need SteamCMD. |
| `sort` | Puts the profile's mods in load order, as the window's Auto-sort does: RimWorld, Conan Exiles and Skyrim. Lists the mods that moved, the rules it had to leave out, and the problems still left. `--dry-run` only shows what would move. `--method alphabetical\|keepOrder` for RimWorld (without it, its setting); `--method masters\|loot` for Skyrim, which sorts by masters unless you ask for LOOT. |
| `profile list`, `show`, `path` | The game's profiles, one profile, its folder. |
| `profile create <name>` | Makes a profile. `--copy-of <profile>` copies one; `--set key=value` passes a choice the game offers (`--set isolated=true` for RimWorld, `--set setup.version=1.21.1 --set setup.loader=fabric` for Minecraft); `--use` switches to it. |
| `profile rename <profile> <name>`, `profile delete <profile>` | Delete moves the profile to Strata's trash; it refuses the profile in use and the last one. |
| `profile use <profile>` | Switches to it, as the window's profile switch does (RimWorld, Conan and Skyrim write their mod lists for the game). |
| `profile share [<profile>] [--settings changed\|none\|all] [--out <file>]` | Prints a code that holds the profile, or writes it to a `.strata` file. It has the settings you changed; `all` adds the files that do not say what their defaults are, whole, and `none` leaves settings out. Settings that look like a password or token always stay out. |
| `profile import <from> [--name <name>]` | Makes a profile from a code or `.strata` file; `-` reads a code from stdin, for one too long to paste. Also RimWorld's exported files, saves, older codes and Workshop collections, and for Valheim, V Rising and Hades II r2modman and Gale codes, `.r2z` files and profile folders. |
| `profile export [<profile>] [--out <file>]` | For other programs. RimWorld: a `.json` or `ModsConfig.xml`-style file, or without `--out` a code with only the mods. Valheim, V Rising and Hades II: an r2modman `.r2z` file. |
| `auth status [--check]` | Which keys are saved; `--check` asks each site whether it still takes its key. |
| `auth nexus\|curseforge\|modrinth\|steam [--clear]` | Saves a key, read from a hidden prompt or from stdin, never from the command line: `strata-cli auth curseforge < key.txt`. |
| `source list`, `source enable <id>`, `source disable <id>` | The game's mod sources, as in Settings → Mod sources. |
| `steamcmd setup`, `steamcmd path [<program>] [--reset]` | Sets up Strata's copy of SteamCMD, or uses another. |
| `completions <shell>` | A completion script for bash, zsh, fish, PowerShell or elvish. |

## Naming a mod

- `source:id`, with `@version` to pick a version: `thunderstore:ValheimModding-Jotunn@2.20.0`,
  `nexus:266@<file id>`, `modrinth:sodium`, `curseforge:238222` (or its slug, `curseforge:jei`),
  `workshop:2009463077`.
- Without the source, when one of the game's sources has such an id: `ValheimModding-Jotunn`,
  `Owner-Name-1.2.3` as Thunderstore lists dependencies, a Workshop id.
- A mod's page: Thunderstore, Nexus Mods, Modrinth, CurseForge or the Steam Workshop.
- An `nxm://` link from Nexus Mods' **Mod Manager Download** button, which lets a free account
  download.
- For mods already in the profile (`remove`, `enable`, `update`…), their name or key as `list`
  shows them also works.

## Questions and downloads only you can do

- When more than one mod would be installed, or a mod needs something no source has, Strata asks
  first. `-y`/`--yes` answers yes.
- A Skyrim or Grounded 2 mod's installer (FOMOD) asks its questions on the terminal.
  `--fomod defaults` takes the installer's own choices instead.
- Nexus Mods lets only Premium members download from apps. For anyone else Strata prints each
  mod's page: download the file there, then run the same command again (Strata finds it in your
  Downloads folder), or pass the `nxm://` link. CurseForge mods whose authors keep them off apps
  work the same way.
- Without a terminal (`--no-input`, or stdin from a pipe or a file) nothing is asked: a command
  that needs an answer stops with exit code 3 and says what to pass.

## Output for scripts

`--json` prints the result as JSON on stdout: the same shapes the window uses (a profile's mods,
an install plan, search results grouped by source). Progress, notes, warnings and errors go to
stderr as one JSON object per line, each with an `event` field.

| Exit code | Meaning |
|---|---|
| 0 | Done. |
| 1 | Failed. |
| 2 | Wrong arguments: an unknown game, source or option. |
| 3 | Needs you: a download only you can start, an installer's choices, a question without `--yes`. |
| 4 | Partly done: some mods failed, the others were installed. |

## With the window open

The window and `strata-cli` never change one game at the same time: whichever starts second
waits, and `strata-cli` says "Waiting for Strata to finish changing Valheim…". `--wait <seconds>`
gives up after that long, with exit code 1. After `strata-cli` changes a game, an open window
reloads it. If the window has unsaved changes to the same list, it says so, and saving them is
refused rather than undoing what `strata-cli` did.

## Differences from the window

- Steam Workshop search (RimWorld, Conan Exiles) needs a
  [Steam Web API key](https://steamcommunity.com/dev/apikey): `strata-cli auth steam`.
- Workshop mods download through Steam when it is running on Windows, otherwise through SteamCMD
  (`strata-cli steamcmd setup`).
- Turning a RimWorld or Conan mod on puts it at the end of the load order; `sort` puts it in its
  place.
- Skyrim sorts only the profile in use. With LOOT (`sort --method loot`) the profile goes into the
  game folder while LOOT sorts, and LOOT stays open in its own window when it finds a problem,
  until you close it.
- `--data-dir` (or `STRATA_DATA_DIR`) points it at another data folder, as for the window.
