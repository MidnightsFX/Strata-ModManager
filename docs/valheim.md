# Valheim

*Appearance*, at the top of either game's Settings, applies to every game: the colours (Strata, Blue or
Obsidian) and how large mods are drawn in the browse and installed lists.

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
- **Mod sources**, each with a switch in *Settings → Mod sources*; one turned off is not browsed,
  installed from or updated from:
  - **Thunderstore** and **Hexium** (hexium.gg, which uses Thunderstore's API). Their listings
    are kept on disk, so browsing works offline and starts instantly; they are refreshed when
    older than an hour, or on demand.
  - **Your own servers**: any server with Thunderstore's package API, such as a
    [Strata Mod Host](https://github.com/MidnightsFX/Strata-Mod-Host) server (*Settings → Mod
    sources → Add a source*). The app reads `/c/<community>/api/v1/package-listing-index/` (or
    `/c/<community>/api/v1/package/`), the packages' `download_url` and `icon`, and
    `/api/experimental/package/<owner>/<name>/<version>/readme/` and `/changelog/` when there.
    Plain http is allowed only for a server on this machine. A Strata Mod Host server's *Add to
    Strata Modmanager* button opens a `strata://add-source?url=<server>&community=<id>&name=<name>`
    link: the app checks the server, says how many packages it has and adds it once you agree.
    Strata Mod Host's [mod manager docs](https://github.com/MidnightsFX/Strata-Mod-Host/blob/master/docs/mod-managers.md)
    give the addresses to enter by hand.
  - **Nexus Mods**: search and read mods without an account. Downloads need your personal API key
    (*Settings → Nexus Mods*, kept in Windows' Credential Manager). Premium members install
    straight from the app; others click *Mod Manager Download* on the site, which sends an nxm://
    link to the app once *Open the site's Mod Manager Download links with this app* is on. When a
    modpack needs Nexus files, a dialog lists their pages; a file you download by hand instead is
    found in your Downloads folder and installed with one click. *Nexus updates* on the Mods page
    checks your Nexus mods for newer files.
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
- **Config**: every config file of the profile, BepInEx `.cfg` and `.ini` files as forms with each setting's
  description, type, allowed values and default (only the changed values are written back), or as
  text. A mod with more than one file shows as a folder: picking it opens the mod's `.cfg`, and
  its other files and subfolders are listed under it.
- **Modpacks**: a modpack names mods at exact versions (from Thunderstore, Hexium, Nexus Mods or
  a Strata Mod Host server) and carries settings files. Following one makes a new profile from it.
  - *Following*: the *Modpacks* page finds modpacks on your Strata Mod Host servers and follows one
    by its *Subscribe in Strata* link or page address, adding the server as a source if needed.
    Thunderstore modpack packages are followed from *Browse*. An update applies only what the
    modpack changed since the version the profile has: mods it added are installed, mods it
    dropped are removed, and changes you made yourself stay. Where you and the modpack changed
    the same mod or setting, the update asks. Updates apply by themselves unless they conflict or
    need a new source; *Match the modpack exactly* undoes your own changes instead. Launching with
    an update waiting asks whether to update first. A modpack never puts an older BepInExPack in
    place than the newest: old ones stop starting the game after a game update.
  - *Publishing* (*Profiles → Publish as a modpack*, or the *Modpacks* page) needs a sign-in to the
    Strata Mod Host server, through the browser or with an API token. The profile's later changes
    are published by themselves 10 seconds after they settle, or after *Review*; settings files
    shared for the first time always wait for your OK, since they can hold passwords. What BepInEx
    rewrites on every start (comments, order, new settings at their default) is not a change.
    *Choose what is shared* keeps mods and settings files out, and the button beside a setting on
    the *Config* page keeps that one setting out. If the modpack was published from somewhere else
    in the meantime, you replace that version or follow it from then on.
- **Dedicated server**: run the Valheim Dedicated Server with a profile's mods: name, world, port,
  password, public and crossplay, world preset and modifiers, save interval and backups, with the
  live log. *Stop* asks the server to save and quit, the way Ctrl+C would; *Join from the game*
  starts the game with the same profile and joins it. Without a server from Steam, *Install with
  SteamCMD* installs a copy of the app's own (setting up SteamCMD first), and *Update server*
  brings that copy up to date.
