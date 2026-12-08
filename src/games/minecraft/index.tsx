import { useMemo } from "react";
import { Blocks, Boxes, Compass, FileCog, Layers, Settings2, Users } from "lucide-react";
import logo from "../../assets/games/minecraft.png";
import { summarize, type Summary } from "../../shell/summary";
import type { ModRef } from "../../api";
import { BrowsePage } from "../../pages/Browse";
import { ConfigPage } from "../../pages/Config";
import { ModpacksPage } from "../../pages/Modpacks";
import { ModsPage } from "../../pages/Mods";
import { ProfilesPage } from "../../pages/Profiles";
import type { Compat } from "../../pages/RemoteBrowse";
import { SettingsPage } from "../../pages/Settings";
import type { BrowseUi, GameUi, ModpacksUi, SidebarParts } from "../registry";
import { loaderName, mc, setupText } from "./api";
import { modsUi } from "./mods";
import { profilesUi } from "./profiles";
import { settingsUi } from "./settings";
import { SetupDialog } from "./setup";
import { useMinecraft, useMinecraftMods } from "./store";

function useSidebar(): SidebarParts {
  const s = useMinecraft();
  const scan = useMinecraftMods((m) => m.scan);
  const enabled = scan?.mods.filter((m) => m.enabled).length ?? 0;
  const p = s.profile;
  return {
    profileMeta: scan ? `${enabled} of ${scan.mods.length} on` : "",
    launch: {
      label: "Launch Minecraft",
      title: "Add this profile to the Minecraft Launcher and open it there",
      disabled: !s.env?.launcher || !s.env.minecraftDir || !p?.setup.version,
      run: () => s.launch(),
    },
    launchMore: [{ label: "Version and loader…", icon: <Blocks size={15} />, disabled: !p, onClick: () => p && s.edit(p.id) }],
    footNote: setupText(p?.setup),
  };
}

function useSummary(): Summary | null {
  const scan = useMinecraftMods((m) => m.scan);
  return useMemo(() => (scan ? summarize(scan.issues, scan.mods.filter((m) => m.latest).length) : null), [scan]);
}

function useCompat(): Compat | null {
  const setup = useMinecraft((s) => s.profile?.setup);
  return useMemo(() => {
    if (!setup?.version) return null;
    const { version, loader } = setup;
    const modrinth = loader === "vanilla" ? [] : loader === "quilt" ? ["quilt", "fabric"] : [loader];
    const curseforge = { forge: 1, fabric: 4, quilt: 5, neoforge: 6, vanilla: null }[loader];
    return {
      label: loader === "vanilla" ? version : `${version} with ${loaderName(loader)}`,
      start: { modrinth: "mod", curseforge: "6" },
      modrinth: (type) => ({ gameVersion: version, loaders: type === "mod" ? modrinth : [] }),
      curseforge: (classId) => ({ gameVersion: version, modLoader: classId === 6 ? curseforge : null }),
    };
  }, [setup?.version, setup?.loader]);
}

const browse: BrowseUi = {
  useTabs: () => [],
  useCompat,
  curseforgeKinds: ["6", "12", "6552"],
  versions: (f) => mc.versionsFor(useMinecraft.getState().profile?.id ?? "", f.source, f.id),
  install: async (file: ModRef, name: string) => {
    await useMinecraftMods.getState().install([{ source: file.source, fullName: file.id, version: file.version ?? null }], `Install ${name}`);
  },
};

const modpacks: ModpacksUi = {
  community: "minecraft",
  useContent: () => useMinecraftMods((s) => s.scan),
  changed: (id) => useMinecraft.getState().reloadProfiles(id),
  addSources: async () => false,
};

function Hosts() {
  return <SetupDialog />;
}

function keys(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (e.key === "F5") {
    e.preventDefault();
    useMinecraftMods.getState().rescan();
  } else if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    document.getElementById("page-search")?.focus();
  }
}

export const minecraft: GameUi = {
  id: "minecraft",
  logo,
  about: "Fabric, Quilt, NeoForge and Forge mods from Modrinth and CurseForge, played from the Minecraft Launcher.",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useMinecraft((s) => s.ready), error: useMinecraft((s) => s.loadError) }),
  load: () => useMinecraft.getState().init(),
  loadingText: "Reading your Minecraft profiles…",
  useSidebar,
  useSummary,
  profiles: profilesUi,
  mods: modsUi,
  modpacks,
  config: { packDir: "config/" },
  settings: settingsUi,
  browse,
  Hosts,
  keys,
  reload: async () => {
    if (useMinecraft.getState().ready) await useMinecraft.getState().init();
  },
};
