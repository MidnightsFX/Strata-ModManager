import { useMemo } from "react";
import { Ban, Boxes, Compass, FileCog, Layers, ListOrdered, Settings2, Users } from "lucide-react";
import logoLe from "../../assets/games/skyrim.png";
import logoSe from "../../assets/games/skyrimse.png";
import { deployModsUi } from "../../deploy/mods";
import { fomodHost } from "../../deploy/fomod";
import { deployProfilesUi } from "../../deploy/profiles";
import { summarize, type Summary } from "../../shell/summary";
import { useShell } from "../../shell/store";
import { isDirty } from "../../mods/ordered";
import { nexusBrowse } from "../../mods/NexusBrowse";
import { BrowsePage } from "../../pages/Browse";
import { ConfigPage } from "../../pages/Config";
import { ModpacksPage } from "../../pages/Modpacks";
import { ModsPage } from "../../pages/Mods";
import { confirmLeave, orderedKeys, OrderedModsPage } from "../../pages/OrderedMods";
import { ProfilesPage } from "../../pages/Profiles";
import { SettingsPage } from "../../pages/Settings";
import type { GameUi, SidebarParts } from "../registry";
import type { Edition } from "./api";
import { pluginsUi } from "./plugins";
import { settingsUi } from "./settings";
import { createSkyrim } from "./store";

function skyrimUi(e: Edition, logo: string, about: string): GameUi {
  const k = createSkyrim(e.game);
  const { useGame, useMods, usePlugins } = k;
  const nexus = nexusBrowse({
    game: e.game,
    search: k.api.nexusSearch,
    adult: () => false,
    useScan: () => useMods((s) => s.scan),
    install: (modId, fileId) => void useGame.getState().installNexus(modId, fileId),
  });
  const mods = deployModsUi(k, { showNexus: nexus.show, loader: { name: e.scriptExtender, nexusMod: e.scriptExtenderMod } });
  const ordered = pluginsUi(k, e);
  const Hosts = fomodHost(e.game, k.api);

  function useSidebar(): SidebarParts {
    const s = useGame();
    const scan = useMods((m) => m.scan);
    const plugins = usePlugins();
    const on = scan?.mods.filter((m) => m.enabled).length ?? 0;
    const viaLoader = !!scan?.loader && !s.settings?.skipScriptExtender;
    return {
      profileMeta: scan ? `${on} of ${scan.mods.length} mods on · ${plugins.active.length} plugins${isDirty(plugins) ? " · unsaved" : ""}` : "",
      launch: {
        label: `Launch ${e.short}`,
        title: `Put the profile in the game folder and start the game${viaLoader ? ` through ${e.scriptExtender}` : ""}`,
        disabled: !s.env?.exe || !s.profile,
        run: () => s.launch(),
      },
      launchMore: [{ label: "Launch without mods", icon: <Ban size={15} />, disabled: !s.env?.exe, onClick: () => s.launch(true) }],
      footNote: viaLoader ? `Starts through ${e.scriptExtender}` : e.name,
    };
  }

  function useSummary(): Summary | null {
    const scan = useMods((m) => m.scan);
    const issues = usePlugins((p) => p.issues);
    return useMemo(() => (scan ? summarize([...scan.issues, ...issues], scan.mods.filter((m) => m.latest).length) : null), [scan, issues]);
  }

  function useModsBadge(): Summary | null {
    const scan = useMods((m) => m.scan);
    return useMemo(() => (scan ? summarize(scan.issues, scan.mods.filter((m) => m.latest).length) : null), [scan]);
  }

  function usePluginsBadge(): Summary | null {
    const issues = usePlugins((p) => p.issues);
    return useMemo(() => summarize(issues, 0), [issues]);
  }

  return {
    id: e.game,
    logo,
    about,
    pages: [
      { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage, useBadge: useModsBadge },
      { id: "plugins", label: "Plugins", icon: <ListOrdered size={16} />, Component: OrderedModsPage, useBadge: usePluginsBadge },
      { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage, source: "nexus" },
      { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
      { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
      { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
      { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
    ],
    useLoaded: () => ({ ready: useGame((s) => s.ready), error: useGame((s) => s.loadError) }),
    load: () => useGame.getState().init(),
    loadingText: `Reading your ${e.name} mods…`,
    useSidebar,
    useSummary,
    profiles: deployProfilesUi(k, {
      blurb: "Each profile is a set of the installed mods in its own order, with its own plugin load order. The profile in use is the one in the game folder.",
      namePlaceholder: "e.g. Survival playthrough",
      starts: [{ value: "new", label: "No mods, the game's own plugins" }],
      copyNote: ", with its mods and load order",
    }),
    mods,
    ordered,
    modpacks: {
      community: e.community,
      useContent: () => {
        const scan = useMods((s) => s.scan);
        const order = usePlugins((s) => s.saved);
        return useMemo(() => ({ scan, order }), [scan, order]);
      },
      changed: (id) => useGame.getState().reloadProfiles(id),
      addSources: async () => false,
      fileNames: { "profile/plugins.txt": "the plugin load order", "profile/installers.json": "the choices made in installers" },
    },
    // The game's .ini files are outside every profile, so a modpack carries none of them.
    config: {},
    settings: settingsUi(k, e),
    browse: { useTabs: () => [{ id: "nexus", label: "Nexus Mods", source: "nexus", Panel: nexus.Panel }] },
    Hosts,
    keys: (ev) => {
      if (!useGame.getState().ready) return;
      const ctrl = ev.ctrlKey || ev.metaKey;
      if (ctrl && ev.key.toLowerCase() === "f") {
        ev.preventDefault();
        document.getElementById("page-search")?.focus();
      } else if (useShell.getState().view === "plugins") {
        orderedKeys(ev, ordered);
      } else if (ev.key === "F5") {
        ev.preventDefault();
        void useMods.getState().rescan();
      }
    },
    canLeave: () => confirmLeave(ordered, useGame.getState().profile?.name),
    closeWarning: async () => {
      const s = useGame.getState();
      return s.ready && isDirty(usePlugins.getState()) ? `The load order of ${s.profile?.name ?? "this profile"} has unsaved changes.` : null;
    },
    handleLinks: (links) => useGame.getState().handleLinks(links),
    reload: async () => {
      if (useGame.getState().ready) await useGame.getState().init();
    },
  };
}

export const skyrimse = skyrimUi(
  { game: "skyrimse", community: "skyrim-special-edition", name: "Skyrim Special Edition", short: "Skyrim SE", scriptExtender: "SKSE64", scriptExtenderMod: 30379, lightPlugins: true },
  logoSe,
  "Nexus Mods and archives with their installers, the plugin load order sorted by LOOT, and SKSE64. Anniversary Edition too.",
);

export const skyrim = skyrimUi(
  { game: "skyrim", community: "skyrim", name: "Skyrim", short: "Skyrim", scriptExtender: "SKSE", scriptExtenderMod: 100216, lightPlugins: false },
  logoLe,
  "The original Skyrim of 2011 (Legendary Edition): Nexus Mods and archives with their installers, the plugin load order sorted by LOOT, and SKSE.",
);
