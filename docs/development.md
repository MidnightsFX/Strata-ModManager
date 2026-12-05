# Development

Built with [Tauri 2](https://v2.tauri.app): the scanning, rules, sorting, downloads and Steam work
run in Rust, and the UI is React in the system webview (WebView2 on Windows). On this machine it
reads about 500 RimWorld mods in about 60 ms, checks or sorts a 165-mod list in under a
millisecond, and loads Thunderstore's whole Valheim listing (15,000 packages) in about a second.

## Building

Needs Node.js and Rust (stable). On Windows, also the Visual Studio C++ build tools (Rust's MSVC
toolchain). On Linux, also the libraries Tauri builds against; on Debian or Ubuntu:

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
- `npm test` runs the Rust unit tests.
- `npm run build` builds for the system it runs on: the Windows installer in
  `src-tauri/target/release/bundle/nsis/`, or on Linux a `.deb` and an AppImage in
  `src-tauri/target/release/bundle/`. A build made in WSL is a Linux build.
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

`cargo test --release -- --ignored --nocapture` (in `src-tauri`) also runs tests against this
machine: it scans the RimWorld install and sorts its current mod list (read only), finds Valheim,
downloads the Thunderstore and Hexium listings, builds a Valheim test profile with BepInEx and a
few mods, imports a Gale and an r2modman profile, searches Nexus Mods, stores a test secret in
Windows' Credential Manager, sets up SteamCMD and installs a small Steam app with it, and, when a
CurseForge key is saved in Settings (or set in `CURSEFORGE_API_KEY`), searches CurseForge, reads a
mod's files and dependencies, checks a downloaded file's fingerprint and finds a file only the
user can download. The Valheim and SteamCMD ones write only into `STRATA_TEST_DIR` (or a temp
folder); the test profile they build carries a `valheim-autotest.txt`, so ValheimAutoTest can start
the game or a dedicated server with it.

## Releases

The *Release* workflow (`.github/workflows/release.yml`) builds the Windows installer, a Linux
`.deb` and a Linux AppImage on GitHub's machines, runs the tests on both systems, and publishes the
files with their checksums as a GitHub release for the version.

1. Set the new version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. Commit and push.
3. Run `npm run release`. It checks that the three versions agree, that everything is committed and
   pushed, and that the version has no release yet. Then it tags the commit `v<version>` and pushes
   the tag, which starts the workflow. `npm run release -- --dry-run` only checks.

The workflow can also be started from the repository's *Actions* tab (*Release → Run workflow*),
which tags the commit itself. A version with a suffix, such as `1.2.0-beta.1`, is published as a
pre-release. The Windows installer is not code-signed, so SmartScreen may warn before it runs.

## Layout

```
src/                     UI (React + TypeScript)
  api.ts                 typed wrappers for the commands every game shares
  bindings/              types written from the Rust structs by `cargo test` (ts-rs); delete a file
                         by hand when its type goes away
  shell/                 the window: the game shown, the page, toasts and the busy pill (store.ts),
                         the sidebar, and the start-up import from other mod managers
  pages/                 the pages games share: Mods, OrderedMods (a list whose order matters),
                         Browse (each game's tabs, and CurseForge), Profiles, Modpacks, Config,
                         Server and Settings
  mods/                  mod list stores (store.ts; ordered.ts with undo and live checks), drag and
                         drop, the install plan and the dialog for downloads only the user can start
  modpacks/              following and publishing modpacks
  components/            dialogs, menus and the settings sections games share
  games/registry.ts      every game the UI knows, and what each shared page needs from it
  games/rimworld/        RimWorld's commands (api.ts), store, load order parts and its own pages
  games/valheim/         Valheim's commands, stores, Browse tabs, server options and its own pages
src-tauri/src/
  lib.rs                 start-up, and the command table: the shared commands take a game; each
                         game's own commands start with its id
  app.rs                 the active game, the games found, which game an nxm:// or strata:// link
                         is for, imports from other mod managers, opening web pages and folders
  commands/              the shared commands, each asking the game for one of its capabilities
  common/                what every game shares: the Game trait and registry (game.rs), profiles,
                         mods (mods.rs), load order (order.rs), settings files (config.rs), the
                         dedicated server (server.rs), processes and launch plans (process.rs),
                         imports
  games/                 the list of games (mod.rs), one folder each
  games/rimworld/        About.xml parsing, mod scanning, ModsConfig.xml, saves, game paths, launch,
                         imports, the rule graph and sorting (sorter.rs), community and user rules
                         (rules.rs), problem checks (issues.rs), profiles and share codes
                         (profiles.rs), and its commands (commands.rs)
  games/valheim/         profiles, install rules, scanning, launching, the loader copy, local mods,
                         imports, config files, the dedicated server, and its commands (commands.rs);
                         modpacks: Valheim's side (modpack.rs), following (pack_commands.rs),
                         publishing (pack_publish.rs)
  modpack/               the modpack definition, the 3-way merge (merge.rs) and what a new revision
                         changes (publish.rs)
  sources/               where mods come from, each a ModSource (mod.rs): package listings
                         (index.rs), search, dependencies, Thunderstore, Nexus Mods, CurseForge
                         (curseforge.rs), downloads only the user can start (pending.rs), READMEs,
                         Strata Mod Host modpacks and sign-in (modhost.rs)
  formats/               settings files: BepInEx .cfg and Unreal-style .ini (ini.rs)
  files.rs               file helpers for profiles and the package cache
  secrets.rs             API keys and tokens in the system keyring
  net.rs, archive.rs     downloads, and unpacking zip, 7z and rar
  steam/                 Steam library and .vdf parsing, Web API, SteamCMD, subscriptions (client.rs),
                         the embedded Workshop webview, and the Steam commands every game shares
                         (commands.rs)
src-tauri/data/          bundled community rules (CC0)
src-tauri/tauri.*.json   app settings; the .windows and .linux files pick each system's bundles
scripts/build.ps1        the full Windows build, tests included
scripts/release.mjs      tags a release (npm run release)
.github/workflows/       the Release workflow
```

## Adding a game

A game is a Rust module and a UI module. The shared commands, pages and sources work with any game
that has the capabilities they need, so a new game writes only what is its own.

1. **Rust:** `src-tauri/src/games/<id>/mod.rs` declares a `static DEF: GameDef` (its name, its
   Thunderstore and Mod Host community, and `sources`: the Steam Workshop app, Nexus Mods domain
   or CurseForge game id its mods come from) and a type that implements `Game`, added to
   `games/mod.rs`.
   - Every game: `manage` (puts its own state in Tauri's care), `commands` (its own `<id>_…`
     commands), `detect`, `data_dir`, `switch_profile`, `create_profile` and `launch`.
   - Capabilities, each a trait in `common/` that `Game` hands out with `Some(self)`: `mods()`
     (`ModsOps`: a profile holds its own copy of each mod), `load_order()` (`LoadOrder`: check and
     sort a list whose order matters), `config()` (`ConfigOps`: settings files), `server()`
     (`ServerOps`: the server program, its Steam app for SteamCMD, how it starts with a profile,
     its options), `modpacks()` and `importer()`.
   - `sources()` gives the `ModSource`s its mods come from: by default the ones its `GameDef`
     names, less those the user turned off (`sources_off`, the `disabledSources` of its
     settings). A game with sources of its own, such as Valheim's package indexes, puts them
     first. A source's `acquire` answers with a download, a Steam subscription, or a `Pending`
     download the user starts on the site, which the Pending dialog finds in the Downloads folder
     and hands to `ModsOps::install_file`.
2. **UI:** `src/games/<id>/index.tsx` exports a `GameUi`, added to `GAMES` in
   `games/registry.ts`. It lists the game's pages, shared ones from `src/pages/` and its own, and
   gives each shared page its part: `profiles`, `mods` or `ordered`, `browse`, `modpacks`,
   `config`, `server` and `settings`. Settings' *Mod sources* section lists the game's own sources
   (`settings.Sources`) and then its `GameDef` ones, each with a switch. A page or Browse tab with a
   `source` shows only while that source is on, as do the Nexus Mods and CurseForge sections of
   Settings.
3. **Docs and tests:** `docs/<id>.md`, a line in the README and `docs/data.md`, and live tests
   (`#[ignore]`) against a real install.

## Not done yet

- Steam subscriptions on macOS and Linux (the helper is Windows-only for now).
- Valheim on Linux and macOS: browsing, installing and profiles work, but launching with a
  profile, the nxm:// and strata:// link handlers and storing the Nexus key in the system keyring
  are Windows-only.
- Nexus Mods sign-in through its SSO needs the app registered with Nexus Mods; until then it uses
  your personal API key. Nexus collections are not supported.
- Uploading a profile as a Thunderstore profile code (importing codes works).
- Games beyond RimWorld and Valheim; see *Adding a game*. The CurseForge source and its Browse tab
  are ready, but no game uses them yet.
- The Linux build is tested to install, start and show its pages on Ubuntu 22.04, but not yet with
  a real RimWorld install. macOS builds are written for but have not been tried.

## Credits

Ideas from [RimSort](https://github.com/RimSort/RimSort),
[r2modman](https://github.com/ebkr/r2modmanPlus) and [Gale](https://github.com/Kesomannen/gale); the
Valheim install rules follow Thunderstore's, so profiles stay interchangeable with theirs. The community load order rules and the tier lists
come from RimSort's projects.
