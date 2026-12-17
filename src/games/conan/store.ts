import { create } from "zustand";
import { api, errorText, unlessStale, withListedName, type ProfileSummary } from "../../api";
import { useShell } from "../../shell/store";
import { isDirty, orderedSlice } from "../../mods/ordered";
import { workshopSlice, type WorkshopList } from "../../mods/workshop";
import { conan, entryItem, type ConanEnv, type ConanSettings, type Entry, type Profile } from "./api";

interface State {
  ready: boolean;
  loadError: string | null;
  env: ConanEnv | null;
  settings: ConanSettings | null;
  profiles: ProfileSummary[];
  profile: Profile | null;
  gameList: string[] | null;
  /** Why Steam could not be asked which mods require others. */
  requiredError: string | null;
}

interface Actions {
  init: () => Promise<void>;
  save: () => Promise<boolean>;
  switchProfile: (id: string) => Promise<void>;
  loadProfile: (p: Profile, profiles?: ProfileSummary[]) => void;
  launch: (vanilla?: boolean) => Promise<void>;
  rescan: (quiet?: boolean) => Promise<void>;
  /** Asks Steam which mods the installed ones require; all of them again with `refresh`. */
  required: (refresh?: boolean) => Promise<void>;
  setSettings: (s: ConanSettings) => Promise<boolean>;
  /** Sets the mods to always load first or last, or with `null` takes their rule away. */
  pin: (ids: string[], place: "first" | "last" | null) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  /** After a modpack changed a profile: reloads the list, and the profile if it is in use. */
  reloadProfiles: (changed: string) => Promise<void>;
  refreshGameList: () => Promise<void>;
}

export type ConanStore = State & Actions & WorkshopList<Entry>;

const shell = () => useShell.getState();

let loading: Promise<void> | null = null;

export const useConan = create<ConanStore>((set, get) => ({
  ...orderedSlice<Entry>("conan", set, get),
  ...workshopSlice<Entry>("conan", set, get, entryItem, conan.steamcmdDownload),
  ready: false,
  loadError: null,
  env: null,
  settings: null,
  profiles: [],
  profile: null,
  gameList: null,
  requiredError: null,

  init: async () => {
    // React runs mount effects twice in development; one load at a time.
    if (loading) return loading;
    loading = (async () => {
      try {
        const d = await conan.init();
        get().setMods(d.mods);
        set({ ready: true, loadError: null, env: d.env, settings: d.settings, steamcmd: d.steamcmd, profiles: d.profiles, profile: d.profile, gameList: d.gameList });
        get().loadList(d.profile.mods);
        void get().required();
        void get().checkWorkshop();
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

  required: async (refresh = false) => {
    try {
      const r = await conan.required(refresh);
      get().setMods(r.mods);
      set({ requiredError: r.failed.length ? `Steam did not say what ${r.failed.length} mod${r.failed.length > 1 ? "s" : ""} require.` : null });
      get().recheck();
      if (refresh) shell().toast(r.failed.length ? "error" : "success", r.failed.length ? get().requiredError! : "Checked what every mod requires.");
    } catch (e) {
      set({ requiredError: errorText(e) });
    }
  },

  save: async () => {
    const { profile, active, entryInfo, byId } = get();
    if (!profile) return false;
    const mods = active.map((id) => ({ id, name: byId.get(id)?.name ?? entryInfo.get(id)?.name ?? null }));
    const r = await shell().run("Saving…", () => unlessStale(() => conan.saveProfile(profile.id, mods, profile.revision), get().init));
    if (!r) return false;
    set({ profile: r.profile, profiles: r.profiles });
    get().markSaved(r.profile.mods);
    shell().toast("success", r.appliedTo ? "Saved and written to the game's mod list." : "Saved.");
    if (r.appliedTo) await get().refreshGameList();
    return true;
  },

  loadProfile: (p, profiles) => {
    set({ profile: p, profiles: profiles ?? get().profiles });
    get().loadList(p.mods);
  },

  switchProfile: async (id) => {
    const r = await shell().run("Switching profile…", async () => {
      await api.switchProfile("conan", id);
      return conan.getProfile(id);
    });
    if (!r) return;
    get().loadProfile(r);
    const s = get().settings;
    if (s) set({ settings: { ...s, activeProfile: id } });
    await get().refreshGameList();
    shell().toast("success", `Switched to ${r.name}.`);
  },

  launch: async (vanilla = false) => {
    const profile = get().profile;
    if (!profile) return;
    if (!vanilla && isDirty(get()) && !(await get().save())) return;
    const ok = await shell().run("Asking Steam to start Conan Exiles…", () => api.launch("conan", profile.id, { vanilla }));
    if (ok === undefined) return;
    shell().toast("success", vanilla ? "Conan Exiles is starting without mods." : `Conan Exiles is starting with ${profile.name}.`);
    await get().refreshGameList();
  },

  rescan: async (quiet) => {
    const mods = await shell().run("Scanning mods…", () => conan.rescan());
    if (!mods) return;
    get().setMods(mods);
    get().recheck();
    void get().checkWorkshop(!quiet);
    if (!quiet) shell().toast("info", `Found ${mods.length} mods.`);
  },

  setSettings: async (s) => {
    const env = await shell().run("Saving settings…", () => conan.saveSettings(s));
    if (!env) return false;
    set({ settings: s, env });
    get().recheck();
    return true;
  },

  pin: async (ids, place) => {
    const s = get().settings;
    if (!s) return;
    const others = (keys: string[]) => keys.filter((k) => !ids.includes(k));
    const loadFirst = [...others(s.loadFirst), ...(place === "first" ? ids : [])];
    const loadLast = [...others(s.loadLast), ...(place === "last" ? ids : [])];
    await get().setSettings({ ...s, loadFirst, loadLast });
  },

  setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),

  reloadProfiles: async (changed) => {
    try {
      const profiles = await api.profiles("conan");
      if (get().profile?.id !== changed) return get().setProfiles(profiles);
      const [fresh, mods] = await Promise.all([conan.getProfile(changed), conan.rescan()]);
      get().setMods(mods);
      set({ profile: fresh, profiles });
      await get().takeList(fresh.name, fresh.mods);
      await get().refreshGameList();
    } catch (e) {
      shell().toast("error", errorText(e));
    }
  },

  refreshGameList: async () => {
    try {
      set({ gameList: await conan.readGameList() });
    } catch {
      /* the game has no list until a mod is turned on */
    }
  },
}));
