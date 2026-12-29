**0.10.0**
- A profile of any game can be shared from the Mods or Profiles page as a text code or a file, without uploading it anywhere, and importing one first shows what it holds.
- Shared profiles leave out settings that look like passwords or tokens unless you put them in.
- Valheim, V Rising and Hades II profiles can be uploaded to Thunderstore for a code that r2modman and Gale can import, or to Hexium for Gale when a mod is only there.
- Profiles exported for r2modman now include the mod loader, so the game starts with its mods there.
- RimWorld's old profile codes can still be imported, but the new ones need this version of Strata.
- strata-cli can share a profile and import every kind of code and file the window can.

**0.9.0**
- Adds Hades II: mods from Thunderstore with a separate set for each profile, Gale and r2modman imports, and problems read from the game's log.
- Modpacks can now be followed and published for V Rising, Hades II, both Skyrim editions and Grounded 2.
- Changing only the order of a modpack's mods is now published too.

**0.8.0**
- Strata now has a macOS version for Apple Silicon and Intel Macs, which finds Valheim, RimWorld and Minecraft there.
- Adds strata-cli, a command line that searches, installs, updates and sorts mods and manages profiles for every game, also on servers without the app.
- The window picks up changes made from the command line and never saves over them.
- Steam Workshop mods can be searched from the command line with your own Steam Web API key, set in Settings.

**0.7.0**
- Adds Grounded 2: mods from Nexus Mods or archives, including UE4SS and the mods that need it, each profile put into the game folder when it is in use.
- Adds V Rising: BepInEx mods from Thunderstore and Nexus Mods with a separate set for each profile, Gale and r2modman imports, and a server that runs a profile's mods.
- Stopping a server now always lets it save and close, however Strata itself was started.
- Installing a dedicated server no longer fails the first time SteamCMD is used.

**0.6.1**
- A modpack you publish can have an icon, which you can change later from the modpack's menu, and modpacks show their icons wherever Strata lists them.

**0.6.0**
- A modpack you publish can have a README, a markdown file shown on its page on the server, which you can change later from the modpack's menu.
- A mod's details have a button that opens its page on the site it came from, and a thumbs-up that likes it there, or opens the page when that site only takes likes on its own pages.
- A Modrinth access token can be added in Settings so the thumbs-up can follow Modrinth projects.

**0.5.1**
- Problems from a game's log can be dismissed until the game runs again, or ignored for good, and shown again from the problems list.

**0.5.0**
- Strata now finds its own new versions and installs them in place when you click Update.
- The Modpacks page shows how many of a profile's mods its modpack names, and why the others are left out.
- RimWorld mods show the newest game version they are made for, and their descriptions look the way they do on the Workshop.
- Browse keeps its place in the list after you install or update a mod.
- Buttons that don't fit in a page's top bar move into a … menu, which turns orange when it holds one that needs you.
- Fewer messages pop up, and every message now closes by itself.

**0.4.0**
- Adds Conan Exiles, with its load order, Workshop mods, profiles and dedicated server.
- Adds Minecraft: Java Edition, with mods from Modrinth and CurseForge and each profile launched through the Minecraft Launcher.
- Adds Skyrim Special Edition and the original Skyrim, with Nexus Mods downloads, mod installers, plugin load order and sorting with LOOT.
- Modpacks can now be followed and published for every game, not just Valheim.
- A first-start setup finds your games, brings over profiles from other mod managers and shows you around.
- Games sit in a strip of icons that counts each game's problems and updates, and can be reordered or turned off.
- Each game's mod sources can be turned off, and a mod you download by hand is found and installed with one click.
- Valheim and Minecraft show the problems their game logs report, such as mods that failed to load or caused a crash.
- Browse marks the mods you have and the ones with updates, with an install or update button on every row.
- Workshop mods with an update waiting are marked on the Mods page and can all be updated at once.
- The Valheim and Conan Exiles dedicated servers can be installed and updated from the app and run with a profile of their own.
- The config editor colours more file types, checks JSON and YAML as you type, and asks before dropping unsaved edits.
- On Windows, Nexus Mods and CurseForge keys are now kept in the system's credential store.

**0.3.0**
- Steam Mod Manager is now called Strata.
- Adds Valheim, with profiles that each keep their own mods and start the game with them.
- Valheim mods can be found, installed and updated from Thunderstore, Hexium, Nexus Mods and your own mod servers.
- Gale and r2modman profiles can be brought over, and profiles can be exported and imported as files or codes.
- Mods you build yourself can be linked into a profile so it always has the latest build.
- Each mod's settings can be edited as a form that describes every setting.
- Valheim modpacks can be followed and published, and updating one keeps your own changes.
- The Valheim dedicated server can be run with a profile's mods.
- Adds colour themes and a choice of how large mods are drawn.

**0.2.0**
- A RimWorld mod's warning that it isn't made for your game version can be dismissed, and comes back when the game updates.

**0.1.0**
- First release, for RimWorld: arrange your mods by dragging them, with problems such as missing dependencies checked as you go.
- Auto-sort orders mods by their own rules, your rules and the community's rules.
- Profiles each keep their own mod list, and can keep their own saves and mod settings too.
- The Saves page lists every save with its mods and how they differ from the current profile.
- Mod lists can be shared as codes or files, or imported from other tools, saves and Workshop collections.
- The Steam Workshop opens inside the app, where mods can be subscribed to, updated or downloaded with SteamCMD.
