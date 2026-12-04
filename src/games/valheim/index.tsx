import { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Boxes, Compass, FileCog, Layers, Server, Settings2, Users } from "lucide-react";
import type { GameUi, ModpacksUi, SidebarParts } from "../registry";
import { api } from "../../api";
import { useShell } from "../../shell/store";
import { useValheim, useValheimMods } from "./store";
import { ModsPage } from "../../pages/Mods";
import { modsUi } from "./mods";
import { BrowsePage } from "../../pages/Browse";
import { browseUi } from "./browse";
import { ProfilesPage } from "../../pages/Profiles";
import { profilesUi } from "./profiles";
import { SettingsPage } from "../../pages/Settings";
import { settingsUi } from "./settings";
import { LaunchDialog } from "./LaunchDialog";
import { ConfigPage } from "../../pages/Config";
import { ServerPage } from "../../pages/Server";
import { serverUi } from "./server";
import { ModpacksPage } from "../../pages/Modpacks";
import { ModpackWatch, PackReviewHost } from "../../modpacks/PackUpdate";
import { AuthorHost } from "../../modpacks/PublishDialogs";
import { sourceId } from "./api";

function useSidebar(): SidebarParts {
  const v = useValheim();
  const scan = useValheimMods((s) => s.scan);
  const view = useShell((s) => s.view);
  const [options, setOptions] = useState(false);
  const errors = useMemo(() => scan?.issues.filter((i) => i.severity === "error").length ?? 0, [scan]);
  const updates = useMemo(() => scan?.issues.filter((i) => i.kind === "updateAvailable").length ?? 0, [scan]);
  const p = v.profile;
  const enabled = scan?.mods.filter((m) => m.enabled).length ?? 0;
  return {
    profileMeta: scan ? `${enabled} of ${scan.mods.length} on` : "",
    badges: {
      mods: errors ? <span className="nav-badge">{errors}</span> : updates ? <span className="nav-badge info">{updates}</span> : null,
    },
    launch: { label: "Launch Valheim", title: "Start Valheim with this profile's mods", disabled: !v.env?.exe || !p, run: () => v.launch() },
    launchMore: [
      { label: "Launch options…", onClick: () => setOptions(true) },
      { label: "Launch vanilla (no mods)", disabled: !v.env?.exe, onClick: () => v.launch(true) },
    ],
    footNote: view === "server" ? "The server uses this profile too" : scan?.loader?.present ? `BepInEx ${scan.loader.version ?? ""}` : "BepInEx not installed",
    dialogs: options && p && <LaunchDialog profileId={p.id} onClose={() => setOptions(false)} />,
  };
}

function Hosts() {
  const name = useValheim((s) => s.profile?.name);
  const scan = useValheimMods((s) => s.scan);

  // A build or another tool may have changed the profile while the app was in the background.
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) useValheim.getState().syncLinked(true);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const t = e.payload.type;
      setDragging(t === "enter" || t === "over");
      if (t === "drop" && e.payload.paths.length) useValheim.getState().installFiles(e.payload.paths);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  return (
    <>
      <ModpackWatch content={scan} />
      <PackReviewHost />
      <AuthorHost />
      {dragging && <div className="drop-overlay">Drop mod archives or folders to install them into {name}</div>}
    </>
  );
}

function keys(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (e.key === "F5") {
    e.preventDefault();
    useValheimMods.getState().rescan();
  } else if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    document.getElementById("page-search")?.focus();
  }
}

const modpacks: ModpacksUi = {
  community: "valheim",
  changed: (id) => useValheim.getState().reloadProfiles(id),
  addSources: async (sources) => {
    const v = useValheim.getState();
    const s = v.settings;
    if (!s) return false;
    const taken = [...v.sources.map((x) => x.id), ...s.sources.map((x) => x.id)];
    const added = sources.map((x) => {
      const id = sourceId(x.name, taken);
      taken.push(id);
      return { id, name: x.name, listingUrl: x.listing_url, apiBase: x.api_base };
    });
    return v.saveSettings({ ...s, sources: [...s.sources, ...added] });
  },
};

export const valheim: GameUi = {
  id: "valheim",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
    { id: "server", label: "Server", icon: <Server size={16} />, Component: ServerPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useValheim((s) => s.ready), error: useValheim((s) => s.loadError) }),
  load: () => useValheim.getState().init(),
  loadingText: "Reading your Valheim profiles…",
  useSidebar,
  profiles: profilesUi,
  mods: modsUi,
  modpacks,
  config: { packDir: "BepInEx/config/" },
  server: serverUi,
  settings: settingsUi,
  browse: browseUi,
  Hosts,
  keys,
  closeWarning: async () => {
    try {
      const s = await api.serverStatus("valheim");
      return s.running ? "The Valheim server keeps running after the app closes. Stop it on the Server page first to have it save and quit." : null;
    } catch {
      return null;
    }
  },
  takeLinks: () => useValheim.getState().handleLinks(),
  reload: async () => {
    if (useValheim.getState().ready) await useValheim.getState().init();
  },
};
