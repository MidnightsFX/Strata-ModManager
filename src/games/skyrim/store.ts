import { create, type StoreApi, type UseBoundStore } from "zustand";
import { errorText, unlessStale } from "../../api";
import { createDeploy, type Deploy } from "../../deploy/store";
import { isDirty, orderedSlice, type ListEntry, type OrderedList } from "../../mods/ordered";
import { useShell } from "../../shell/store";
import { loot, pluginsApi, type LootInfo, type SkyrimEnv, type SkyrimGame, type SkyrimPlugin, type SkyrimSettings } from "./api";

interface PluginsExtra {
  info: Map<string, SkyrimPlugin>;
  /** The game's plugins.txt, when another tool or the game changed it since Strata wrote it. */
  gameActive: string[] | null;
  /** The profile's when the plugins were last read, sent back with a save. */
  revision: number | undefined;
  /** Reads the profile's plugins again, keeping unsaved changes to the order. */
  refresh: () => Promise<void>;
  save: () => Promise<boolean>;
}

export type PluginsStore = UseBoundStore<StoreApi<OrderedList & PluginsExtra>>;

export interface Skyrim extends Deploy<SkyrimSettings, SkyrimEnv> {
  usePlugins: PluginsStore;
}

const shell = () => useShell.getState();
const entries = (ids: string[]): ListEntry[] => ids.map((id) => ({ id }));

export const PLUGINS = { one: "plugin", many: "plugins" };

interface Loot {
  info: LootInfo | null;
  refresh: () => Promise<void>;
  setup: () => Promise<void>;
  setPath: (path: string | null) => Promise<void>;
}

/** LOOT, which both editions share. */
export const useLoot = create<Loot>((set) => ({
  info: null,
  refresh: async () => {
    const info = await loot.info().catch(() => null);
    if (info) set({ info });
  },
  setup: async () => {
    const info = await shell().run("Downloading LOOT…", () => loot.setup());
    if (!info) return;
    set({ info });
    shell().toast("success", `LOOT ${info.version ?? ""} is set up.`);
  },
  setPath: async (path) => {
    try {
      set({ info: await loot.setPath(path) });
    } catch (e) {
      shell().toast("error", errorText(e));
    }
  },
}));

/** The stores of one edition. */
export function createSkyrim(game: SkyrimGame): Skyrim {
  const sk = pluginsApi(game);
  const d = createDeploy<SkyrimSettings, SkyrimEnv>(game, {
    loaded: async (switched) => {
      if (switched) usePlugins.getState().loadList([]);
      await usePlugins.getState().refresh();
    },
    beforeLaunch: async () => {
      const pl = usePlugins.getState();
      return !isDirty(pl) || pl.save();
    },
  });
  const { useGame, useMods } = d;

  const usePlugins: PluginsStore = create<OrderedList & PluginsExtra>((set, get) => ({
    ...orderedSlice<ListEntry>(game, set, get, undefined, PLUGINS),
    info: new Map(),
    gameActive: null,
    revision: undefined,

    refresh: async () => {
      const p = useGame.getState().profile;
      if (!p) return;
      try {
        const v = await sk.plugins(p.id);
        const s = get();
        s.setMods(v.rows);
        set({ info: new Map(v.info.map((i) => [i.name, i])), gameActive: v.gameActive, revision: v.revision });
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
      const p = useGame.getState().profile;
      if (!p) return false;
      const v = await shell().run("Saving…", () => unlessStale(() => sk.savePlugins(p.id, get().active, get().revision), get().refresh));
      if (!v) return false;
      get().setMods(v.rows);
      set({ info: new Map(v.info.map((i) => [i.name, i])), gameActive: v.gameActive, revision: v.revision });
      get().markSaved(entries(v.active));
      get().recheck();
      shell().toast("success", "Saved the load order.");
      return true;
    },
  }));

  // What the plugins can be follows the mods: turning one on or installing one brings plugins.
  useMods.subscribe((s, prev) => {
    if (s.scan !== prev.scan && s.profile === useGame.getState().profile?.id) void usePlugins.getState().refresh();
  });

  return { ...d, usePlugins };
}
