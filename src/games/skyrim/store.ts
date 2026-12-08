import { create, type StoreApi, type UseBoundStore } from "zustand";
import { api, errorText, withListedName, type ProfileSummary, type Scan } from "../../api";
import { confirmAction } from "../../components/ui";
import { createModsStore, type ModsStore } from "../../mods/store";
import { installedNexus } from "../../mods/NexusBrowse";
import { isDirty, orderedSlice, type ListEntry, type OrderedList } from "../../mods/ordered";
import { useShell } from "../../shell/store";
import { loot, skyrimApi, type LootInfo, type SkyrimApi, type SkyrimEnv, type SkyrimGame, type SkyrimPlugin, type SkyrimSettings } from "./api";

interface Current {
  id: string;
  name: string;
}

interface State {
  ready: boolean;
  loadError: string | null;
  env: SkyrimEnv | null;
  settings: SkyrimSettings | null;
  loot: LootInfo | null;
  profiles: ProfileSummary[];
  profile: Current | null;
}

interface Actions {
  init: () => Promise<void>;
  switchProfile: (id: string) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  launch: (vanilla?: boolean) => Promise<void>;
  setSettings: (s: SkyrimSettings) => Promise<boolean>;
  /** Asks Nexus Mods for newer files of the profile's mods. */
  checkUpdates: (quiet?: boolean) => Promise<void>;
  installFiles: (paths: string[]) => Promise<void>;
  reinstall: (key: string) => Promise<void>;
  /** Puts the profile's mods in the order of `keys`; the last wins where they share files. */
  orderMods: (keys: string[]) => Promise<void>;
  deploy: () => Promise<void>;
  purge: () => Promise<void>;
  /** Installs a Nexus file; without Premium, sends the user to the file's page for an nxm:// link. */
  installNexus: (modId: number, fileId: number, link?: string) => Promise<boolean>;
  handleLinks: (links: string[]) => Promise<void>;
  setupLoot: () => Promise<void>;
  setLootPath: (path: string | null) => Promise<void>;
}

export type SkyrimStore = UseBoundStore<StoreApi<State & Actions>>;

interface PluginsExtra {
  info: Map<string, SkyrimPlugin>;
  /** The game's plugins.txt, when another tool or the game changed it since Strata wrote it. */
  gameActive: string[] | null;
  /** Reads the profile's plugins again, keeping unsaved changes to the order. */
  refresh: () => Promise<void>;
  save: () => Promise<boolean>;
}

export type PluginsStore = UseBoundStore<StoreApi<OrderedList & PluginsExtra>>;

export interface Skyrim {
  game: SkyrimGame;
  api: SkyrimApi;
  useSkyrim: SkyrimStore;
  useMods: ModsStore;
  usePlugins: PluginsStore;
}

const shell = () => useShell.getState();
const entries = (ids: string[]): ListEntry[] => ids.map((id) => ({ id }));

/** The stores of one edition. */
export const PLUGINS = { one: "plugin", many: "plugins" };

