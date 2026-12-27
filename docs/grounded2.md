# Grounded 2

Strata manages **Grounded 2** mods from Nexus Mods and archives on disk. The Steam install is found
on its own; otherwise set the game folder in *Settings*.

- **Mods** are kept once each in a mods folder, and a profile is the mods it uses, in its own order.
  Where two mods have the same file, the one lower in the list wins: the mod's details say which
  mod wins over which, and *Let … win* or *Move up* and *Move down* in a mod's menu change that.
  Turning a mod off keeps it installed; removing it takes it out of the profile, and its files are
  deleted once no profile uses it.
- **The game folder**: the profile in use is put into the game folder, and every change to its mods
  updates it at once. With the mods folder on the game's drive, files go in as hard links, which
  take no time or space; on another drive they are copied. A game file a mod replaces is kept as
  `<file>.strata-original` and comes back when the mod goes. While the game runs, nothing in its
  folder changes until it is closed. *Game folder → Take the mods out* leaves the game as it was.
- **Installing**: *Browse* searches Nexus Mods, and *Install* on a file downloads it for Premium
  members; others click *Mod Manager Download* on the page that opens, and the file comes back to
  Strata. *Install from file* takes a `.zip`, `.7z` or `.rar` you downloaded. Each kind of mod goes
  where the game needs it:
  - `.pak` mods (with their `.utoc` and `.ucas` files) into `Augusta\Content\Paks\~mods`, which the
    game loads by itself;
  - UE4SS (`dwmapi.dll` and its `ue4ss` folder) beside the game's program in
    `Augusta\Binaries\Win64`;
  - UE4SS script mods (a folder with `Scripts\main.lua` or `dlls\main.dll`) into
    `ue4ss\Mods`, with an `enabled.txt` so UE4SS starts them without editing its `mods.txt`;
  - Blueprint mods (a `LogicMods` folder) into `Augusta\Content\Paks\LogicMods`;
  - an archive that already has the game folder's layout (`Augusta\...`) keeps it.

  An archive that holds several versions of a mod in separate folders, or only a settings file like
  `Engine.ini`, is not installed, and Strata says why: the game keeps its settings in
  `%LOCALAPPDATA%\Augusta\Saved\Config\Windows`, outside the game folder.
- **UE4SS**: script and Blueprint mods need it. While a profile has such a mod and no UE4SS, the
  Mods page says so and *Get UE4SS* opens it in *Browse*. Install it like any other mod.
- **Updates**: *Check for updates* asks Nexus Mods for newer files of the profile's mods; *Update
  all* or *Update* on a mod installs them. An update keeps the mod's place in the list.
- **Config**: `GameUserSettings.ini` and the game's other settings files in
  `%LOCALAPPDATA%\Augusta\Saved\Config\Windows`, which every profile shares.
- **Profiles** start with no mods, or copy another profile's. Switching profiles puts the new one
  in the game folder.
- **[Modpacks](modpacks.md)** carry the profile's Nexus Mods files in order.
- **Launching**: *Launch Grounded 2* puts the profile in the game folder and has Steam start the
  game, which cannot reach Steam when its program is started on its own. *Launch without mods*
  takes the mods out first.

*Settings* also turns Nexus Mods off for the game. Nexus Mods needs your API key in
*Settings → Nexus Mods* for any download.
