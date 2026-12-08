import { useMemo } from "react";
import { Ban, Boxes, Compass, FileCog, Layers, Server, Settings2, Users } from "lucide-react";
import logo from "../../assets/games/conan.png";
import { summarize, type Summary } from "../../shell/summary";
import { api } from "../../api";
import { isDirty } from "../../mods/ordered";
import { ConfigPage } from "../../pages/Config";
import { ModpacksPage } from "../../pages/Modpacks";
import { confirmLeave, orderedKeys, OrderedModsPage } from "../../pages/OrderedMods";
import { ProfilesPage } from "../../pages/Profiles";
import { ServerPage } from "../../pages/Server";
import { SettingsPage } from "../../pages/Settings";
import { BrowsePage } from "../../pages/Browse";
import type { GameUi, ModpacksUi, SidebarParts } from "../registry";
import { entryItem } from "./api";
import { orderedUi } from "./ordered";
import { profilesUi } from "./profiles";
import { serverUi } from "./server";
import { settingsUi } from "./settings";
import { useConan } from "./store";

function useSidebar(): SidebarParts {
  const s = useConan();
  const edition = s.env?.edition === "legacy" ? "Legacy" : "Enhanced";
  return {
    profileMeta: `${s.active.length} on${isDirty(s) ? " · unsaved" : ""}`,
    launch: {
      label: "Launch Conan Exiles",
      title: "Save, write the mod list and start the game through Steam",
      disabled: !s.env?.exe || !s.profile,
      run: () => s.launch(),
    },
    launchMore: [{ label: "Launch without mods", icon: <Ban size={15} />, disabled: !s.env?.exe, onClick: () => s.launch(true) }],
    footNote: `Conan Exiles ${edition}`,
    version: s.env?.build ? `${edition}, build ${s.env.build}` : edition,
  };
}

function useSummary(): Summary | null {
  const ready = useConan((s) => s.ready);
  const issues = useConan((s) => s.issues);
  const updates = useConan((s) => s.workshopUpdates.length);
  return useMemo(() => (ready ? summarize(issues, updates) : null), [ready, issues, updates]);
}

const modpacks: ModpacksUi = {
  community: "conan-exiles",
  useContent: () => useConan((s) => s.profile?.mods),
  changed: (id) => useConan.getState().reloadProfiles(id),
  addSources: async () => false,
};

export const conan: GameUi = {
  id: "conan",
  logo,
  about: "Steam Workshop mods in load order, and its dedicated server with its settings.",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: OrderedModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage, source: "workshop" },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Server config", icon: <FileCog size={16} />, Component: ConfigPage },
    { id: "server", label: "Server", icon: <Server size={16} />, Component: ServerPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useConan((s) => s.ready), error: useConan((s) => s.loadError) }),
  load: () => useConan.getState().init(),
  loadingText: "Reading your Conan Exiles mods…",
  useSidebar,
  useSummary,
  profiles: profilesUi,
  ordered: orderedUi,
  workshop: { store: useConan, entryItem, activated: "It loads last; drag it up if another mod should win over it." },
  modpacks,
  config: { packDir: "server/" },
  server: serverUi,
  settings: settingsUi,
  keys: (e) => useConan.getState().ready && orderedKeys(e, orderedUi),
  canLeave: () => confirmLeave(orderedUi, useConan.getState().profile?.name),
  closeWarning: async () => {
    const s = useConan.getState();
    if (s.ready && isDirty(s)) return `${s.profile?.name ?? "This Conan Exiles profile"} has unsaved changes.`;
    try {
      const st = await api.serverStatus("conan");
      return st.running ? "The Conan Exiles server keeps running after the app closes. Stop it on the Server page first to have it save and quit." : null;
    } catch {
      return null;
    }
  },
  reload: async () => {
    if (useConan.getState().ready) await useConan.getState().init();
  },
};
