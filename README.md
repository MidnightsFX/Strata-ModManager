# Strata

![Strata: browsing Valheim mods, a profile's mods, a mod's settings, a RimWorld load order, Skyrim mods from Nexus Mods and Minecraft mods from Modrinth](docs/images/preview.gif)

A fast mod manager for **Valheim**, **RimWorld**, **Conan Exiles**, **Minecraft**, **Skyrim** (Special Edition and
the original), **Grounded 2**, **V Rising** and **Hades II**, on Windows, Linux and macOS.

More: [Valheim](docs/valheim.md) · [RimWorld](docs/rimworld.md) · [Conan Exiles](docs/conan.md) · [Minecraft](docs/minecraft.md) · [Skyrim](docs/skyrim.md) · [Grounded 2](docs/grounded2.md) · [V Rising](docs/vrising.md) · [Hades II](docs/hades2.md) · [Modpacks](docs/modpacks.md) ·
[Command line](docs/cli.md) · [Safety and stored files](docs/data.md) · [Development](docs/development.md)

Missing a game? [Request it](https://github.com/MidnightsFX/Strata-ModManager/issues/new?template=game-request.yml).

## Install and get started

1. Download from the [latest release](https://github.com/MidnightsFX/Strata-ModManager/releases/latest):
   - **Windows:** run `strata_<version>_x64-setup.exe`. It isn't code-signed yet, so SmartScreen may ask you to
     confirm (**More info → Run anyway**).
   - **Linux:** `strata_<version>_amd64.AppImage` (make it executable, then run it), or
     `sudo apt install ./strata_<version>_amd64.deb` on Debian and Ubuntu. Launching Valheim, V Rising or Hades II with a
     profile and Steam subscriptions are Windows-only for now.
   - **macOS:** open `strata_<version>_universal.dmg` and drag Strata into Applications. It isn't signed by
     Apple yet, so the first time macOS won't open it: click **Done**, then **Open Anyway** in **System
     Settings → Privacy & Security**. Valheim, RimWorld and Minecraft have Mac versions; launching Valheim with
     a profile and Steam subscriptions are Windows-only for now.
   Strata looks for new versions itself: when one is out, an **Update** button at the top right of
   the window shows what changed, installs it and restarts. Copies of 0.4.0 and older need the new
   installer once.
2. Start Strata. The first time, a short setup lists the games it found, each switched on (turn off the ones
   you don't want), offers to bring over the profiles other mod managers have for them, and shows you around.
   **Settings → Games → Run setup again** brings it back.
3. Pick the game in the strip of game icons on the left, where each icon also counts the game's problems and
   updates. Drag the icons to reorder them; games past the first five are under **…**. Strata finds Steam
   installs; otherwise set the game folder in **Settings**.
4. **Valheim:** pick or create a profile, find mods in **Browse**, click **Install**, then **Launch Valheim**. Gale
   and r2modman profiles can be imported in the setup or from **Profiles → Import**.
5. **RimWorld:** double-click or drag mods into **Active**, click **Auto-sort**, then **Launch RimWorld**.
6. **Conan Exiles:** drag mods into **Active** in the order they should load (lower wins), **Save**, then
   **Launch Conan Exiles**.
7. **Minecraft:** choose the profile's Minecraft version and mod loader, find mods in **Browse** (Modrinth or
   CurseForge), click **Install**, then **Launch Minecraft** and press **Play** in the Minecraft Launcher.
8. **Skyrim:** find mods in **Browse** (Nexus Mods) or **Install from file**, answer their installers, order the
   plugins on **Plugins** (**Auto-sort** uses LOOT once it is set up in **Settings**), **Save**, then **Launch**.
9. **Grounded 2:** find mods in **Browse** (Nexus Mods) or **Install from file**, get UE4SS when a mod needs it, then
   **Launch Grounded 2**.
10. **V Rising:** as for Valheim, pick or create a profile, find mods in **Browse**, click **Install**, then
    **Launch V Rising**; the **Server** page runs its server with a profile's mods.
11. **Hades II:** as for Valheim, pick or create a profile, find mods in **Browse**, click **Install**, then
    **Launch Hades II**.

## Command line

`strata-cli` searches, installs and updates mods and manages and shares profiles from a terminal, for every game, on
Windows, Linux and macOS, and works beside an open window. For example
`strata-cli -g valheim install RandyKnapp-EpicLoot` installs Epic Loot and the mods it needs into Valheim's
profile in use. It comes with the app: the Windows installer puts it on your PATH, the `.deb` installs
`/usr/bin/strata-cli`, and on macOS **Settings → Command line** shows how to link it. Each release also has it
alone, for servers and computers without the app. See [Command line](docs/cli.md).

## Share a profile

**Share…** in a profile's menu on **Profiles**, or the share button on **Mods**, makes a code to paste in a chat,
or a `.strata` file when that is too long, with the profile's mods and the settings you changed. It holds the
profile itself, so nothing is uploaded. Settings that look like passwords or tokens stay out unless you put them
in, and mods others could not download are left out and listed. To use one, choose **Profiles → Import**: it shows
what the code holds, then makes a new profile.

For friends who use r2modman or Gale, the same dialog can upload a Valheim, V Rising or Hades II profile to
Thunderstore for a code those apps read. If a mod is only on Hexium, the profile goes there instead, and only Gale
and Strata can read its code. Anyone with the code can read the mods and settings in it.

## Modpacks

Every game can follow and publish modpacks on a
[Strata Mod Host](https://github.com/MidnightsFX/Strata-Mod-Host) server: add the server in **Settings → Strata Mod Host**, or click **Subscribe in Strata** on a modpack's page.
**Modpacks** lists the game's modpacks, and **Follow** makes a profile that keeps up with one. To share a profile,
choose **Publish as a modpack…** in its menu on **Profiles**. See [Modpacks](docs/modpacks.md).

## Add a custom mod source

Strata can read Valheim, V Rising and Hades II mods from any server with Thunderstore's package API, such as a
[Strata Mod Host](https://github.com/MidnightsFX/Strata-Mod-Host) server. To run your own, follow its
[install steps](https://github.com/MidnightsFX/Strata-Mod-Host#install).

- **From the server's site:** click **Add to Strata Modmanager**, then confirm in Strata.
- **By hand:** in **Settings → Mod sources**, click **Add a source…**, enter a name, the address
  (`https://mods.example.com`) and the community (`valheim`, `v-rising` or `hades-ii`), click **Check and add**, then **Save** in the bar at the bottom.

The source then shows up in **Browse** beside Thunderstore (and Hexium for Valheim). Plain `http://` works only for a server on the
same machine.
