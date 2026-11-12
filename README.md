# Steam Mod Manager

A fast mod manager for Steam Workshop games. The first game it supports is **RimWorld**.

Built with [Tauri 2](https://v2.tauri.app): the scanning, rules, sorting and Steam work run in
Rust, and the UI is React in the system webview (WebView2 on Windows). On this machine it reads
about 500 mods in about 60 ms, and checks or sorts a 165-mod list in under a millisecond.

## What it does

- **Mods**: inactive and active lists side by side, with a details panel for the selected mod.
  Drag and drop between and within the lists (several at once with Ctrl/Shift), double-click to
  toggle, Alt+↑/↓ to move, Delete to deactivate, Ctrl+Z / Ctrl+Y to undo and redo, Ctrl+S to save,
  F5 to rescan.
- **Problems, checked live** as you edit: missing dependencies (one click to activate them, or to
  subscribe to them), mods that are not installed (including a mod that changed its package id),
  incompatible mods, load order rule violations, mods placed above Core, and mods not marked for
  the installed game version. That last warning can be dismissed for a mod that works anyway; it
  comes back when the game moves to a new version.
- **Auto-sort** from every rule source, in two flavours:
  - *Alphabetical within the rules*, close to RimSort's result.
  - *Keep my order*: moves only the mods the rules require to move.
- **Profiles**, like r2modman: each profile is its own mod list. A profile either uses the game's
  own data folder (its list is written to the game's `ModsConfig.xml`), or is **isolated**, with
  its own mod settings and saves; the game is then started with `-savedatafolder` pointing at the
  profile. Create, rename, duplicate, delete, switch, launch.
- **Saves**: every save in the game's data folder and in each isolated profile, newest first, with
  the game version, scenario, storyteller, days and time played (and a screenshot if the RimSaves
  mod took one). A save's mod list shows which mods are not installed and how it differs from the
  current profile. Start a new profile from it (an isolated one can take a copy of the save to
  play on), or replace the current profile's list with it (undoable, not saved until you save).
  *Open a save file…* reads a save from any folder.
- **Sharing**: copy a profile as a short text code, export it to a file (`.json`, or a
  `ModsConfig.xml`-style `.xml`), or import from a code, a file, a RimSort/RimPy list, a save game
  (`.rws`), or a Steam Workshop collection.
- **Workshop**: the Steam Workshop site inside the app. On a mod's page, a bar shows whether it is
  installed or active and offers *Subscribe & activate*, *Subscribe*, *Unsubscribe*, and
  *Download with SteamCMD*. The *Downloaded* tab lists every Workshop mod you have, with sizes,
  dates, which ones have updates waiting, and *Update* to fetch them now.
- **One-click Steam subscriptions**: subscribe (one mod, or every missing mod of a profile at
  once), unsubscribe, and update, through your running Steam client, with download progress.
- **SteamCMD** downloads mods without subscribing (RimWorld allows anonymous downloads) and links
  them into the game's `Mods` folder. Settings can set up SteamCMD for you, or use an existing copy.

## Load order rules

Rules come from four places. When they contradict each other, the weakest rule in the loop is
dropped and reported, instead of the sort failing:

1. the game itself: Core, then the expansions in release order (strongest);
2. your own rules (*Rules* in a mod's details), stored as `userRules.json` in RimSort's format;
3. the mod's `About.xml`: `loadAfter`, `loadBefore`, their `force` and `ByVersion` variants,
   `modDependencies`, `incompatibleWith`;
4. RimSort's [Community Rules Database](https://github.com/RimSort/Community-Rules-Database)
   (CC0). A copy ships with the app; *Settings → Update from GitHub* fetches the latest.

Mods are also grouped into tiers like RimSort does: the base game, Harmony and Prepatcher first,
then known frameworks, then everything else, then mods the rules say load last.

## Steam subscriptions

Subscribing goes through Steamworks, so Steam must be running and signed in. Steamworks makes
Steam believe the game is running while it is loaded, so the app never loads it itself: it starts
itself again as a hidden helper (`--steam-worker`) that connects as RimWorld, does the one job,
follows the download, and exits. Steam shows you as playing RimWorld only for those few seconds.

`steam_api64.dll` (Valve's redistributable, in `src-tauri/redist`) is delay-loaded, so the app
still starts without it; only the Steam buttons stop working.

Steam accepts an unsubscribe at once but can leave the files on disk for minutes. The game stops
loading the mod right away, so the app deletes `<workshop folder>\<item id>` itself after Steam
confirms the unsubscribe.

## Safety

- The first time the app writes a `ModsConfig.xml` it did not write itself, the original is kept
  next to it as `ModsConfig.xml.smm-original`.
- Deleting a profile moves its folder (with an isolated profile's saves) to `deleted-profiles`
  instead of erasing it.
- The embedded Workshop page can only show Steam's own sites and has no access to the app's
  functions; other links open in your browser.

## Where things are stored

`%APPDATA%\dev.carls.steammodmanager\`:

```
rimworld\settings.json           settings
rimworld\profiles\<id>\          one folder per profile (profile.json, data\ when isolated)
rimworld\userRules.json          your load order rules
rimworld\communityRules.json     downloaded community rules
steamcmd\                        SteamCMD, when set up by the app
```

Set `SMM_DATA_DIR` to use another folder, which is handy for testing.

## Development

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

`cargo test --release -- --ignored --nocapture` (in `src-tauri`) also scans the RimWorld install on
the machine and sorts its current mod list. It only reads.

### Releases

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

### Layout

```
src/                     UI (React + TypeScript)
  api.ts                 typed wrappers for the Rust commands
  store.ts               app state: working list, undo/redo, live checks
  drag.ts                drag and drop for the virtualized lists
  components/            Mods, Saves, Workshop, Profiles and Settings pages
src-tauri/src/
  commands.rs            commands the UI calls
  rimworld/              About.xml parsing, mod scanning, ModsConfig.xml, saves, game paths, launch, imports
  steam/                 Steam library and .vdf parsing, Web API, SteamCMD, subscriptions (client.rs)
  sorter.rs              rule graph, tiers and sorting
  issues.rs              problem checks
  rules.rs               community and user rules
  profiles.rs            profiles and share codes
  workshop_view.rs       the embedded Workshop webview
src-tauri/data/          bundled community rules (CC0)
src-tauri/tauri.*.json   app settings; the .windows and .linux files pick each system's bundles
scripts/release.mjs      tags a release (npm run release)
.github/workflows/       the Release workflow
```

## Not done yet

- Steam subscriptions on macOS and Linux (the helper is Windows-only for now).
- Other games. The Steam and profile code is not tied to RimWorld; the RimWorld specifics live in
  `src-tauri/src/rimworld`.
- The Linux build is tested to install, start and show its pages on Ubuntu 22.04, but not yet with
  a real RimWorld install. macOS builds are written for but have not been tried.

## Credits

Ideas from [RimSort](https://github.com/RimSort/RimSort) and
[r2modman](https://github.com/ebkr/r2modmanPlus). The community load order rules and the tier lists
come from RimSort's projects.
