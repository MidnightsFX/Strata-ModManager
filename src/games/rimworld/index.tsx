import { useMemo, useState } from "react";
import { Boxes, Compass, Layers, Save, Settings2, SlidersHorizontal, Users } from "lucide-react";
import logo from "../../assets/games/rimworld.png";
import type { GameUi, ModpacksUi, SidebarParts } from "../registry";
import { summarize, type Summary } from "../../shell/summary";
import { entryItem, useRimWorld } from "./store";
import { isDirty } from "../../mods/ordered";
import { orderedKeys, OrderedModsPage } from "../../pages/OrderedMods";
import { orderedUi, RulesHost } from "./ordered";
import { SavesView } from "./SavesView";
import { BrowsePage } from "../../pages/Browse";
import { askToLeave, profilesUi } from "./profiles";
import { ProfilesPage } from "../../pages/Profiles";
import { ModpacksPage } from "../../pages/Modpacks";
import { SettingsPage } from "../../pages/Settings";
import { settingsUi } from "./settings";
import { LaunchArgsDialog } from "./LaunchArgsDialog";

function useSidebar(): SidebarParts {
  const s = useRimWorld();
  const [options, setOptions] = useState(false);
  const profile = s.profile;
  return {
    profileMeta: `${s.active.length} active${isDirty(s) ? " · unsaved" : ""}`,
    launch: { label: "Launch RimWorld", title: "Save, write the mod list and start RimWorld", disabled: !s.env?.exe || !profile, run: () => s.launch() },
    launchMore: [{ label: "Launch options", icon: <SlidersHorizontal size={15} />, onClick: () => setOptions(true) }],
    footNote: profile?.isolated ? "Own saves & mod settings" : "Uses the game's saves & settings",
    dialogs: options && profile && <LaunchArgsDialog profileId={profile.id} onClose={() => setOptions(false)} />,
    version: s.env?.version,
  };
}

function useSummary(): Summary | null {
  const ready = useRimWorld((s) => s.ready);
  const issues = useRimWorld((s) => s.issues);
  const updates = useRimWorld((s) => s.workshopUpdates.length);
  return useMemo(() => (ready ? summarize(issues, updates) : null), [ready, issues, updates]);
}

const modpacks: ModpacksUi = {
  community: "rimworld",
  useContent: () => useRimWorld((s) => s.profile?.mods),
  changed: (id) => useRimWorld.getState().reloadProfiles(id),
  addSources: async () => false,
};

export const rimworld: GameUi = {
  id: "rimworld",
  logo,
  about: "Steam Workshop mods in a load order Strata sorts and checks, with your saves' mod lists.",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: OrderedModsPage },
    { id: "saves", label: "Saves", icon: <Save size={16} />, Component: SavesView },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage, source: "workshop" },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useRimWorld((s) => s.ready), error: useRimWorld((s) => s.loadError) }),
  load: () => useRimWorld.getState().init(),
  loadingText: "Reading your mods…",
  useSidebar,
  useSummary,
  profiles: profilesUi,
  ordered: orderedUi,
  workshop: { store: useRimWorld, entryItem, activated: "Auto-sort puts it in place." },
  modpacks,
  settings: settingsUi,
  Hosts: RulesHost,
  keys: (e) => useRimWorld.getState().ready && orderedKeys(e, orderedUi),
  canLeave: askToLeave,
  closeWarning: async () => {
    const s = useRimWorld.getState();
    return s.ready && isDirty(s) ? `${s.profile?.name ?? "This RimWorld profile"} has unsaved changes.` : null;
  },
  reload: async () => {
    if (useRimWorld.getState().ready) await useRimWorld.getState().init();
  },
};
