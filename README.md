# Strata

![Strata: browsing Valheim mods, a profile's mods, a mod's settings and a RimWorld load order](docs/images/preview.gif)

A fast mod manager for **Valheim** and **RimWorld**, on Windows and Linux.

More: [Valheim](docs/valheim.md) · [RimWorld](docs/rimworld.md) · [Safety and stored files](docs/data.md) ·
[Development](docs/development.md)

## Install and get started

1. Download from the [latest release](https://github.com/MidnightsFX/Strata-ModManager/releases/latest):
   - **Windows:** run `strata_<version>_x64-setup.exe`. It isn't code-signed yet, so SmartScreen may ask you to
     confirm (**More info → Run anyway**).
   - **Linux:** `strata_<version>_amd64.AppImage` (make it executable, then run it), or
     `sudo apt install ./strata_<version>_amd64.deb` on Debian and Ubuntu. Launching Valheim with a profile and
     Steam subscriptions are Windows-only for now.
2. Start Strata and pick the game at the top left. It finds Steam installs; otherwise set the game folder in
   **Settings**.
3. **Valheim:** pick or create a profile, find mods in **Browse**, click **Install**, then **Launch Valheim**. Strata
   offers to bring over your Gale and r2modman profiles the first time.
4. **RimWorld:** double-click or drag mods into **Active**, click **Auto-sort**, then **Launch RimWorld**.

## Add a custom mod source

Strata can read Valheim mods from any server with Thunderstore's package API, such as a
[Strata Mod Host](https://github.com/MidnightsFX/Strata-Mod-Host) server. To run your own, follow its
[install steps](https://github.com/MidnightsFX/Strata-Mod-Host#install).

- **From the server's site:** click **Add to Strata Modmanager**, then confirm in Strata.
- **By hand:** in **Settings → Mod sources**, click **Add a source…**, enter a name, the address
  (`https://mods.example.com`) and the community (`valheim`), click **Check and add**, then **Save settings**.

The source then shows up in **Browse** beside Thunderstore and Hexium. Plain `http://` works only for a server on the
same machine.
