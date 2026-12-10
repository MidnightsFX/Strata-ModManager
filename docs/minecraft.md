# Minecraft

Strata manages Minecraft: Java Edition through Mojang's own Minecraft Launcher, either the one from
the Microsoft Store or Xbox app or the launcher program from minecraft.net. Strata has no sign-in
of its own: the launcher signs you in and runs the game.

- **Profiles**: each profile is its own game folder, with its own mods, resource packs, shader
  packs, worlds and options. Each one has a Minecraft version, a mod loader (Fabric, Quilt,
  NeoForge, Forge or none) and the loader's version, which is the newest stable one unless you
  pick another. Choose them when you create the profile, or later under *Version and loader…* in
  the profile's menu or next to *Launch*.
- **Mods**: the profile's mods, resource packs and shader packs in one list, with a filter for
  each kind. The switch turns a file off by adding `.disabled` to its name, which the game skips.
  A mod's name, version, authors and description come from the jar's `fabric.mod.json`,
  `quilt.mod.json` or (Neo)Forge `mods.toml`, and a pack's from its `pack.mcmeta`. Mods a jar
  carries inside it count as installed. In a mod's details, the icons before the bin open its page
  on Modrinth or CurseForge, and the thumbs-up follows a Modrinth project once a Modrinth access
  token is in *Settings* (with the Read user data and Write user data scopes). CurseForge has no
  likes, so there it opens the page.
- **Problems, checked live**: mods in a profile with no mod loader, a required mod that is missing
  (one click to install it from Modrinth) or off (one click to turn it on), mods made for another
  loader or another Minecraft version, and the same mod installed twice.
- **Problems from the log**: when you come back to the app after the game wrote to the profile's
  `logs/latest.log`, Strata reads it, and the newest file in `crash-reports` if the same run wrote
  it. These show with the other problems, marked *Log* on the mod's row:
  - mods the loader refused to start: a mod they require is missing or the wrong version, or they
    do not work with another mod (Fabric, Quilt, Forge and NeoForge messages);
  - mods whose changes to the game's code (mixins) failed;
  - errors a mod logged;
  - the cause of a crash, blamed on the mod the crash report suspects or whose code is in the
    stack trace, or shown on its own when no mod is to blame.

  *Open log* shows the file at that line. Problems go away when the next run's log no longer has
  them, when the mod is turned off, or when it is installed again or updated. The **×** beside a
  problem dismisses it until the game runs again; the crossed-out eye ignores that message in
  every profile for good. *N hidden* at the right of the problems lists both, with *Show again*.
- **Browse**: Modrinth and CurseForge, for mods, resource packs and shaders. *For 1.21.4 with
  Fabric* (the profile's version and loader) is on by default: it keeps both the search results and
  a mod's list of versions to what fits the profile. Rows mark the mods the profile has and the
  ones with an update. *Install*, on a row or in a mod's details, picks the newest file that fits,
  or the version you choose, with the mods it requires. A CurseForge file whose author turned off
  downloads by other apps opens on CurseForge for you to download; Strata finds it in your
  Downloads folder. CurseForge needs your own API key in Settings.
- **Updates**: *Check for updates* asks Modrinth and CurseForge for newer files for the profile's
  version and loader, and *Update all* installs them. A beta or alpha is offered only in place of
  a beta or alpha. Every download is checked against the hash its source gives.
- **Config**: the files in the profile's `config` folder, with syntax colours for `.toml`,
  `.json`, `.json5`, `.yaml`, `.cfg` and `.properties`; JSON and YAML are checked as you type and
  can be formatted, as on [Valheim's Config page](valheim.md). *Edit config* in a mod's details or
  menu opens the file it most likely owns.
- **[Modpacks](modpacks.md)** on a Strata Mod Host server share a profile's Modrinth and CurseForge
  files, its Minecraft version and loader, and its `config` folder.
- **Launch** adds the profile to the Minecraft Launcher as an installation named
  *<profile> (Strata)*, whose game folder is the profile's folder, then opens the launcher with it
  selected. Press *Play* there; the launcher downloads the game and the loader's libraries. For
  Fabric and Quilt, Strata first writes the loader's version file into `.minecraft\versions`.
  The launcher writes its installations file when it closes, so Strata changes the file only
  while the launcher is closed. When the launcher is already open, Strata brings it up and asks
  you to choose the installation there, or to close the launcher first if the profile has no
  installation yet. The first time, the
  launcher's own file is kept as `launcher_profiles.json.strata-original`. Deleting a profile
  takes its installation out of the launcher.
- **NeoForge and Forge**: Strata installs and checks their mods, but cannot install the loaders
  themselves yet. Install one for the profile's Minecraft version with its own installer (*Install
  client*, into the same `.minecraft` folder); *Launch* then uses the newest one installed.

*Settings* sets the `.minecraft` folder and the launcher when Strata does not find them, and turns
Modrinth or CurseForge off for Minecraft.
