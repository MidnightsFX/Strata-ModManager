# Hades II

Strata manages **Hades II** mods the way it manages [Valheim](valheim.md)'s: a separate set for each
profile, here with Hell2Modding as the mod loader and mods from Thunderstore and your own servers.
The Steam install is found on its own; otherwise set the game folder in *Settings* (the game's
folder or the `Ship` folder in it).

- **Profiles**: each profile is a folder with its own Hell2Modding and mods, in `ReturnOfModding`
  (the same layout as Gale and r2modman), so the game folder stays vanilla. A new profile gets the
  latest Hell2Modding from Thunderstore.
- **Launching** starts the game directly (or through Steam) with Hell2Modding pointed at the
  profile, copying its `d3d12.dll` into the game's `Ship` folder. *Launch vanilla* starts the game
  without mods, and so does starting it from Steam. *Settings → Restore the vanilla game folder*
  removes the file again. *Launch options* has how the game starts, Hell2Modding's log window and
  any other arguments.
- **Mods**, **Browse**, **Config**, **your own mods** and **import and export** work as for
  [Valheim](valheim.md). Browse has Thunderstore's `hades-ii` community; a custom source is added
  with the community `hades-ii`. The Gale and r2modman profiles offered are their Hades II ones.
  Removing a mod keeps its settings and what it saved in its `cache` folder.
- **Your own mods** need a `main.lua`, and Hell2Modding wants their folder named `Owner-Name`: a
  local mod without an owner is installed as `Local-<Name>`.
- **Problems from the log**: `ReturnOfModding/LogOutput.log` is read as Valheim's is, for mods that
  failed to load, mods whose dependency is missing or did not load, folders with a name Hell2Modding
  does not take, files named like one of the game's own, and errors in a mod's code.
- **In the game**, Insert opens Hell2Modding's own menu, where mods put their windows.

Saves are the game's own and shared by every profile and by the vanilla game.

Hell2Modding leaves a `ReturnOfModdingFirstEnabledReason.txt` in the `Ship` folder the first time it
runs. While it is there, a copy of Hell2Modding you install into the game folder yourself does not
load mods when the game is started from Steam; delete the file to go back to that.

*Share…* in a profile's menu makes a code for other Strata users, or for r2modman and Gale.
A profile can follow or publish a [modpack](modpacks.md), and Thunderstore's modpack packages are
followed from *Browse*.

Not yet: launching with mods on Linux and macOS. Mods from Nexus Mods are left out because the ones there replace the game's own files or need Mod Importer.
