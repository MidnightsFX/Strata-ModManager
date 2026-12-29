# V Rising

Strata manages **V Rising** mods the way it manages [Valheim](valheim.md)'s: BepInEx mods from
Thunderstore, Nexus Mods and your own servers, a separate set for each profile, and a server that
runs them. The Steam install is found on its own; otherwise set the game folder in *Settings*.

- **Profiles**: each profile is a folder with its own BepInEx (the same layout as Gale and
  r2modman), so the game folder stays vanilla. A new profile gets the latest BepInExPack for
  V Rising from Thunderstore, which runs on BepInEx 6 and .NET. The first start of a profile takes
  longer while BepInEx builds the files it needs from the game's code in the profile's
  `BepInEx/interop` folder.
- **Launching** starts the game directly (or through Steam) with BepInEx's Doorstop pointed at the
  profile, copying Doorstop's loader files (`winhttp.dll` and friends) and the .NET runtime
  BepInEx runs on (`dotnet`, about 70 MB) into the game folder. *Launch vanilla* starts the game
  without mods, and *Settings → Restore the vanilla game folder* removes those files again. *Launch options*
  has the same window, resolution, monitor and graphics choices as Valheim's, without a console
  or a server to join.
- **Mods**, **Browse**, **Config**, **problems from the log**, **your own mods** and **import and
  export** work as for [Valheim](valheim.md). Browse has Thunderstore's `v-rising` community and
  Nexus Mods; Hexium has no V Rising mods. A custom source is added with the community
  `v-rising`. The Gale and r2modman profiles offered are their V Rising ones.
- **Server**: runs V Rising's server with a profile's mods, chosen on the Server page apart from
  the profile in use: server name, save name, game and query ports, password, players, listed in
  the server list, LAN mode, a game settings preset and difficulty, the saves folder and any other
  arguments, with the live log. Saves and settings go into the profile's `server` folder unless
  another saves folder is set; its `Settings` folder can hold the server's own
  `ServerHostSettings.json` and `ServerGameSettings.json`. The server is the one in the game's
  `VRising_Server` folder, or *V Rising Dedicated Server* from Steam's Tools when that is
  installed. *Stop* asks the server to save and quit, the way Ctrl+C would. The game and the
  server need different BepInEx interop files, so switching a profile between the two makes its
  next start take about a minute longer; a profile of its own for the server avoids that.
- **Single player**: a single-player game, or one you host from the game, runs its own copy of the
  server, which loads mods only with a mod made for that, such as ServerLaunchFix. The first time,
  that server takes about a minute to build its interop files and the game gives up with "No
  Response From Remote Host"; go back to the menu and continue the game again. ServerLaunchFix
  leaves a `winhttp.dll` and `doorstop_config.ini` of its own in the game's `VRising_Server`
  folder, which do nothing once the vanilla game folder is restored.

A profile can follow or publish a [modpack](modpacks.md), and *Share…* in its menu makes a code for
other Strata users, or for r2modman and Gale.

Not yet: joining a server from the launch options (join from the game's server list instead).
