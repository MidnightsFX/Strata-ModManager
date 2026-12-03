# Strata

A fast mod manager for **RimWorld** (Steam Workshop mods, load order) and **Valheim** (BepInEx
mods from Thunderstore, Hexium, your own mod servers, Nexus Mods and your own builds). The game
picker at the top of the sidebar switches between them. *Appearance*, at the top of either game's
Settings, applies to every game: the colours (Strata, Blue or Obsidian) and how large mods are
drawn in the browse and installed lists.

Built with [Tauri 2](https://v2.tauri.app): the scanning, rules, sorting, downloads and Steam work
run in Rust, and the UI is React in the system webview (WebView2 on Windows). On this machine it
reads about 500 RimWorld mods in about 60 ms, checks or sorts a 165-mod list in under a
millisecond, and loads Thunderstore's whole Valheim listing (15,000 packages) in about a second.

## RimWorld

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
  profile. Create, rename, duplicate, delete, switch, launch. Each profile can add its own launch
  options to the ones in Settings (the sliders button next to *Launch*).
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

## Valheim

- **Profiles**: each profile is a folder with its own BepInEx and mods (the same layout as Gale and
  r2modman), so profiles never mix and the game folder stays vanilla. A new profile gets the
  latest BepInExPack from Thunderstore. Create, copy, rename, delete, switch, launch.
- **Launching** starts the game directly (or through Steam) with BepInEx's Doorstop pointed at the
  profile. Directly is the default: a game Steam starts cannot see the profile when the app itself
  runs inside an app package (for example started from Claude's desktop app), and starts vanilla.
  Doorstop's loader files (`winhttp.dll` and friends) must sit in the game folder; the app copies
  them there at launch and remembers what it copied. *Launch vanilla* starts the game
  without mods; *Settings → Restore the vanilla game folder* removes the loader files again.
- **Launch options** for every profile, which each profile can change field by field: directly or
  through Steam, the in-game console, window mode, resolution, monitor, graphics API, a server
  to join with its password, BepInEx's log window, and any other arguments. The dialog shows the
  exact command line.
- **Mods**: the profile's mods with on/off switches, updates (one by one or *Update all*),
  uninstall, and a details pane with the mod's dependencies, what needs it, its README and
  changelog. Clicking a mod again closes the pane; dragging the line beside it resizes it
  (double-click puts it back). *Change version* installs any other version its source offers (for a Nexus mod, any
  main or older file); updates then offer the newest again. Problems are checked as you go: BepInEx missing, a dependency missing, off or too old,
  the same mod installed twice, deprecated mods; most have a one-click fix.
- **Browse**: search, sort and filter every source's mods in the app, with icons, downloads,
  ratings, categories, README, changelog and every version. Installing works out the
  dependencies and shows the list first when it brings more than the one mod. A mod that is
  installed updates only from the source it came from. The details pane closes and resizes as on
  the Mods page.
- **Mod sources**:
  - **Thunderstore** and **Hexium** (hexium.gg, which uses Thunderstore's API). Their listings
    are kept on disk, so browsing works offline and starts instantly; they are refreshed when
    older than an hour, or on demand.
  - **Your own servers**: any server with Thunderstore's package API (*Settings → Mod sources →
    Add a source*). The app reads `/c/<community>/api/v1/package-listing-index/` (or
    `/c/<community>/api/v1/package/`), the packages' `download_url` and `icon`, and
    `/api/experimental/package/<owner>/<name>/<version>/readme/` and `/changelog/` when there.
    Plain http is allowed only for a server on this machine. A server's *Add to Strata*
    button opens a `strata://add-source?url=<server>&community=<id>&name=<name>` link:
    the app checks the server, says how many packages it has and adds it once you agree.
  - **Nexus Mods**: search and read mods without an account. Downloads need your personal API key
    (*Settings → Nexus Mods*, kept in Windows' Credential Manager). Premium members install
    straight from the app; others click *Mod Manager Download* on the site, which sends an nxm://
    link to the app once *Open the site's Mod Manager Download links with this app* is on. *Nexus
    updates* on the Mods page checks your Nexus mods for newer files.
- **Your own mods**:
  - Anything in the profile's `BepInEx/plugins` or `patchers` that no source installed shows as a
    local mod you can switch off or remove; one named like a source package can be taken over so
    it updates. This is how builds that tools such as mod-tools copy into a profile show up.
  - *Local mod → Linked build folders*: folders searched for package folders (`manifest.json`),
    release zips and build output. A linked mod is copied into the profile and copied again
    whenever its files change: before every launch and when you come back to the app.
  - *Install from an archive or a folder*, or drop zip, 7z or rar files on the window. Archives
    that are not Thunderstore packages are placed by their folder names (`plugins`, `patchers`,
    `config`), else into `plugins`, and the result is shown before installing.
- **Import and export**: when the app starts and finds Gale or r2modman profiles it has not
  offered before, it asks whether to bring them over, with each profile's size; the ones made for
  ValheimAutoTest runs start unticked. Importing copies a profile (the original is untouched),
  leaving out BepInEx's caches, dumped assemblies and logs, and makes way for the empty Default
  profile if that was never used. *Don't ask again* stops the question; *Profiles → Import* copies
  a Gale or r2modman profile by hand any time, and also imports an `.r2z` export or a Thunderstore
  profile code. A profile exports as `.r2z`.
- **Config**: every config file of the profile, BepInEx `.cfg` files as forms with each setting's
  description, type, allowed values and default (only the changed values are written back), or as
  text. A mod with more than one file shows as a folder: picking it opens the mod's `.cfg`, and
  its other files and subfolders are listed under it.
- **Modpacks**: a modpack names mods at exact versions (from Thunderstore, Hexium, Nexus Mods or
  a Strata mod host) and carries settings files. Following one makes a new profile from it.
  - *Following*: the *Modpacks* page finds modpacks on your Strata mod hosts and follows one by
    its *Subscribe in Strata* link or page address, adding the mod host as a source if needed.
    Thunderstore modpack packages are followed from *Browse*. An update applies only what the
    modpack changed since the version the profile has: mods it added are installed, mods it
    dropped are removed, and changes you made yourself stay. Where you and the modpack changed
    the same mod or setting, the update asks. Updates apply by themselves unless they conflict or
    need a new source; *Match the modpack exactly* undoes your own changes instead. Launching with
    an update waiting asks whether to update first. A modpack never puts an older BepInExPack in
    place than the newest: old ones stop starting the game after a game update.
  - *Publishing* (*Profiles → Publish as a modpack*, or the *Modpacks* page) needs a sign-in to the
    mod host, through the browser or with an API token. The profile's later changes are published
    by themselves 10 seconds after they settle, or after *Review*; settings files shared for the
    first time always wait for your OK, since they can hold passwords. What BepInEx rewrites on
    every start (comments, order, new settings at their default) is not a change. *Choose what is
    shared* keeps mods and settings files out, and the button beside a setting on the *Config*
    page keeps that one setting out. If the modpack was published from somewhere else in the
    meantime, you replace that version or follow it from then on.
- **Dedicated server**: run the Valheim Dedicated Server with a profile's mods: name, world, port,
  password, public and crossplay, world preset and modifiers, save interval and backups, with the
  live log. *Stop* asks the server to save and quit, the way Ctrl+C would; *Join from the game*
  starts the game with the same profile and joins it.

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
  next to it as `ModsConfig.xml.strata-original`.
- Deleting a profile moves its folder (with an isolated profile's saves) to `deleted-profiles`
  instead of erasing it. Removing a local Valheim mod moves it to the profile's `.trash` folder.
- Valheim: files are only ever copied into the game or server folder at launch, each recorded with
  its hash in `deployed.json`. A file there that the app did not put there is replaced only after
  asking, and kept as `.strata-backup`. Restoring the vanilla game folder removes only the app's
  files that nobody changed since, and puts back what they replaced.
- Mods are not changed while the game or a server is running with their profile (BepInEx holds
  the profile's log open; the app checks for that).
- Archives are unpacked only inside their target folder; entries that would land elsewhere stop
  the install. Mod READMEs and Nexus descriptions are sanitized before they are shown, and their
  links open in your browser.
- The Nexus Mods key stays on this machine. The nxm:// link handler is only registered when you
  turn it on, and turning it off gives the links back to whichever program had them. The installed
  app registers strata:// links for your Windows user when it starts; such a link only ever
  offers to add a mod source or follow a modpack, or finishes a mod host sign-in you started, and
  nothing is added until you agree. Mod host sign-ins are kept in Windows' Credential Manager.
- The embedded Workshop page can only show Steam's own sites and has no access to the app's
  functions; other links open in your browser.

## Where things are stored

`%APPDATA%\strata.modmanager\`:

```
app.json                                the game shown, the nxm:// link handler, imports already offered
rimworld\settings.json                  settings
rimworld\profiles\<id>\                 one folder per profile (profile.json, data\ when isolated)
rimworld\userRules.json                 your load order rules
rimworld\communityRules.json            downloaded community rules
valheim\settings.json                   settings, sources, linked folders
valheim\profiles\<id>\                  one BepInEx profile per folder, with profile.json
valheim\cache\index\<source>\           the sources' package listings, as downloaded
valheim\cache\packages\<source>\        downloaded packages (Settings → Clean the package cache)
valheim\deployed.json                   the loader files copied into game and server folders
valheim\server.json                     the dedicated server the app started
valheim\modhost-accounts.json           the mod hosts you signed in to (the tokens are in Credential Manager)
valheim\modpacks\                       modpack versions and their settings files, as downloaded or published
steamcmd\                               SteamCMD, when set up by the app
```

Set `STRATA_DATA_DIR` to use another folder, which is handy for testing. The appearance settings
and the widths of the details panes are kept by the webview instead, under
`%LOCALAPPDATA%\strata.modmanager\EBWebView`, so the colours are known before the first screen
is drawn.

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
  store.ts               the game shown, toasts; RimWorld's working list, undo/redo, live checks
  drag.ts                drag and drop for the virtualized lists
  components/            RimWorld's pages, the sidebar and shared dialogs
  valheim/               Valheim's pages and their store
src-tauri/src/
  app.rs                 the active game, the games found, nxm:// and strata:// links
  commands.rs            RimWorld commands the UI calls
  rimworld/              About.xml parsing, mod scanning, ModsConfig.xml, saves, game paths, launch, imports
  valheim/               profiles, install rules, scanning, launching, the loader copy, local mods,
                         imports, config files, the dedicated server, and its commands (commands.rs);
                         modpacks: the merge (modpack.rs), following (pack_commands.rs), publishing
                         (pack_publish.rs)
  sources/               package listings (index.rs), search, dependencies, Nexus Mods, READMEs,
                         Strata mod host modpacks and sign-in (modhost.rs)
  secrets.rs             API keys and tokens in the system keyring
  net.rs, archive.rs     downloads, and unpacking zip, 7z and rar
  steam/                 Steam library and .vdf parsing, Web API, SteamCMD, subscriptions (client.rs)
  sorter.rs              rule graph, tiers and sorting
  issues.rs              problem checks
  rules.rs               community and user rules
  profiles.rs            profiles and share codes
  workshop_view.rs       the embedded Workshop webview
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
- Other games. The Steam and profile code is not tied to one game; the game specifics live in
  `src-tauri/src/rimworld` and `src-tauri/src/valheim`.
- The Linux build is tested to install, start and show its pages on Ubuntu 22.04, but not yet with
  a real RimWorld install. macOS builds are written for but have not been tried.

## Credits

Ideas from [RimSort](https://github.com/RimSort/RimSort),
[r2modman](https://github.com/ebkr/r2modmanPlus) and [Gale](https://github.com/Kesomannen/gale); the
Valheim install rules follow Thunderstore's, so profiles stay interchangeable with theirs. The community load order rules and the tier lists
come from RimSort's projects.
