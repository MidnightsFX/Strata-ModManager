# Skyrim

Strata manages **Skyrim Special Edition** (Anniversary Edition too) and the original **Skyrim** of
2011, now sold as Legendary Edition. They are two games in the game strip, each with its own
profiles, mods and settings. Steam, GOG and Epic installs are found on their own; otherwise set the
game folder in *Settings*.

- **Mods** are kept once each in a mods folder, and a profile is the mods it uses, in its own order.
  Where two mods have the same file, the one lower in the list wins: the mod's details say which
  mod wins over which, and *Let … win* or *Move up* and *Move down* in a mod's menu change that.
  Turning a mod off keeps it installed for when you want it back; removing it takes it out of the
  profile, and its files are deleted once no profile uses it. In a mod's details, the icons before
  the bin open its Nexus Mods page and endorse it with your API key (Nexus only takes an endorsement
  of a mod your account downloaded, a while after the download).
- **The game folder**: Skyrim only loads mods from its own `Data` folder, so the profile in use is
  put there, and every change to its mods updates it at once. With the mods folder on the game's
  drive (the default is Strata's own folder; *Settings* moves it), files go in as hard links, which
  take no time or space; on another drive they are copied. A file of the game that a mod replaces
  is kept as `<file>.strata-original` and comes back when the mod goes. While the game runs,
  nothing in its folder changes until it is closed. *Game folder → Take the mods out* leaves the
  game as it was; the next change or launch puts the mods back.
- **Installing**: *Browse* searches Nexus Mods, and *Install* on a file downloads it for Premium
  members; others click *Mod Manager Download* on the page that opens, and the file comes back to
  Strata. *Install from file* takes a `.zip`, `.7z` or `.rar` you downloaded. A mod's files go where
  the game needs them: plugins, meshes and textures into `Data`, the script extender's loader and
  ENB or ReShade files into the game folder.
- **Installers (FOMOD)**: a mod with an installer asks its questions in a dialog, step by step,
  with each option's picture and description, and the options it recommends picked for you. It
  knows which plugins the profile has, so options that need another mod show as usable or not.
  Your answers are kept with the mod: *Reinstall* asks again starting from them, and an update
  starts from them too. [strata-cli](cli.md) asks the same questions on the terminal, or takes the
  installer's own choices with `--fomod defaults`.
- **Updates**: *Check for updates* asks Nexus Mods for newer files of the profile's mods; *Update
  all* or *Update* on a mod installs them. An update keeps the mod's place in the list.
- **Plugins**: the profile's `.esm`, `.esp` and `.esl` files in load order, from its mods and the
  game's `Data` folder. Drag them into *Active* in the order they should load, then *Save*; the
  game's `plugins.txt` (and `loadorder.txt` for the original game) is written at once. Masters,
  light plugins (Special Edition) and the game's own plugins, which always load first, are marked.
  Problems show as you edit: a plugin whose master is missing, off or loads after it (the game
  crashes at start-up for each of these), a plugin that cannot be read, and on Special Edition a
  plugin made with the original game's Creation Kit. When the game or another tool changed
  `plugins.txt`, a bar offers to take its order or write the profile's back.
- **LOOT**: *Auto-sort* uses [LOOT](https://loot.github.io), which knows the right order for
  thousands of mods. *Settings → LOOT → Set up LOOT* downloads its newest release into Strata's
  folder, or *Use another LOOT.exe* picks one you have. Strata runs it as a separate program: the
  order being edited goes into `plugins.txt`, LOOT sorts it, and the result shows on the page to
  look over and *Save*. Until then the game keeps the saved order. LOOT does not sort while a
  plugin's master is missing or off, so Strata says which before starting it; other problems LOOT
  finds show in its window, and once it is closed Strata says what stopped the sort. The LOOT Strata
  sets up keeps its settings apart from a LOOT you run yourself, and sorts without stopping at its
  tips or messages; another LOOT.exe runs with its own settings, rules included. LOOT needs the
  Microsoft Visual C++ runtime, which Settings links to when it is missing. Without LOOT,
  *Auto-sort* puts masters first and each plugin after its masters.
- **Script extender**: *Launch* starts the game through SKSE64 (SKSE for the original game) when its
  loader is in the game folder, unless *Settings* says not to. The Mods page offers to get it from
  Nexus Mods when it is missing. Install it like any other mod: its loader goes into the game
  folder.
- **Config**: `Skyrim.ini`, `SkyrimPrefs.ini` and the other settings files in
  `Documents\My Games\<game>`, which every profile shares.
- **Profiles** start from the game's own plugins, in the order its `plugins.txt` has them (or, for
  a game never started, with its DLC on), or copy another profile's mods and load order.
  Switching profiles puts the new one in the game folder.
- **[Modpacks](modpacks.md)** carry the profile's Nexus Mods files in order, its plugin load order and the
  choices made in installers.

*Settings* also turns Nexus Mods off for the game. Nexus Mods needs your API key in
*Settings → Nexus Mods* for any download.
