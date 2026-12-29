# RimWorld

*Appearance*, at the top of either game's Settings, applies to every game: the colours (Strata, Blue or
Obsidian) and how large mods are drawn in the browse and installed lists.

- **Mods**: inactive and active lists side by side, with a details panel for the selected mod.
  Drag and drop between and within the lists (several at once with Ctrl/Shift), double-click to
  toggle, Alt+↑/↓ to move, Delete to deactivate, Ctrl+Z / Ctrl+Y to undo and redo, Ctrl+S to save,
  F5 to rescan. Each row shows the newest game version the mod is marked for, in orange when that
  is not the installed version (unless its warning was dismissed). The details panel shows the
  mod's description the way its Workshop page does, with its images, links, headings, lists and
  tables. *Vote up* gives a Workshop item your thumbs-up through Steam, which must be running; a
  vote can only be changed on the item's page.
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
- **Sharing**: *Share…* in a profile's menu, or the share button on *Mods*, makes a text code or a `.strata` file, with the mods, their
  order and, if you choose them, settings files. You can also export a profile to a file (`.json`, or a
  `ModsConfig.xml`-style `.xml`), or import from a code, a file, a RimSort/RimPy list, a save game
  (`.rws`), or a Steam Workshop collection.
- **Workshop**: the Steam Workshop site inside the app, as a tab of *Browse*. On a mod's page, a
  bar shows whether it is installed or active and offers *Subscribe & activate*, *Subscribe*,
  *Unsubscribe*, *Update* and *Download with SteamCMD*. The Mods page marks Workshop mods with an
  update waiting or that were taken off the Workshop, and *Update all* fetches every update.
  Turning the Steam Workshop off in *Settings → Mod sources* hides the tab.
- **One-click Steam subscriptions**: subscribe (one mod, or every missing mod of a profile at
  once), unsubscribe, and update, through your running Steam client, with download progress.
- **SteamCMD** downloads mods without subscribing (RimWorld allows anonymous downloads) and links
  them into the game's `Mods` folder. Settings can set up SteamCMD for you, or use an existing copy.
- **[Modpacks](modpacks.md)** share a profile's mods in load order, with the expansions it uses, and
  its mod settings (`Config/Mod_*.xml`). Following one makes an isolated profile.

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

[strata-cli](cli.md) installs Workshop mods this way when Steam is running on Windows, and through
SteamCMD otherwise; searching the Workshop from it needs a Steam Web API key.

Steam accepts an unsubscribe at once but can leave the files on disk for minutes. The game stops
loading the mod right away, so the app deletes `<workshop folder>\<item id>` itself after Steam
confirms the unsubscribe.
