# Development

Built with [Tauri 2](https://v2.tauri.app): the scanning, rules, sorting, downloads and Steam work
run in Rust, and the UI is React in the system webview (WebView2 on Windows, WebKit elsewhere). On
this machine it reads about 500 RimWorld mods in about 60 ms, checks or sorts a 165-mod list in
under a millisecond, and loads Thunderstore's whole Valheim listing (15,000 packages) in about a
second.

## Building

Needs Node.js and Rust (stable). On Windows, also the Visual Studio C++ build tools (Rust's MSVC
toolchain). On macOS, also Xcode's command line tools (`xcode-select --install`). On Linux, also
the libraries Tauri builds against; on Debian or Ubuntu:

```bash
sudo apt install build-essential libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf
```

```bash
npm install
```

```bash
npm run dev
```

```bash
npm test
```

```bash
npm run build
```

- `npm run dev` starts the app with hot reload.
- `npm test` runs the Rust unit tests of every crate. They include the modpack definitions in
  `src-tauri/core/tests/fixtures/modpack-definitions.json`, a file Strata Mod Host keeps an
  identical copy of: change both together. The log readers' tests read the sample logs in
  `src-tauri/core/tests/fixtures/logs/`, written in the exact words BepInEx, Hell2Modding, Fabric, Forge and
  Minecraft's crash reports use.
- `npm run build` runs `scripts/build.mjs`: it builds strata-cli for the target into
  `src-tauri/binaries/strata-cli-<target triple>` (both Mac architectures and the two joined with
  `lipo` for `universal-apple-darwin`), then `tauri build` with `tauri.bundle-cli.conf.json`, which
  bundles it beside the app: next to `strata.exe` on Windows, where the installer's hooks
  (`src-tauri/windows/installer-hooks.nsh`) run `strata-cli --add-to-path` and
  `--remove-from-path` to put that folder on the user's PATH, in `/usr/bin` from the `.deb`, and in
  `Strata.app/Contents/MacOS`. `npm run dev` and the tests need no strata-cli build.
- `cargo run -p strata-cli -- <command>` (in `src-tauri`) builds and runs the command line;
  `cargo test -p strata-cli --test live -- --ignored` runs it against the real mod sites, on a
  data folder of its own.
- `npm run build` builds for the system it runs on: the Windows installer in
  `src-tauri/target/release/bundle/nsis/`, on Linux a `.deb` and an AppImage, or on macOS the app
  and a `.dmg`, in `src-tauri/target/release/bundle/`. A build made in WSL is a Linux build. On a
  Mac, `npm run build -- --target universal-apple-darwin` (after `rustup target add
  aarch64-apple-darwin x86_64-apple-darwin`) builds one app for Apple Silicon and Intel, as the
  release does.
- `npm run typecheck` type-checks the UI.

If PowerShell refuses to run `npm` because scripts must be signed, type `npm.cmd` instead.

On Windows, `scripts\build.ps1` runs the whole build the way the Release workflow does: it checks
that `package.json`, `Cargo.toml` and `tauri.conf.json` agree on the version, reinstalls the npm
packages from `package-lock.json`, type-checks and builds the UI, runs the Rust tests, then builds
the installer. It stops at the first step that fails, and won't reinstall the npm packages while
another build or `npm run dev` has them open. `-SkipInstall` keeps `node_modules` as it is and
`-SkipTests` leaves the tests out.

```powershell
.\scripts\build.ps1
```

`cargo test --workspace --release -- --ignored --nocapture` (in `src-tauri`) also runs tests against this
machine: it scans the RimWorld install and sorts its current mod list (read only), finds Valheim,
downloads the Thunderstore and Hexium listings, builds a Valheim test profile with BepInEx and a few
mods, imports a Gale and an r2modman profile, shares the Valheim and RimWorld
profiles in `STRATA_TEST_DIR` as codes (put a copy of Strata's data folder there) and imports them
again, searches Nexus Mods, stores a test secret in Windows'
Credential Manager, sets up SteamCMD and installs a small Steam app with it, reads the Conan Exiles
install and its `modlist.txt` (read only), asks Steam what its Workshop mods require and downloads
one with SteamCMD, writes Fabric and Quilt version files, installs a Minecraft mod with what it
needs from Modrinth and finds an update for it, and, when a CurseForge key is saved in Settings (or
set in `CURSEFORGE_API_KEY`, or as a `CURSEFORGE_API_KEY='…'` line in a `.env` at the repo root,
which git ignores), searches CurseForge, reads a mod's files and dependencies, checks a downloaded
file's fingerprint, finds a file only the user can download, and installs an old NeoForge mod into a
Minecraft profile and finds its update. It also reads SkyUI's files on Nexus Mods for both Skyrim
editions, finds both Skyrim installs (read only) and sets up LOOT from its newest release. The
Valheim, Conan, Minecraft, Skyrim and SteamCMD ones write only
into `STRATA_TEST_DIR` (or a temp folder); the test profile they build carries a
`valheim-autotest.txt`, so ValheimAutoTest can start the game or a dedicated server with it.

## Releases

The *Release* workflow (`.github/workflows/release.yml`) builds the Windows installer, a Linux
`.deb` and AppImage, and a macOS `.dmg` on GitHub's machines, runs the tests on each system, and
publishes the files with their checksums as a GitHub release for the version. Each bundles
strata-cli, and `strata-cli_<version>_*` archives hold it alone: for Windows with
`steam_api64.dll` and the installer's own (signed) copy, for macOS the universal program, and for
Linux a static `x86_64-unknown-linux-musl` build, which the workflow runs in a bare Debian container. The *Tests* workflow
(`.github/workflows/test.yml`) runs the same tests on Windows, Linux and macOS for every push to
`main` and every pull request, so a failure on only one system shows up before a release is tagged.

1. Set the new version in `package.json` (and `package-lock.json`), the `[workspace.package]`
   section of `src-tauri/Cargo.toml`, which all three crates take, and `src-tauri/tauri.conf.json`.
   Any `cargo` command then updates `Cargo.lock`.
2. Add a `**<version>**` line and its `- ` bullets at the top of `CHANGELOG.md`. The release notes
   start with that section; `latest.json` carries it and every older one, so the app can show what
   each version changed since the one installed.
3. Commit and push.
4. Run `npm run release`. It checks that the three versions agree, that everything is committed and
   pushed, and that the version has no release yet. Then it tags the commit `v<version>` and pushes
   the tag, which starts the workflow. `npm run release -- --dry-run` only checks.

The workflow can also be started from the repository's *Actions* tab (*Release → Run workflow*),
which tags the commit itself. A version with a suffix, such as `1.2.0-beta.1`, is published as a
pre-release. The Windows installer is code-signed only when [Windows code
signing](#windows-code-signing) is turned on, which it isn't yet; unsigned, SmartScreen may warn
before it runs, and Smart App Control blocks it. The Mac app is signed ad hoc rather than with an
Apple Developer ID and is not notarized, so macOS refuses to open it until the user clicks **Open
Anyway** in *System Settings → Privacy & Security*.

Last, the workflow posts the version's changelog section and a link to the release in Discord, with
`scripts/announce-release.mjs`. It needs the repository secret `DISCORD_WEBHOOK_URL` (*Settings →
Secrets and variables → Actions*), the address of a webhook made in the channel's *Integrations*
settings; without it nothing is posted. Pre-releases aren't announced. If only this job fails, the
release is already out, and *Re-run failed jobs* posts the message again.
`node scripts/announce-release.mjs <version> <release page> CHANGELOG.md` prints the message
without posting it when the variable isn't set.

### Updates

A built copy of Strata looks for a new version a few seconds after it starts and every six hours,
by reading `latest.json` from the latest release (`plugins.updater` in `tauri.conf.json`). When the
version there is newer, a button at the top right of every page and **Settings → Updates** offer it,
with the `CHANGELOG.md` section of each version after the one running. **Update and restart** downloads the file for the system, checks its signature, installs it and
starts the app again: on Windows the installer runs on its own with a progress bar and starts the
app when done, on Linux the AppImage is replaced where it is, and the `.deb` is installed after a
password prompt. On macOS the app is replaced with the one in the release's `.app.tar.gz`. Copies started with `npm run dev` never update. A pre-release is never the
latest release, so it is not offered.

The Release workflow signs each file with `tauri signer sign`, and `scripts/updater-manifest.mjs`
writes `latest.json` from the signatures. The app installs a file only if it is signed by the
private key whose public half is `plugins.updater.pubkey`, for the version `latest.json` names. The
key is kept in two repository secrets (*Settings → Secrets and variables → Actions*):

- `TAURI_SIGNING_PRIVATE_KEY`: the contents of the key file. It was made with
  `npx tauri signer generate -w %USERPROFILE%\.tauri\strata-updater.key`.
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password, only if it has one (that key has none).

Without the key secret the workflow stops at its first step. Keep a copy of the key file somewhere
safe: if it is lost, no release can update the copies already installed. A new key (its `.pub` file
goes into `pubkey`) only reaches those who install a release made with it by hand.

### Windows code signing

Windows' Smart App Control blocks any program that Microsoft's cloud doesn't already know, unless it
has a valid signature, and it checks each program and library the installer unpacks as well as the
installer. The Release workflow can sign the Windows build with [Azure Artifact
Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart). It is off until the
repository variable `WINDOWS_SIGNING` is `true`; until then the installer is built unsigned, the
release notes say so, and the settings below are ignored, so they can be added ahead of time. All
of them go under *Settings → Secrets and variables → Actions*:

- Secrets `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and `AZURE_CLIENT_SECRET`: an app registration
  that has the *Artifact Signing Certificate Profile Signer* role on the certificate profile.
- Variables `ARTIFACT_SIGNING_ENDPOINT` (the account URI on the signing account's *Overview* page,
  such as `https://eus.codesigning.azure.net`), `ARTIFACT_SIGNING_ACCOUNT` (the account's name)
  and `ARTIFACT_SIGNING_PROFILE` (the certificate profile's name).

With `WINDOWS_SIGNING` set to `true` and any of these missing, the workflow stops at its first job
and names them. To sign, the workflow installs
[artifact-signing-cli](https://github.com/levminer/trusted-signing-cli) and hands Tauri a
`signCommand` that runs it, so `strata.exe`, the installer's NSIS plugins, its uninstaller and the
installer are each signed and timestamped. `scripts/check-signatures.ps1` then looks inside the
installer and stops the release if any program or library in it lacks a valid, timestamped
signature. Builds made on your own machine stay unsigned.

A signature doesn't come with SmartScreen reputation: SmartScreen may still warn about the first
signed releases until enough people have run them.

## Layout

```
src/                     UI (React + TypeScript)
  api.ts                 typed wrappers for the commands every game shares
  bindings/              types written from the Rust structs by `cargo test` (ts-rs); delete a file
                         by hand when its type goes away
  shell/                 the window: the game shown, the page last shown in each game, jobs and
                         messages (store.ts), which the sidebar's activity area shows above Launch
                         (Activity.tsx; the Workshop webview never covers the sidebar), the strip
                         of game icons in the user's order with each game's problems, updates and
                         running server (GameStrip.tsx, summary.tsx), the first-start setup
                         (Onboarding.tsx: the games to show, profiles to import, a short tour), the
                         start-up import from other mod managers (imports.tsx holds what both use),
                         a page's unsaved edits (unsaved.tsx: `useUnsaved` shows the Save bar and
                         asks before the page, profile or game is left), and Strata's own updates
                         (update.tsx)
  pages/                 the pages games share: Mods, OrderedMods (a list whose order matters),
                         Browse (each game's tabs, then the Steam Workshop site with a bar for the
                         mod shown from Workshop.tsx, then Modrinth and CurseForge from RemoteBrowse.tsx),
                         Profiles, Modpacks, Config, Server and Settings
  mods/                  mod list stores (store.ts; ordered.ts with undo and live checks;
                         workshop.tsx with Steam subscriptions and SteamCMD downloads), drag and
                         drop, the install plan, the dialog for downloads only the user can start,
                         and the log a problem was found in (LogDialog.tsx)
  modpacks/              following and publishing modpacks
  sharing/               the dialogs that share a profile as a code or .strata file and import one,
                         with the games' own ways to import as tabs
  deploy/                what games whose mods Strata puts into the game folder share: their
                         commands (api.ts), stores (store.ts), Mods page parts, settings fields,
                         profile texts, and the FOMOD installer dialog (fomod.tsx)
  bepinex/               what BepInEx games, and Hades II, with a folder per profile share: their
                         commands (api.ts), stores (store.ts), the Mods, Browse, Profiles and
                         Settings parts, the launch, import, r2modman/Gale code, linked-folder and
                         version dialogs, and the GameUi they are built from (index.tsx)
  components/            dialogs, menus, the page toolbar (Toolbar.tsx: what does not fit moves into
                         its "…" menu) and the settings sections games share, and the Config page's
                         text editor (CodeEditor.tsx, CodeMirror) with its JSON and YAML checks
                         and formatting (configText.ts)
  games/registry.ts      every game the UI knows, and what each shared page needs from it
  games/rimworld/        RimWorld's commands (api.ts), store, load order parts and its own pages
  games/valheim/         Valheim on `bepinex/`: its server options
  games/vrising/         V Rising on `bepinex/`: its server options
  games/hades2/          Hades II on `bepinex/`: its mod loader
  games/conan/           Conan Exiles' commands, store, Mods-page parts and server options
  games/minecraft/       Minecraft's commands, store, version and loader dialog, Mods-page parts
  games/skyrim/          both Skyrim editions from one factory (index.tsx) on `deploy/`: the Plugins
                         page's commands, store and parts, and settings with LOOT
  games/grounded2/       Grounded 2's GameUi, all from `deploy/`
src-tauri/               a Cargo workspace of three crates: the window, its core and strata-cli
src-tauri/src/           strata, the window
  lib.rs                 start-up, and the table of every command the UI calls
  app.rs                 the window as the core's host, the active game, the games found and those
                         turned off, whether the first-start setup ran, which game an nxm:// or
                         strata:// link is for, imports from other mod managers, opening web pages
                         and folders
  commands/              the commands the UI calls, each running core code off the UI thread: those
                         every game answers take the game they are for; a game's own start with
                         its id (rimworld.rs, conan.rs, minecraft.rs, skyrim.rs, and bepinex.rs
                         and steam.rs for the games that share them)
  update.rs              finding and installing a new version of Strata from its GitHub releases
  watch.rs               noticing that strata-cli changed a game, and telling the UI to reload it
  workshop_view.rs       the embedded Workshop webview
src-tauri/core/src/      strata-core: the games, sources and profiles, without Tauri, so the window
                         and strata-cli share them
  lib.rs                 its modules, and the helper processes every program on it must answer
                         (`--steam-worker`, `--send-ctrl-c`)
  context.rs             the `Core`: the app without its window, which holds every game and the
                         state each keeps, and reports to its `Host` (the window, or a command line)
  settings.rs            the app's own settings (`app.json`) and where its data folder is
  common/                what every game shares: the Game trait and registry (game.rs), profiles,
                         mods (mods.rs), load order (order.rs), settings files (config.rs), the
                         dedicated server (server.rs), processes and launch plans (process.rs),
                         the lock that keeps the window and strata-cli from changing one game at
                         once (ops.rs), imports, and what a game's logs say about its mods (trouble.rs: problems
                         from findings, matching names in a log to mods, the log viewer, the
                         problems the user hid, and noticing when a game or server Strata
                         started quits)
  common/bepinex/        BepInEx games, and Hades II, with a folder per profile: what each game says
                         about itself (`Def`) and its `Game` (mod.rs), what sets a mod loader apart
                         (`ModLoader`, loader.rs), profiles, install rules, scanning,
                         launching and Doorstop (game.rs), the loader copy (deploy.rs), local mods,
                         imports, making r2modman/Gale codes and .r2z files (r2code.rs), config
                         files, the BepInEx log (logs.rs), and the `bepinex_*` commands (commands.rs)
  common/deploy/         games whose mods are archives kept once each in a mods folder and put into
                         the game folder: the engine and its `Hooks`, each game's own part
                         (mod.rs), installs from Nexus Mods and disk (install.rs), FOMOD installers
                         (fomod.rs), the installed mods (store.rs), and hard links or copies into
                         the game folder (place.rs)
  games/                 the list of games (mod.rs), one folder each
  games/rimworld/        About.xml parsing, mod scanning, ModsConfig.xml, saves, game paths, launch,
                         imports, the rule graph and sorting (sorter.rs), community and user rules
                         (rules.rs), problem checks (issues.rs), profiles and old share codes
                         (profiles.rs), the shared mods interface (mods.rs), and its commands
                         (commands.rs)
  games/valheim/         Valheim on `common/bepinex`: its `Def` (mod.rs), and the
                         dedicated server's options and joining a server (server.rs)
  games/vrising/         V Rising on `common/bepinex`: its `Def` (mod.rs) and the server's options
                         (server.rs)
  games/hades2/          Hades II on `common/bepinex`: its `Def` and Hell2Modding's `ModLoader`
                         (mod.rs), and Hell2Modding's log (logs.rs)
  games/conan/           game paths and edition (game.rs), what a pak says about itself (pak.rs),
                         scanning (scan.rs), modlist.txt, required mods from Steam (required.rs),
                         problem checks, the dedicated server, the shared mods interface (mods.rs),
                         and its commands (commands.rs)
  games/minecraft/       launcher detection and loaders (game.rs), what a jar or pack says about
                         itself (jar.rs), scanning and problem checks (scan.rs), choosing files on
                         Modrinth and CurseForge (install.rs), Mojang, Fabric and Quilt versions
                         and the launcher's installations (launcher.rs), the game log and crash
                         reports (logs.rs), and its commands
  games/skyrim/          both editions in one module on `common/deploy`: game paths and stores
                         (game.rs), plugin headers (plugin.rs), plugins.txt and checks
                         (loadorder.rs), archive layouts (layout.rs), LOOT (loot.rs), and its
                         hooks and Plugins page commands (commands.rs)
  games/grounded2/       Grounded 2 on `common/deploy`: game paths, UE4SS checks and hooks (mod.rs),
                         and where each kind of mod's files go (layout.rs)
  games/*/modpack.rs     a game's side of modpacks, its PackGame; `common/bepinex` and
                         `common/deploy` each have one for all their games
  modpack/               the modpack definition, the two formats Mod Host stores (wire.rs) and the
                         share codes and .strata files that carry one without a server (code.rs), the
                         3-way merge (merge.rs), what a new revision changes (publish.rs), the
                         engine that follows and publishes for any PackGame (engine.rs), and
                         sharing a profile as a code and importing one (share.rs)
  sources/               where mods come from, each a ModSource (mod.rs): package listings
                         (index.rs), search, dependencies, Thunderstore, Nexus Mods, CurseForge
                         (curseforge.rs), Modrinth (modrinth.rs), downloads only the user can
                         start (pending.rs), READMEs,
                         Strata Mod Host modpacks and sign-in (modhost.rs)
  formats/               settings files: BepInEx .cfg and Unreal-style .ini (ini.rs), and the
                         Windows-1252 text of older games' files (cp1252.rs)
  files.rs               file helpers for profiles and the package cache
  secrets.rs             API keys and tokens in the system keyring
  net.rs, archive.rs     downloads, and unpacking zip, 7z and rar
  steam/                 Steam library and .vdf parsing, Web API and Workshop search (webapi.rs),
                         SteamCMD, subscriptions (client.rs), getting Workshop items
                         (workshop_jobs.rs), the Workshop as one library that profiles list
                         (shared_library.rs), and the Steam commands every game shares (commands.rs)
src-tauri/core/data/     bundled community rules (CC0)
src-tauri/core/tests/    the sample files the unit tests read
src-tauri/cli/           strata-cli, the command line, on strata-core alone: the Tests workflow
                         fails if anything of Tauri's reaches it
  src/args.rs            its commands and options
  src/host.rs            what the core reports: progress bars, JSON lines, FOMOD questions
  src/modarg.rs          what a <mod> argument names: source:id@version, a page, an nxm:// link
  src/search.rs, mods.rs, profile.rs, setup.rs
                         the commands, each calling the same core functions as the window
  tests/                 the program run against a data folder of its own (live.rs downloads)
src-tauri/tauri.*.json   app settings; the .windows, .linux and .macos files pick each system's bundles
scripts/build.ps1        the full Windows build, tests included
scripts/check-signatures.ps1
                         checks that a signed Windows build's programs and libraries are all signed
scripts/release.mjs      tags a release (npm run release)
scripts/updater-manifest.mjs
                         writes a release's latest.json, which the app reads to find updates
CHANGELOG.md             what each version changed; the release notes start with its section
.github/workflows/       the Tests workflow (every push to main and pull request) and the Release workflow
```

## Adding a game

A game is a Rust module and a UI module. The shared commands, pages and sources work with any game
that has the capabilities they need, so a new game writes only what is its own.

1. **Rust:** `src-tauri/core/src/games/<id>/mod.rs` declares a `static DEF: GameDef` (its name, its
   Thunderstore and Mod Host community, and `sources`: the Steam Workshop app, Nexus Mods domain
   or CurseForge game id its mods come from) and a type that implements `Game`, added to
   `games/mod.rs`.
   - Every game: `manage` (keeps its own state in the `Core`, by type), `detect`, `data_dir`,
     `switch_profile`, `create_profile`, `launch`, and `reread`, which forgets what it keeps in
     memory that strata-cli may have changed on disk (its settings, the mods it found). Game code takes the `Core`, never Tauri's
     `AppHandle`: it reports progress through `Core::emit` and lets the window show its files
     with `Core::allow_files`. `prepare` loads what the window loads when it shows the game
     (package listings, the mods on disk) for strata-cli, which goes straight to searching or
     installing. The settings file must keep `activeProfile` and `disabledSources`, which
     `active_profile` and `set_sources_off` read and write.
   - Its own commands, if the shared ones are not enough: plain functions in its `commands.rs`
     that take the `Core`, and in `src-tauri/src/commands/<id>.rs` a `#[tauri::command]` named
     `<id>_…` for each, which runs it with `on_core` and is listed in `src-tauri/src/lib.rs`.
   - Capabilities, each a trait in `common/` that `Game` hands out with `Some(self)`: `mods()`
     (`ModsOps`: install, update, turn on and off; a game whose profiles list mods from one Steam
     Workshop library implements `SharedLibrary` instead, which gives it `ModsOps`),
     `load_order()` (`LoadOrder`: check and
     sort a list whose order matters), `config()` (`ConfigOps`: settings files), `server()`
     (`ServerOps`: the server program, its Steam app for SteamCMD, how it starts with a profile,
     its options; Strata starts the program hidden and stops it with Ctrl+C to its console, so it
     must be the program that owns the console), `modpacks()` and `importer()`.
   - Changes to a game's profiles and mods hold its `lock_ops()`, which also locks
     `<data>/<id>/strata.lock`, so the window and strata-cli never change one game at once. A save
     of a whole list from the window (RimWorld's and Conan's mod lists, Skyrim's plugins) sends
     the profile's `revision` from when the list was loaded, and `profiles::check_revision`
     refuses it once strata-cli changed the list; the UI then reloads (`unlessStale`).
   - Logs: `logs()` lists a profile's log files from its newest run, each with a parser that turns
     the text into `Finding`s (`common/trouble.rs`): the mod to blame by file, id, name or code
     namespace, a severity, a short text and the lines. The game's scan adds
     `trouble::issues(&data_dir, &files, &mods)` to its problems, which matches findings to the
     profile's mods and caches each file's findings until it changes. It hands back apart, as
     `Scan.hidden`, the problems the user hid, which the game's `hidden-log-problems.json` keeps:
     ignored messages, and dismissals that last while the log's first line (the run's start time)
     is the same. `launch` calls `trouble::after_exit`
     so the Mods page reads the log when the game quits; a dedicated server gets this from
     `common/server.rs`. Without `logs()`, a game simply has no problems from logs.
   - Modpacks: the game implements `PackGame` (`modpack/engine.rs`) in its `modpack.rs`, and the
     engine gives it `ModpackOps`. A `BepGame` has it already, and a game on `common/deploy` hands out
     a `Pack`. Sharing profiles as codes comes with it; `leftovers` says which settings files
     are of mods the profile no longer has, for a game that can tell. Its Mod Host community needs to be among Mod Host's Strata games,
     and in the communities of the shared `modpack-definitions.json`.
   - Mods kept in a mods folder and put into the game folder: the game implements `Hooks`
     (`common/deploy/mod.rs`) for where it is, how an archive's files lay out and where each goes,
     keeps an `Engine` of them in the `Core`, and hands it out from `deploy()`, which the shared
     `deploy_*`, `fomod_*` and `nexus_*` commands use. Its UI builds on `src/deploy/`.
   - BepInEx mods with a folder per profile: the game describes itself in a `common::bepinex::Def`
     (Steam app, program, BepInExPack, r2modman folder, how to join a server, its dedicated
     server; a loader other than BepInEx that takes a profile's folder when the game starts is a
     `ModLoader`, as Hades II's is) and hands out a `BepGame`, which the shared `bepinex_*`
     commands use. Its UI is `createBep` and `bepinexUi` from `src/bepinex/`, with its own server
     options if it has a server.
   - `sources()` gives the `ModSource`s its mods come from: by default the ones its `GameDef`
     names, less those the user turned off (`sources_off`, the `disabledSources` of its
     settings). A game with sources of its own, such as Valheim's package indexes, puts them
     first. Every source answers `search`, which strata-cli uses. A source's `acquire` answers with a download, a Steam subscription, or a `Pending`
     download the user starts on the site, which the Pending dialog finds in the Downloads folder
     and hands to `ModsOps::install_file`.
2. **UI:** `src/games/<id>/index.tsx` exports a `GameUi`, added to `GAMES` in
   `games/registry.ts`. It lists the game's pages, shared ones from `src/pages/` and its own, and
   gives each shared page its part: `profiles`, `mods` or `ordered`, `browse`, `modpacks`,
   `config`, `server`, `workshop` and `settings`, and its `logo` and `useSummary` (the problems
   and updates its icon and Mods page count). The logo is the game's own icon, taken from its
   executable at 64 px into `src/assets/games/`. A game whose mods depend on its version or
   loader gives `browse.useCompat`, which the Modrinth and CurseForge tabs filter by, and
   `browse.install`, and `browse.versions` to list only a project's versions that fit; one that
   installs only some kinds of CurseForge content lists them in `browse.curseforgeKinds`. Settings' *Mod sources* section lists the game's own sources
   (`settings.Sources`) and then its `GameDef` ones, each with a switch. A page or Browse tab with a
   `source` shows only while that source is on, as do the Nexus Mods and CurseForge sections of
   Settings.
3. **Docs and tests:** `docs/<id>.md`, a line in the README and `docs/data.md`, and live tests
   (`#[ignore]`) against a real install.

## Not done yet

- Steam subscriptions on macOS and Linux (the helper is Windows-only for now).
- Valheim on Linux and macOS: browsing, installing and profiles work, but launching with a
  profile, the nxm:// and strata:// link handlers and storing the Nexus key in the system keyring
  are Windows-only. On macOS the game would also have to be re-signed before BepInEx can load
  into it.
- Nexus Mods sign-in through its SSO needs the app registered with Nexus Mods; until then it uses
  your personal API key. Nexus collections are not supported.
- More games; see *Adding a game*.
- Problems from logs for RimWorld (`Player.log` in
  `%USERPROFILE%\AppData\LocalLow\Ludeon Studios\RimWorld by Ludeon Studios`) and Conan Exiles
  (`ConanSandbox\Saved\Logs`). Both use the OrderedMods page, which does not show log problems
  yet. Valheim's own `Player.log` in `LocalLow\IronGate\Valheim` is shared by every profile, and
  the dedicated server's log repeats what the BepInEx log already has, so neither is read.
- Minecraft: installing NeoForge and Forge, the order of resource packs, Modrinth and CurseForge
  modpacks (`.mrpack` and CurseForge zips), imports from other launchers, the server, and holding
  modpack updates while the game runs.
- Skyrim: Nexus collections, BSA archives' contents in file conflicts, Mod Organizer 2
  and Vortex imports, the Microsoft Store edition's folders, and Linux (Proton) paths.
- V Rising: joining a server from the launch options, the server's settings files as
  forms, and Linux. A profile used by both the game and the server works, but the two have
  different code, so BepInEx rebuilds the profile's interop files (about a minute) each time it
  switches between them; keeping interop per program in the profile would avoid that.
- Hades II: Linux (Proton only loads the loader's `d3d12.dll` with `WINEDLLOVERRIDES` set)
  and the Mac version, which Hell2Modding has no build for, and finding the Epic Games and Xbox
  copies, which can be set as the game folder by hand but are untested.
- Grounded 2: problems from its logs and UE4SS's, mods that only change its settings
  files (`Engine.ini`), picking one of several versions an archive holds, and the Xbox app's copy
  of the game (its `WinGRTS` program folder is handled, but finding it, starting it and its
  settings folder are untested).
- strata-cli in the installers: the PATH entry from the Windows installer, the `.deb`'s
  `/usr/bin/strata-cli` and the macOS copy are built by the Release workflow but have not been
  installed and run from a release yet.
- The Linux build is tested to install, start and show its pages on Ubuntu 22.04, but not yet with
  a real RimWorld install. The macOS build has not been tried on a Mac: the places it looks for
  RimWorld (`RimWorldMac.app`), Valheim (`Valheim.app`), the Minecraft Launcher and Gale's and
  r2modman's profiles come from those programs' guides.

## Credits

Ideas from [RimSort](https://github.com/RimSort/RimSort),
[r2modman](https://github.com/ebkr/r2modmanPlus) and [Gale](https://github.com/Kesomannen/gale); the
BepInEx install rules follow Thunderstore's, so profiles stay interchangeable with theirs. The community load order rules and the tier lists
come from RimSort's projects.
