# Conan Exiles

Strata manages Conan Exiles Enhanced (Steam app 440900) and its Legacy edition (the game's
`conan-exiles-legacy` Steam beta), and the dedicated server (app 443030).

- **Mods**: the mods you have, off on the left and in load order on the right, with a details panel
  for the selected mod. Mods load from top to bottom: when two mods change the same thing, the one
  lower in the list wins. Drag to reorder, double-click to turn a mod on or off, Alt+↑/↓ to move,
  Ctrl+Z / Ctrl+Y to undo and redo, Ctrl+S to save, F5 to rescan. *Vote up* in a Workshop mod's
  details gives it your thumbs-up through Steam, which must be running.
- **Where mods come from**: Workshop items Steam downloaded, items SteamCMD downloaded without a
  subscription, and `.pak` files put in the game's `ConanSandbox\Mods` folder by hand. A mod's
  name, author, version, description and edition are read from the `modinfo.json` inside its pak.
- **Problems, checked live**: mods that are not installed, a required mod that is missing or off
  (one click to subscribe to it or turn it on), mods made for the other edition, and two mods
  that are the same mod. A Legacy mod in the list whose Enhanced port is installed gets a button
  to swap to the port.
- **Your load order rules**: right-click a mod to have it always load first or last. A mod out of
  that place gets a warning, and *Auto-sort* moves the mods with a rule to the ends of the list,
  leaving the rest in your order. *Settings → Load order* counts the rules and clears them.
- **Required mods** come from Steam: when a mod is new or updated, Strata asks the Steam client
  which Workshop items it requires (Steam must be running), and keeps the answer.
  *Settings → Required mods* asks again for every mod.
- **Profiles**: each profile is its own mod list and order, and its own server settings. A new
  profile can start from the list the game has now. Saving the profile in use writes its list to
  the game's `ConanSandbox\Mods\modlist.txt` in the form the game writes it; the first time,
  the game's own list is kept as `modlist.txt.strata-original`. If the game or another tool
  changes the list, the Mods page offers to take the game's list or write the profile back.
- **Launch** writes the list and starts the game through BattlEye's launcher, as Funcom's launcher
  does, so Funcom's launcher does not open. Steam must be running; when it is not, Strata asks
  Steam to start the game, which goes through Funcom's launcher. *Launch without mods* empties the
  list first.
- **Workshop**: the Steam Workshop site inside the app, as a tab of *Browse*, with a bar on each
  mod's page to subscribe, turn the mod on, unsubscribe, update, or download it with SteamCMD. The
  Mods page marks mods with an update waiting, and *Update all* fetches them. Subscribing,
  unsubscribing and updating go through your running Steam client, as for RimWorld (see
  [Steam subscriptions](rimworld.md#steam-subscriptions)); Steam shows you as playing Conan Exiles
  for the few seconds each takes, and while required mods are read.
- **SteamCMD** downloads Workshop mods without subscribing (Conan allows anonymous downloads) and
  installs the dedicated server. [strata-cli](cli.md) uses it off Windows, or when Steam is not
  running; searching the Workshop from it needs a Steam Web API key.
- **Server**: install or update the dedicated server with SteamCMD, then start and stop it with a
  profile, which the Server page chooses apart from the profile in use. Starting writes the profile's mod list into the server's own `modlist.txt`, with each
  pak's path on this machine, and copies the profile's settings files into the server's
  `ConanSandbox\Saved\Config\WindowsServer`. The server runs with its console hidden, and its log
  shows on the page. *Stop* asks it to save and quit, the way Ctrl+C in its console would; it
  saves at once but takes a minute or two to close. The form sets the server name, passwords,
  ports and player count; *More options* adds any other command-line arguments.
- **Server config**: the profile's server `.ini` files (`ServerSettings.ini`, `Engine.ini`,
  `Game.ini` and the rest), seeded from the server's own files the first time.
- **[Modpacks](modpacks.md)** share a profile's mods in load order and its server `.ini` files,
  never its server, admin or RCON password.
- **Workshop collections**: a new profile can start from a Steam Workshop collection, its items in
  the collection's order. Collections the collection links to are left out.

When the game joins a modded server it writes `servermodlist.txt` and `ModRestartData.json`
itself; Strata leaves both alone.