export function createSkyrim(game: SkyrimGame): Skyrim {
  const sk = skyrimApi(game);
  const useMods = createModsStore(game);
  const mods = () => useMods.getState();
  const gameName = () => shell().games.find((g) => g.id === game)?.name ?? "Skyrim";
  let loading: Promise<void> | null = null;

  const usePlugins: PluginsStore = create<OrderedList & PluginsExtra>((set, get) => ({
    ...orderedSlice<ListEntry>(game, set, get, undefined, PLUGINS),
    info: new Map(),
    gameActive: null,

    refresh: async () => {
      const p = useSkyrim.getState().profile;
      if (!p) return;
      try {
        const v = await sk.plugins(p.id);
        const s = get();
        s.setMods(v.rows);
        set({ info: new Map(v.info.map((i) => [i.name, i])), gameActive: v.gameActive });
        if (!isDirty(s) || !s.saved.length) return s.loadList(entries(v.active));
        // Unsaved changes stay; plugins that are gone leave them, and ones a new mod brought join.
        const have = new Set(v.rows.map((r) => r.key));
        const before = new Set(s.saved);
        const kept = s.active.filter((id) => have.has(id));
        const added = v.active.filter((id) => !before.has(id) && !kept.includes(id));
        set({ saved: v.active, active: [...kept, ...added] });
        get().recheck();
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },

    save: async () => {
      const p = useSkyrim.getState().profile;
      if (!p) return false;
      const v = await shell().run("Saving…", () => sk.savePlugins(p.id, get().active));
      if (!v) return false;
      get().setMods(v.rows);
      set({ info: new Map(v.info.map((i) => [i.name, i])), gameActive: v.gameActive });
      get().markSaved(entries(v.active));
      get().recheck();
      shell().toast("success", "Saved the load order.");
      return true;
    },
  }));

  // What the plugins can be follows the mods: turning one on or installing one brings plugins.
  useMods.subscribe((s, prev) => {
    if (s.scan !== prev.scan && s.profile === useSkyrim.getState().profile?.id) void usePlugins.getState().refresh();
  });

  const open = async (id: string, profiles: ProfileSummary[]): Promise<Current> => {
    const scan = await api.modsScan(game, id);
    mods().show(id, scan);
    return { id, name: profiles.find((p) => p.id === id)?.name ?? id };
  };

  /** Runs an install that may stop to ask the mod's installer questions, and shows its scan. */
  const installing = async (label: string, f: (profile: string) => Promise<{ scan: Scan; errors: string[] }>): Promise<boolean> => {
    const p = useSkyrim.getState().profile;
    if (!p) return false;
    const r = await shell().run(label, () => f(p.id));
    if (!r) return false;
    mods().applyResult(r);
    return true;
  };

  const useSkyrim: SkyrimStore = create<State & Actions>((set, get) => ({
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    loot: null,
    profiles: [],
    profile: null,

    init: async () => {
      // React runs mount effects twice in development; one load at a time.
      if (loading) return loading;
      loading = (async () => {
        try {
          const d = await sk.init();
          set({ env: d.env, settings: d.settings, loot: d.loot, profiles: d.profiles });
          const profile = await open(d.active, d.profiles);
          set({ ready: true, loadError: null, profile });
          await usePlugins.getState().refresh();
          void get().checkUpdates(true);
        } catch (e) {
          set({ loadError: errorText(e) });
        }
      })();
      try {
        await loading;
      } finally {
        loading = null;
      }
    },

    switchProfile: async (id) => {
      const profile = await shell().run("Switching profile…", async () => {
        await api.switchProfile(game, id);
        return open(id, get().profiles);
      });
      if (!profile) return;
      const s = get().settings;
      set({ profile, settings: s && { ...s, activeProfile: id } });
      usePlugins.getState().loadList([]);
      await usePlugins.getState().refresh();
      shell().toast("success", `Switched to ${profile.name}. Its mods are in the game folder.`);
      void get().checkUpdates(true);
    },

    setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),

    launch: async (vanilla = false) => {
      const p = get().profile;
      if (!p) return;
      const pl = usePlugins.getState();
      if (!vanilla && isDirty(pl) && !(await pl.save())) return;
      const r = await shell().run(`Starting ${gameName()}…`, () => api.launch(game, p.id, { vanilla }));
      if (r === undefined) return;
      for (const w of r.warnings) shell().toast("error", w);
      shell().toast("success", vanilla ? `${gameName()} is starting without mods.` : `${gameName()} is starting with ${p.name}.`);
      await mods().rescan(true);
    },

    setSettings: async (s) => {
      const env = await shell().run("Saving settings…", () => sk.saveSettings(s));
      if (!env) return false;
      set({ settings: s, env });
      await mods().rescan(true);
      return true;
    },

    checkUpdates: async (quiet) => {
      const p = get().profile;
      if (!p || !mods().scan?.mods.some((m) => m.fetch?.source === "nexus")) return;
      try {
        const scan = quiet ? await sk.checkUpdates(p.id) : await shell().run("Checking Nexus Mods for updates…", () => sk.checkUpdates(p.id));
        if (!scan || get().profile?.id !== p.id) return;
        mods().setScan(scan);
        const n = scan.mods.filter((m) => m.latest).length;
        if (!quiet) shell().toast(n ? "info" : "success", n ? `${n} mod${n === 1 ? " has" : "s have"} a newer file.` : "Your mods are up to date.");
      } catch (e) {
        if (!quiet) shell().toast("error", errorText(e));
      }
    },

    installFiles: async (paths) => {
      for (const path of paths) {
        const name = path.split(/[\\/]/).pop() ?? path;
        if (await installing(`Installing ${name}…`, (p) => sk.installFile(p, path))) shell().toast("success", `Installed ${name}.`);
      }
    },

    reinstall: async (key) => {
      const name = mods().scan?.mods.find((m) => m.key === key)?.name ?? key;
      if (await installing(`Reinstalling ${name}…`, (p) => sk.reinstall(p, key))) shell().toast("success", `Reinstalled ${name}.`);
    },

    orderMods: async (keys) => {
      const p = get().profile;
      if (!p) return;
      const scan = await shell().run("Moving…", () => sk.orderMods(p.id, keys));
      if (scan) mods().setScan(scan);
    },

    deploy: async () => {
      const r = await shell().run("Putting the mods in the game folder…", () => sk.deploy());
      if (!r) return;
      await mods().rescan(true);
      shell().toast(r.blocked.length ? "error" : "success", r.blocked.length ? `${r.blocked.length} file${r.blocked.length === 1 ? "" : "s"} could not go in. See the Mods page.` : `The game folder is up to date (${r.placed} placed, ${r.removed} taken out).`);
    },

    purge: async () => {
      const ok = await confirmAction(
        "Take the mods out of the game folder?",
        `Every file Strata put in ${gameName()}'s folder is removed, and the game's own files they replaced come back. Any change to the mods, or the next launch, puts them back.`,
        "Take out",
      );
      if (!ok) return;
      const r = await shell().run("Taking the mods out…", () => sk.purge());
      if (!r) return;
      await mods().rescan(true);
      shell().toast("success", `Took ${r.removed} file${r.removed === 1 ? "" : "s"} out of the game folder.`);
    },

    installNexus: async (modId, fileId, link) => {
      const p = get().profile;
      if (!p) return false;
      const job = shell().startJob("Downloading from Nexus Mods…");
      try {
        const r = await sk.nexusInstall(p.id, modId, fileId, link ?? null);
        mods().applyResult(r);
        const m = installedNexus(r.scan, modId);
        shell().toast("success", `Installed ${m?.name ?? "the mod"} ${m?.version ?? ""} from Nexus Mods.`);
        return true;
      } catch (e) {
        const msg = errorText(e);
        if (!link && msg.includes("Premium")) {
          shell().toast("info", "Nexus Mods only lets Premium members download directly. On the page that opens, click Mod Manager Download and it comes back here.");
          await sk.nexusOpenDownload(modId, fileId).catch(() => {});
        } else {
          shell().toast("error", msg);
        }
        return false;
      } finally {
        job.end();
      }
    },

    handleLinks: async (links) => {
      for (const link of links) {
        const p = get().profile;
        if (!p) return;
        const info = await shell().run("Reading the Nexus link…", () => sk.nexusLinkInfo(link));
        if (!info) continue;
        const ok = await confirmAction(`Install ${info.modName}?`, `${info.fileName}${info.version ? ` ${info.version}` : ""} from Nexus Mods, into ${p.name}.`, "Install");
        if (ok) await get().installNexus(info.modId, info.fileId, link);
      }
    },

    setupLoot: async () => {
      const info = await shell().run("Downloading LOOT…", () => loot.setup());
      if (!info) return;
      set({ loot: info });
      shell().toast("success", `LOOT ${info.version ?? ""} is set up.`);
    },

    setLootPath: async (path) => {
      try {
        set({ loot: await loot.setPath(path) });
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },
  }));

  return { game, api: sk, useSkyrim, useMods, usePlugins };
}
