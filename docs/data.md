# Safety and stored files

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
  the install. Mod READMEs and Nexus and CurseForge descriptions are sanitized before they are
  shown, and their links open in your browser.
- A file only you can download (from Nexus Mods without Premium, or from CurseForge when its author
  turned off downloads by other apps) is looked for in your Downloads folder by its name, and for
  CurseForge by its fingerprint as well. Nothing is installed until you click Install.
- The Nexus Mods and CurseForge keys stay on this machine, in Windows' Credential Manager. The nxm:// link handler is only registered when you
  turn it on, and turning it off gives the links back to whichever program had them. The installed
  app registers strata:// links for your Windows user when it starts; such a link only ever
  offers to add a mod source or follow a modpack, or finishes a Strata Mod Host sign-in you started,
  and nothing is added until you agree. Strata Mod Host sign-ins are kept in Windows' Credential
  Manager.
- The embedded Workshop page can only show Steam's own sites and has no access to the app's
  functions; other links open in your browser.

## Where things are stored

`%APPDATA%\strata.modmanager\`:

```
app.json                                the game shown, the nxm:// link handler, SteamCMD's path, imports already offered
modhost-accounts.json                   the Strata Mod Host servers you signed in to (the tokens are in Credential Manager)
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
valheim\modpacks\                       modpack versions and their settings files, as downloaded or published
```

Off Windows, the Nexus Mods and CurseForge keys are kept in `nexus-key` and `curseforge-key`
there, readable only by you.

Set `STRATA_DATA_DIR` to use another folder, which is handy for testing. The appearance settings
and the widths of the details panes are kept by the webview instead, under
`%LOCALAPPDATA%\strata.modmanager\EBWebView`, so the colours are known before the first screen
is drawn.
