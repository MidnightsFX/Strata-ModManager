import { create } from "zustand";
import { api, errorText, type ProfileSummary } from "../../api";
import { useShell } from "../../shell/store";
import { createModsStore } from "../../mods/store";
import { mc, type MinecraftEnv, type MinecraftSettings, type MinecraftSetup } from "./api";

export const useMinecraftMods = createModsStore("minecraft");
const mods = () => useMinecraftMods.getState();
const shell = () => useShell.getState();

interface Current {
  id: string;
  name: string;
  setup: MinecraftSetup;
}

interface State {
  ready: boolean;
  loadError: string | null;
  env: MinecraftEnv | null;
  settings: MinecraftSettings | null;
  profiles: ProfileSummary[];
  profile: Current | null;
  /** The profile shown in the "Version and loader" dialog. */
  editing: string | null;
}

interface Actions {
  init: () => Promise<void>;
  switchProfile: (id: string) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  /** After something else changed a profile: reloads the list, and the profile if it is in use. */
  reloadProfiles: (changed: string) => Promise<void>;
  launch: () => Promise<void>;
  setSettings: (s: MinecraftSettings) => Promise<boolean>;
  setSetup: (id: string, setup: MinecraftSetup) => Promise<boolean>;
  /** Asks the sources for newer versions of the profile's mods and packs. */
  checkUpdates: (quiet?: boolean) => Promise<void>;
  edit: (id: string | null) => void;
}

let loading: Promise<void> | null = null;

async function open(id: string, profiles: ProfileSummary[]): Promise<Current> {
  const [setup, scan] = await Promise.all([mc.getSetup(id), api.modsScan("minecraft", id)]);
  mods().show(id, scan);
  return { id, name: profiles.find((p) => p.id === id)?.name ?? id, setup };
}

export const useMinecraft = create<State & Actions>((set, get) => ({
  ready: false,
  loadError: null,
  env: null,
  settings: null,
  profiles: [],
  profile: null,
  editing: null,

  init: async () => {
    // React runs mount effects twice in development; one load at a time.
    if (loading) return loading;
    loading = (async () => {
      try {
        const d = await mc.init();
        const profile = await open(d.active, d.profiles);
        set({ ready: true, loadError: null, env: d.env, settings: d.settings, profiles: d.profiles, profile });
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
      await api.switchProfile("minecraft", id);
      return open(id, get().profiles);
    });
    if (!profile) return;
    const s = get().settings;
    set({ profile, settings: s && { ...s, activeProfile: id } });
    shell().toast("success", `Switched to ${profile.name}.`);
    void get().checkUpdates(true);
  },

  setProfiles: (profiles) => {
    const p = get().profile;
    const name = p && profiles.find((x) => x.id === p.id)?.name;
    set({ profiles, profile: p && name ? { ...p, name } : p });
  },

  reloadProfiles: async (changed) => {
    try {
      const profiles = await api.profiles("minecraft");
      if (get().profile?.id !== changed) return set({ profiles });
      const profile = await open(changed, profiles);
      set({ profiles, profile });
      void get().checkUpdates(true);
    } catch (e) {
      shell().toast("error", errorText(e));
    }
  },

  launch: async () => {
    const p = get().profile;
    if (!p) return;
    const r = await shell().run("Opening the Minecraft Launcher…", () => api.launch("minecraft", p.id));
    if (r === undefined) return;
    if (r.warnings.length) for (const w of r.warnings) shell().toast("info", w);
    else shell().toast("success", `${p.name} (Strata) is selected in the Minecraft Launcher. Press Play there.`);
  },

  setSettings: async (s) => {
    const env = await shell().run("Saving settings…", () => mc.saveSettings(s));
    if (!env) return false;
    set({ settings: s, env });
    return true;
  },

  setSetup: async (id, setup) => {
    const profiles = await shell().run("Saving…", () => mc.setSetup(id, setup));
    if (!profiles) return false;
    get().setProfiles(profiles);
    const p = get().profile;
    if (p?.id === id) {
      set({ profile: { ...p, setup } });
      await mods().rescan(true);
      void get().checkUpdates(true);
    }
    return true;
  },

  checkUpdates: async (quiet = false) => {
    const id = get().profile?.id;
    if (!id) return;
    try {
      const scan = await (quiet ? mc.checkUpdates(id) : shell().run("Checking for updates…", () => mc.checkUpdates(id)));
      if (!scan || get().profile?.id !== id) return;
      mods().setScan(scan);
      if (!quiet) {
        const n = scan.mods.filter((m) => m.latest).length;
        shell().toast("info", n ? `${n} update${n === 1 ? "" : "s"} found.` : "Everything is up to date.");
      }
    } catch (e) {
      if (!quiet) shell().toast("error", errorText(e));
    }
  },

  edit: (editing) => set({ editing }),
}));
