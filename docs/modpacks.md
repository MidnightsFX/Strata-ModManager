# Modpacks

A modpack is a profile shared through a [Strata Mod Host](https://github.com/MidnightsFX/Strata-Mod-Host) server:
its mods, where each one comes from, and the settings files it shares. Every game can follow and
publish modpacks.

- **Servers**: *Settings → Strata Mod Host* lists the servers every game looks for modpacks on, and the sign-ins
  that publish to them. Following a modpack by its link adds its server there. Strata also looks on the servers of
  the modpacks you already follow, and for Valheim, V Rising and Hades II on the Strata Mod Host servers among their
  mod sources.
- **Following**: the *Modpacks* page lists the game's modpacks on those servers; *Follow* makes a new profile from
  one. *Follow by link…* takes a modpack's *Subscribe in Strata* link or the address of its page, and the button on
  the page opens Strata itself.
- **Updates** apply only what the modpack changed since the version the profile has: mods it added are installed,
  mods it dropped are removed, and changes you made yourself stay. Where you and the modpack changed the same mod
  or setting, or both changed the load order in different ways, the update asks.
  - *Update automatically* (on by default) applies updates that ask nothing as soon as they are found.
  - *Match the modpack exactly* undoes your own changes instead of keeping them.
  - A mod that cannot be downloaded is left out, and offered again with the next update.
  - Launching with an update waiting asks whether to update first. An update to a profile whose list you are
    editing asks whether to keep your unsaved changes.
  - A profile is not updated while the game or a server runs with it, except in Minecraft.
- **Load order**: for Conan Exiles, RimWorld, Skyrim and Grounded 2 the modpack's order is the profile's. Mods it adds go after the
  mod above them in the modpack; mods you added yourself stay after the mod they followed.
- **The game's version**: a modpack notes what the game must be, such as Conan's edition, RimWorld's version or
  Minecraft's version and loader. A Conan or RimWorld profile on another one gets a warning. A Minecraft update that
  changes it asks first; without the change, the mods it adds or updates are held back and offered again.
- **Publishing**: *Publish as a modpack…* in a profile's menu, or the *Modpacks* page. It needs a sign-in to the
  server, through the browser or with an API token.
  - A markdown file chosen as its *README* shows on the modpack's page, and *Change the README…* in the modpack's
    menu replaces it without a new version. Servers older than Strata Mod Host 0.3.0 take none.
  - An image chosen as its *Icon* (PNG, JPEG or WebP, at most 512 KB and 1024 pixels a side) shows beside the
    modpack on the server's site, on the *Modpacks* page and when following it, and *Change the icon…* in the
    modpack's menu replaces it without a new version. A modpack without one shows its first letter. Servers older
    than Strata Mod Host 0.3.0 take none.
  - The profile's later changes are published by themselves 10 seconds after they settle (*Publish changes
    automatically*), or after *Review*.
  - Settings files shared for the first time always wait for your OK, since they can hold passwords.
  - *Choose what is shared* keeps mods and settings files out, and the button beside a setting on the *Config*
    page keeps that one setting out.
  - A mod Strata cannot name for others, such as one added by hand, stays out and is listed under *Can't be in a
    modpack* with the reason. Mods that others in the profile need say so.
- **Counts**: the *Modpacks* page says how many of each modpack profile's mods the modpack names, and *Details*
  lists the rest: mods that cannot be in a modpack, dependencies the modpack does not name (installing its mods
  brings them along), and mods in only one of the two.
  - If the modpack was published from somewhere else in the meantime, you replace that version or follow it from
    then on.

## What each game shares

| Game | Mods | Settings files | Game version |
| --- | --- | --- | --- |
| Valheim | Thunderstore, Hexium, Nexus Mods and Strata Mod Host packages | `BepInEx/config` | – |
| V Rising | the same as Valheim | `BepInEx/config` | – |
| Hades II | Thunderstore and Strata Mod Host packages | `ReturnOfModding/config` | – |
| Conan Exiles | Steam Workshop items, in load order | the profile's server `.ini` files | edition |
| RimWorld | Steam Workshop items and the game's own content, in load order | mod settings, `Config/Mod_*.xml` | version |
| Minecraft | Modrinth and CurseForge files | `config/` | version and loader |
| Skyrim, Skyrim Special Edition | Nexus Mods files, in order | the plugin load order and installers' choices | – |
| Grounded 2 | Nexus Mods files, in order | installers' choices | – |

- **Valheim, V Rising and Hades II**: Thunderstore modpack packages are followed from *Browse*. A modpack never puts
  an older mod loader in place than the newest, since old ones stop starting the game after a game update. What the
  loader rewrites on every start (comments, order, new settings at their default) is not a change. See
  [Valheim](valheim.md).
- **Conan Exiles**: the server, admin and RCON passwords are never shared, and an update never writes them.
  Workshop items download through Steam, or with SteamCMD when Steam is not running. A mod the modpack drops is taken
  off the profile's list but stays subscribed, since every profile shares Workshop items.
- **RimWorld**: following makes an isolated profile, which starts with a copy of your game options and key bindings;
  `ModsConfig.xml`, `Prefs.xml` and `KeyPrefs.xml` are never shared. Expansions you do not have are left out with a
  warning. Your own mods stay below Core and the expansions.
- **Minecraft**: a jar added by hand cannot be shared. A CurseForge file whose author turned off downloads by other
  apps waits for you to download it on CurseForge, as in *Browse*.
- **Skyrim and Grounded 2**: mods installed from an archive on disk cannot be shared, and neither are the game's
  `.ini` files, which every profile shares.
  - Mods with an installer install with the choices the author made. Strata asks only when an installer no longer has
    those choices.
  - Without Nexus Mods Premium, each file waits for you to download it on its page. A mod you download later still
    goes where the modpack has it, and so do its plugins.
  - A mod another profile already has is used as it is, without a download.
  - The plugin load order holds the plugins of the modpack's mods. Yours keep their place among them.

Strata Mod Host's [API docs](https://github.com/MidnightsFX/Strata-Mod-Host/blob/master/docs/api.md#definitions)
describe the two formats a modpack is stored in.
