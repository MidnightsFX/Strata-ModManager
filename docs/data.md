# Safety and stored files

## Safety

- The first time the app writes a game file it did not write itself (RimWorld's `ModsConfig.xml`,
  Conan Exiles' `modlist.txt`, the Minecraft Launcher's `launcher_profiles.json`), the original is
  kept next to it with `.strata-original` added to its name.
- Minecraft: the launcher's installations file is only changed while the launcher is closed, and
  only Strata's own installations in it. Fabric and Quilt version files go into
  `.minecraft\versions` as their installers would write them.
- Skyrim and Grounded 2: the profile in use goes into the game folder as hard links or copies,
  each recorded in `deployed.json`. A game file a mod replaces is kept as `<file>.strata-original`
  and put back when the mod goes. A file Strata put there that someone changed since is left
  alone, and nothing in the game folder changes while the game runs. Skyrim's `plugins.txt` (and
  the original game's `loadorder.txt`) are written whole, as the game writes them.
- Deleting a profile moves its folder (with an isolated profile's saves) to `deleted-profiles`
  instead of erasing it. Removing a local Valheim, V Rising or Hades II mod moves it to the profile's `.trash` folder.
- Valheim, V Rising and Hades II: files are only ever copied into the game or server folder at launch, each recorded with
  its hash in `deployed.json`. A file there that the app did not put there is replaced only after
  asking, and kept as `.strata-backup`. Restoring the vanilla game folder removes only the app's
  files that nobody changed since, and puts back what they replaced.
- Mods are not changed while the game or a server is running with their profile (the mod
  loader holds the profile's log open; the app checks for that).
- Game logs are only read, never changed. The log viewer and *Open in editor* open only the log
  files of the profile shown.
- Archives are unpacked only inside their target folder; entries that would land elsewhere stop
  the install. Mod READMEs and descriptions (a RimWorld mod's own, and those from Nexus,
  CurseForge and the Workshop) are sanitized before they are shown, and their links open in your
  browser.
- A file only you can download (from Nexus Mods without Premium, or from CurseForge when its author
  turned off downloads by other apps) is looked for in your Downloads folder by its name, and for
  CurseForge by its fingerprint as well. Nothing is installed until you click Install.
- The Nexus Mods, CurseForge and Steam Web API keys and the Modrinth token stay on this machine, in Windows' Credential Manager. The nxm:// link handler is only registered when you
  turn it on, and turning it off gives the links back to whichever program had them. The installed
  app registers strata:// links for your Windows user when it starts; such a link only ever
  offers to add a mod source or follow a modpack, or finishes a Strata Mod Host sign-in you started,
  and nothing is added until you agree. Strata Mod Host sign-ins are kept in Windows' Credential
  Manager.
- The Windows installer adds Strata's folder to your user PATH so `strata-cli` works in a new
  terminal, keeping the rest of PATH as it was, and the uninstaller takes it off again.
- A modpack only writes settings files in the profile's own settings folder (`BepInEx/config`,
  Hades II's `ReturnOfModding/config`, Conan's server `.ini` files, RimWorld's `Config/Mod_*.xml`,
  Minecraft's `config`), with the extensions settings files have. For Skyrim and Grounded 2 it
  writes none, and only sets the profile's plugin load order. Conan's server, admin and RCON
  passwords are never published and never written by an update.
- Strata looks for a new version of itself on GitHub, and installs one only when you click
  **Update and restart**, and only if it is signed with Strata's release key for the version it
  claims to be. Your profiles and settings are not touched.
- The embedded Workshop page can only show Steam's own sites and has no access to the app's
  functions; other links open in your browser.

## Where things are stored

`%APPDATA%\strata.modmanager\`:

```
app.json                                the game shown, games turned off, whether the first-start setup ran, the nxm:// link handler, SteamCMD's path, imports already offered
modhost-accounts.json                   the Strata Mod Host servers you signed in to (the tokens are in Credential Manager)
modhost-servers.json                    the Strata Mod Host servers in Settings
<game>\modpacks\                        modpack versions and their settings files, as downloaded or published
<game>\strata.lock                      held while the window or strata-cli changes the game, so only one does at a time
<game>\changed                          left by strata-cli after a change, which tells an open window to read the game again
steamcmd\                               SteamCMD, when set up by the app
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
valheim\dedicated-server\               the dedicated server, when the app installed it with SteamCMD
vrising\                                the same files as valheim\
hades2\                                 the same files as valheim\, with Hell2Modding profiles and no server
conan\settings.json                     settings, and the mods set to load first or last
conan\profiles\<id>\                    one folder per profile (profile.json, server\ with its server settings)
conan\cache\required.json               which Workshop items each mod requires, as Steam said
conan\server.json                       the dedicated server the app started
conan\dedicated-server\                 the dedicated server, when the app installed it with SteamCMD
minecraft\settings.json                 settings
minecraft\profiles\<id>\                one game folder per profile (profile.json, mods, packs, worlds, options)
skyrimse\settings.json                  settings (skyrim\ for the original game, the same files)
skyrimse\profiles\<id>\profile.json     the profile's mods in order and its plugin load order
skyrimse\mods.json                      every installed mod: its source, version and installer choices
skyrimse\mods\<mod>\                    the installed mods, once each (Settings → Mods folder moves them)
skyrimse\mods\.downloads\               the archives mods came from, for reinstalls; deleted with the last mod using them
skyrimse\deployed.json                  the files put in the game folder, and what they replaced
grounded2\                              the same files as skyrimse\, without a plugin load order
loot\, loot.json                        LOOT, when set up by the app, and the LOOT.exe you chose instead
loot-data\                              that LOOT's settings, masterlists and log, apart from a LOOT you run yourself
```

Off Windows, the Nexus Mods, CurseForge and Steam Web API keys are kept in `nexus-key`,
`curseforge-key` and `steam-key` there, readable only by you.

Set `STRATA_DATA_DIR` to use another folder, which is handy for testing. A folder without
`app.json` counts as a new install and opens on the first-start setup; an `app.json` holding
`{"onboarded": true}` skips it. The appearance settings
and the widths of the details panes are kept by the webview instead, under
`%LOCALAPPDATA%\strata.modmanager\EBWebView`, so the colours are known before the first screen
is drawn.
