import { useMemo } from "react";
import { Ban, Boxes, Compass, FileCog, Layers, Settings2, Users } from "lucide-react";
import logo from "../../assets/games/grounded2.png";
import type { DeploySettings } from "../../bindings/DeploySettings";
import type { Grounded2Env } from "../../bindings/Grounded2Env";
import { fomodHost } from "../../deploy/fomod";
import { deployModsUi } from "../../deploy/mods";
import { deployProfilesUi } from "../../deploy/profiles";
import { deploySettingsUi } from "../../deploy/settings";
import { createDeploy } from "../../deploy/store";
import { nexusBrowse } from "../../mods/NexusBrowse";
import { BrowsePage } from "../../pages/Browse";
import { ConfigPage } from "../../pages/Config";
import { ModpacksPage } from "../../pages/Modpacks";
import { ModsPage } from "../../pages/Mods";
import { ProfilesPage } from "../../pages/Profiles";
import { SettingsPage } from "../../pages/Settings";
import { summarize, type Summary } from "../../shell/summary";
import type { GameUi, SidebarParts } from "../registry";

const g = createDeploy<DeploySettings, Grounded2Env>("grounded2");
const { useGame, useMods } = g;

const nexus = nexusBrowse({
  game: "grounded2",
  search: g.api.nexusSearch,
  adult: () => false,
  useScan: () => useMods((s) => s.scan),
  install: (modId, fileId) => void useGame.getState().installNexus(modId, fileId),
});

function useSidebar(): SidebarParts {
  const s = useGame();
  const scan = useMods((m) => m.scan);
  const on = scan?.mods.filter((m) => m.enabled).length ?? 0;
  return {
    profileMeta: scan ? `${on} of ${scan.mods.length} mods on` : "",
    launch: { label: "Launch Grounded 2", title: "Put the profile in the game folder and start the game", disabled: !s.env?.exe || !s.profile, run: () => s.launch() },
    launchMore: [{ label: "Launch without mods", icon: <Ban size={15} />, disabled: !s.env?.exe, onClick: () => s.launch(true) }],
    footNote: scan?.loader ? "UE4SS is in the game folder" : "Grounded 2",
  };
}

function useSummary(): Summary | null {
  const scan = useMods((m) => m.scan);
  return useMemo(() => (scan ? summarize(scan.issues, scan.mods.filter((m) => m.latest).length) : null), [scan]);
}

export const grounded2: GameUi = {
  id: "grounded2",
  logo,
  about: "Nexus Mods and archives: .pak mods, UE4SS and its script and Blueprint mods, put into the game folder for the profile in use.",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage, source: "nexus" },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useGame((s) => s.ready), error: useGame((s) => s.loadError) }),
  load: () => useGame.getState().init(),
  loadingText: "Reading your Grounded 2 mods…",
  useSidebar,
  useSummary,
  profiles: deployProfilesUi(g, {
    blurb: "Each profile is a set of the installed mods in its own order. The profile in use is the one in the game folder.",
    namePlaceholder: "e.g. Co-op with friends",
    starts: [{ value: "new", label: "No mods" }],
    copyNote: ", with its mods",
  }),
  mods: deployModsUi(g, { showNexus: nexus.show }),
  modpacks: {
    community: "grounded-2",
    useContent: () => useMods((s) => s.scan),
    changed: (id) => useGame.getState().reloadProfiles(id),
    addSources: async () => false,
    fileNames: { "profile/installers.json": "the choices made in installers" },
  },
  // The game's .ini files are outside every profile, so a modpack carries none of them.
  config: {},
  settings: deploySettingsUi(g, "Grounded 2", "The folder with Grounded2.exe. Leave empty to use the one Steam installed."),
  browse: { useTabs: () => [{ id: "nexus", label: "Nexus Mods", source: "nexus", Panel: nexus.Panel }] },
  Hosts: fomodHost("grounded2", g.api),
  keys: (ev) => {
    if (!useGame.getState().ready) return;
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "f") {
      ev.preventDefault();
      document.getElementById("page-search")?.focus();
    } else if (ev.key === "F5") {
      ev.preventDefault();
      void useMods.getState().rescan();
    }
  },
  handleLinks: (links) => useGame.getState().handleLinks(links),
  reload: async () => {
    if (useGame.getState().ready) await useGame.getState().init();
  },
};
