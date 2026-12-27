import { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Boxes, Compass, FileCog, Layers, Server, Settings2, Users } from "lucide-react";
import type { GameUi, ModpacksUi, Page, ServerUi, SidebarParts } from "../games/registry";
import { api } from "../api";
import { summarize, type Summary } from "../shell/summary";
import { BrowsePage } from "../pages/Browse";
import { ConfigPage } from "../pages/Config";
import { ModpacksPage } from "../pages/Modpacks";
import { ModsPage } from "../pages/Mods";
import { ProfilesPage } from "../pages/Profiles";
import { ServerPage } from "../pages/Server";
import { SettingsPage } from "../pages/Settings";
import { sourceId } from "./api";
import { bepBrowseUi } from "./browse";
import { LaunchDialog } from "./LaunchDialog";
import { bepModsUi } from "./mods";
import { bepProfilesUi } from "./profiles";
import { bepSettingsUi } from "./settings";
import type { Bep } from "./store";

export interface BepParts {
  logo: string;
  about: string;
  /** Suggests a name for a new profile. */
  namePlaceholder: string;
  /** Its dedicated server, if it has one, and where that comes from, under its folder in Settings. */
  server?: ServerUi;
  serverHelp?: string;
  /** Its Thunderstore community has a Modpacks category. */
  modpackPackages?: boolean;
}

/** The pages of a BepInEx game. */
export function bepinexUi(b: Bep, parts: BepParts): GameUi {
  const { game, name, useGame, useMods } = b;
  const { server } = parts;

  function useSidebar(): SidebarParts {
    const v = useGame();
    const scan = useMods((s) => s.scan);
    const [options, setOptions] = useState(false);
    const p = v.profile;
    const enabled = scan?.mods.filter((m) => m.enabled).length ?? 0;
    return {
      profileMeta: scan ? `${enabled} of ${scan.mods.length} on` : "",
      launch: { label: `Launch ${name}`, title: `Start ${name} with this profile's mods`, disabled: !v.env?.exe || !p, run: () => v.launch() },
      launchMore: [
        { label: "Launch options…", onClick: () => setOptions(true) },
        { label: "Launch vanilla (no mods)", disabled: !v.env?.exe, onClick: () => v.launch(true) },
      ],
      footNote: scan?.loader?.present ? `${b.loader.name} ${scan.loader.version ?? ""}` : `${b.loader.name} not installed`,
      dialogs: options && p && <LaunchDialog b={b} profileId={p.id} onClose={() => setOptions(false)} />,
    };
  }

  function useSummary(): Summary | null {
    const scan = useMods((s) => s.scan);
    return useMemo(() => (scan ? summarize(scan.issues, scan.issues.filter((i) => i.kind === "updateAvailable").length) : null), [scan]);
  }

  function Hosts() {
    const profileName = useGame((s) => s.profile?.name);

    // A build or another tool may have changed the profile while the app was in the background.
    useEffect(() => {
      const un = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (focused) useGame.getState().syncLinked(true);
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
        if (t === "drop" && e.payload.paths.length) useGame.getState().installFiles(e.payload.paths);
      });
      return () => {
        un.then((f) => f());
      };
    }, []);

    return <>{dragging && <div className="drop-overlay">Drop mod archives or folders to install them into {profileName}</div>}</>;
  }

  function keys(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === "F5") {
      e.preventDefault();
      useMods.getState().rescan();
    } else if (mod && e.key.toLowerCase() === "f") {
      e.preventDefault();
      document.getElementById("page-search")?.focus();
    }
  }

  const modpacks: ModpacksUi = {
    community: b.community,
    useContent: () => useMods((s) => s.scan),
    elsewhere: parts.modpackPackages ? "Thunderstore modpacks can be followed from Browse, in the Modpacks category." : undefined,
    changed: (id) => useGame.getState().reloadProfiles(id),
    addSources: async (sources) => {
      const v = useGame.getState();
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

  const pages: Page[] = [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
    ...(server ? [{ id: "server", label: "Server", icon: <Server size={16} />, Component: ServerPage }] : []),
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ];

  return {
    id: game,
    logo: parts.logo,
    about: parts.about,
    pages,
    useLoaded: () => ({ ready: useGame((s) => s.ready), error: useGame((s) => s.loadError) }),
    load: () => useGame.getState().init(),
    loadingText: `Reading your ${name} profiles…`,
    useSidebar,
    useSummary,
    profiles: bepProfilesUi(b, parts.namePlaceholder),
    mods: bepModsUi(b),
    modpacks,
    config: { packDir: b.loader.configDir },
    server,
    settings: bepSettingsUi(b, parts.serverHelp),
    browse: bepBrowseUi(b),
    Hosts,
    keys,
    closeWarning: async () => {
      if (!server) return null;
      try {
        const s = await api.serverStatus(game);
        return s.running ? `The ${server.name} keeps running after the app closes. Stop it on the Server page first to have it save and quit.` : null;
      } catch {
        return null;
      }
    },
    handleLinks: (links) => useGame.getState().handleLinks(links),
    reload: async () => {
      if (useGame.getState().ready) await useGame.getState().init();
    },
  };
}
