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
few mods, imports a Gale and an r2modman profile, searches Nexus Mods, and stores a test secret in
Windows' Credential Manager. The Valheim ones write only into `STRATA_TEST_DIR` (or a temp folder);
the test profile they build carries a `valheim-autotest.txt`, so ValheimAutoTest can start the game
or a dedicated server with it.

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
  shell/                 the window: the game shown, the page, toasts and the busy pill (store.ts),
                         the sidebar, and the start-up import from other mod managers
  components/            dialogs, menus and settings every page uses
  games/registry.ts      every game the UI knows: its pages, sidebar, keys, links and close warning
  games/rimworld/        RimWorld's commands (api.ts), working list, undo/redo and live checks
                         (store.ts), drag and drop (drag.ts), and its pages
  games/valheim/         Valheim's commands, store and pages
src-tauri/src/
  lib.rs                 start-up, and the command table: each game's commands start with its id
  app.rs                 the active game, the games found, which game an nxm:// or strata:// link
                         is for, imports from other mod managers, opening web pages and folders
  common/                what every game shares: the game registry (game.rs), the profile folders
                         (profiles.rs), import types (import.rs), issue severity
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
  sources/               package listings (index.rs), search, dependencies, Nexus Mods, READMEs,
                         Strata Mod Host modpacks and sign-in (modhost.rs)
  formats/               settings file formats (BepInEx .cfg)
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

## Not done yet

- Steam subscriptions on macOS and Linux (the helper is Windows-only for now).
- Valheim on Linux and macOS: browsing, installing and profiles work, but launching with a
  profile, the nxm:// and strata:// link handlers and storing the Nexus key in the system keyring
  are Windows-only.
- Nexus Mods sign-in through its SSO needs the app registered with Nexus Mods; until then it uses
  your personal API key. Nexus collections are not supported.
- Uploading a profile as a Thunderstore profile code (importing codes works).
- Other games. The Steam, profile and modpack code is not tied to one game; the game specifics
  live in `src-tauri/src/games/` and `src/games/`, listed in `games/mod.rs` and `games/registry.ts`.
- The Linux build is tested to install, start and show its pages on Ubuntu 22.04, but not yet with
  a real RimWorld install. macOS builds are written for but have not been tried.

## Credits

Ideas from [RimSort](https://github.com/RimSort/RimSort),
[r2modman](https://github.com/ebkr/r2modmanPlus) and [Gale](https://github.com/Kesomannen/gale); the
Valheim install rules follow Thunderstore's, so profiles stay interchangeable with theirs. The community load order rules and the tier lists
come from RimSort's projects.
