import { useMemo, useState } from "react";
import { Globe, Layers, Save, Settings2, SlidersHorizontal, Users } from "lucide-react";
import type { GameUi, SidebarParts } from "../registry";
import { useShell } from "../../shell/store";
import { useRimWorld } from "./store";
import { isDirty } from "../../mods/ordered";
import { OrderedModsPage } from "../../pages/OrderedMods";
import { orderedUi, RulesHost } from "./ordered";
import { SavesView } from "./SavesView";
import { WorkshopView } from "./WorkshopView";
import { askToLeave, profilesUi } from "./profiles";
import { ProfilesPage } from "../../pages/Profiles";
import { SettingsPage } from "../../pages/Settings";
import { settingsUi } from "./settings";
import { LaunchArgsDialog } from "./LaunchArgsDialog";

function useSidebar(): SidebarParts {
  const s = useRimWorld();
  const [options, setOptions] = useState(false);
  const errors = useMemo(() => s.issues.filter((i) => i.severity === "error").length, [s.issues]);
  const warnings = useMemo(() => s.issues.filter((i) => i.severity === "warning").length, [s.issues]);
  const profile = s.profile;
  return {
    profileMeta: `${s.active.length} active${isDirty(s) ? " · unsaved" : ""}`,
    badges: {
      mods: errors ? <span className="nav-badge">{errors}</span> : warnings ? <span className="nav-badge warn">{warnings}</span> : null,
    },
    launch: { label: "Launch RimWorld", title: "Save, write the mod list and start RimWorld", disabled: !s.env?.exe || !profile, run: () => s.launch() },
    launchMore: [{ label: "Launch options", icon: <SlidersHorizontal size={15} />, onClick: () => setOptions(true) }],
    footNote: profile?.isolated ? "Own saves & mod settings" : "Uses the game's saves & settings",
    dialogs: options && profile && <LaunchArgsDialog profileId={profile.id} onClose={() => setOptions(false)} />,
    version: s.env?.version,
  };
}

function keys(e: KeyboardEvent) {
  const s = useRimWorld.getState();
  if (!s.ready) return;
  const inField = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (isDirty(s)) s.save();
  } else if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    useShell.getState().setView("mods");
    setTimeout(() => document.getElementById("page-search")?.focus(), 0);
  } else if (e.key === "F5") {
    e.preventDefault();
    s.rescan();
  } else if (!inField && mod && e.key.toLowerCase() === "z") {
    e.preventDefault();
    if (e.shiftKey) s.redo();
    else s.undo();
  } else if (!inField && mod && e.key.toLowerCase() === "y") {
    e.preventDefault();
    s.redo();
  }
}

export const rimworld: GameUi = {
  id: "rimworld",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: OrderedModsPage },
    { id: "saves", label: "Saves", icon: <Save size={16} />, Component: SavesView },
    { id: "workshop", label: "Workshop", icon: <Globe size={16} />, Component: WorkshopView, source: "workshop" },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useRimWorld((s) => s.ready), error: useRimWorld((s) => s.loadError) }),
  load: () => useRimWorld.getState().init(),
  loadingText: "Reading your mods…",
  useSidebar,
  profiles: profilesUi,
  ordered: orderedUi,
  settings: settingsUi,
  Hosts: RulesHost,
  keys,
  canLeave: askToLeave,
  closeWarning: async () => {
    const s = useRimWorld.getState();
    return s.ready && isDirty(s) ? `${s.profile?.name ?? "This RimWorld profile"} has unsaved changes.` : null;
  },
};
