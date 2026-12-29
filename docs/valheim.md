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
- **A mod's page and likes**: the icons before the bin in a mod's details open its page on the
  site it came from (the website its author gave may be somewhere else) and like it there: an
  endorsement on Nexus Mods (with your API key in *Settings*), or a like on a Strata Mod Host
  server you are signed in to in *Settings*. Thunderstore and Hexium take likes only on their own
  pages, so there the thumbs-up opens the mod's page for you to like it.
- **Problems from the log**: the profile's BepInEx log (`BepInEx/LogOutput.log`, which the game
  and the dedicated server both write) is read when the game or server Strata started quits, and
  when you come back to the app after it changed. These show with the other problems, marked
  *Log* on the mod's row:
  - mods BepInEx did not load: a mod they need is missing or did not load, they do not work with
    another mod, or they failed while loading;
  - mods installed twice, where BepInEx skipped one copy;
  - mods made for another BepInEx version;
  - errors and exceptions a mod logged, matched to the mod by its log name or by the code in the
    stack trace.

  The mod's details show the lines, and *Open log* shows the log at that line, with *Open in
  editor*. Errors no mod in the profile is to blame for are left out. Problems go away when the
  next run's log no longer has them, when the mod is turned off, or when it is installed again
  or updated. The **×** beside a problem dismisses it until the game or server runs again, such as
  a mod's load failure after you removed the mod; the crossed-out eye ignores that message in
  every profile for good. *N hidden* at the right of the problems lists both, with *Show again*.
  A second copy of the game running at the same time writes `LogOutput.log.1` (up to
  `.4`); it is read only when it was written since the profile last started.
- **Browse**: search, sort and filter every source's mods in the app, with icons, downloads,
  ratings, categories, README, changelog and every version. Every source's rows mark the mods
  the profile has, and the ones with an update, and carry an *Install* or *Update* button.
  Installing works out the dependencies and shows the list first when it brings more than the one
  mod. A mod that is installed updates only from the source it came from. The details pane closes
  and resizes as on the Mods page.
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
- **Import and export**: the setup at the first start offers the Gale and r2modman profiles on
  this computer, and later starts ask about any it has not offered before, with each profile's
  size; the ones made for ValheimAutoTest runs start unticked. Importing copies a profile (the original is untouched),
  leaving out BepInEx's caches, dumped assemblies and logs, and makes way for the empty Default
  profile if that was never used. *Don't ask again* stops the question; *Profiles → Import* copies
  a Gale or r2modman profile by hand any time, and also imports an `.r2z` export or an
  r2modman/Gale code. A profile exports as `.r2z`, and *Share… → Make an r2modman/Gale code…*
  uploads it to Thunderstore for users of those apps, or to Hexium when a mod in it is only there,
  which r2modman cannot read. Anyone with the code can read the mods and settings in it. Mods neither
  site has, such as Nexus and local ones, are left out.
- **Config**: every config file of the profile, BepInEx `.cfg` and `.ini` files as forms with each setting's
  description, type, allowed values and default (only the changed values are written back), or as
  text with syntax colours for `.cfg`, `.ini`, `.json`, `.yaml` and `.toml`. JSON and YAML files
  are checked as you type (problems are marked on their line and listed under the file), and
  *Format* re-indents them without changing a value or dropping a comment. A mod with more than
  one file shows as a folder: picking it opens the mod's `.cfg`, and its other files and
  subfolders are listed under it. *Edit config* in a mod's details or menu opens its file here,
  and the file links back to its mod. Edits wait in a bar with *Save* and
  *Discard*; leaving the file, page, profile or game with edits asks which.
- **[Modpacks](modpacks.md)** name mods at exact versions (from Thunderstore, Hexium, Nexus Mods or
  a Strata Mod Host server) and carry the profile's `BepInEx/config` files.
  - Thunderstore modpack packages are followed from *Browse*, in the Modpacks category.
  - A modpack whose mods come from servers you have not added asks to add them as mod sources.
  - A modpack never puts an older BepInExPack in place than the newest: old ones stop starting the
    game after a game update.
  - What BepInEx rewrites on every start (comments, order, new settings at their default) is not a
    change, so it is never published.
- **Dedicated server**: run the Valheim Dedicated Server with a profile's mods, chosen on the
  Server page apart from the profile in use: name, world, port, password, public and crossplay,
  world preset and modifiers, save interval and backups, with the live log. *Stop* asks the server
  to save and quit, the way Ctrl+C would; *Join from the game* starts the game with the server's
  profile and joins it. Without a server from Steam, *Install with
  SteamCMD* installs a copy of the app's own (setting up SteamCMD first), and *Update server*
  brings that copy up to date.
