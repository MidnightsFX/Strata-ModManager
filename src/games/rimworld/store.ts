import { create } from "zustand";
import { api, errorText, unlessStale, withListedName, type ProfileSummary } from "../../api";
import { useShell } from "../../shell/store";
import { isDirty, orderedSlice } from "../../mods/ordered";
import { workshopId, workshopSlice, type WorkshopList } from "../../mods/workshop";
import { rw, type GameEnv, type ModRow, type Profile, type ProfileEntry, type RulesInfo, type ScanResult, type Settings, isOfficial } from "./api";

interface State {
  /** RimWorld's data is loaded. */
  ready: boolean;
  loadError: string | null;
  env: GameEnv | null;
  settings: Settings | null;
  rules: RulesInfo | null;
  scan: Omit<ScanResult, "mods"> | null;
  profiles: ProfileSummary[];
  profile: Profile | null;
  gameList: string[] | null;
}

interface Actions {
  /** Loads RimWorld's mods and profiles. */
  init: () => Promise<void>;
  /** Takes a profile's new launch options without touching the working list. */
  setLaunchArgs: (id: string, args: string) => Promise<boolean>;
  save: () => Promise<boolean>;
  switchProfile: (id: string) => Promise<void>;
  loadProfile: (p: Profile, profiles?: ProfileSummary[]) => void;
  launch: () => Promise<void>;
  rescan: (quiet?: boolean) => Promise<void>;
  setSettings: (s: Settings) => Promise<boolean>;
  /** Dismisses (or brings back) the "not marked for this game version" warning of these mods. */
  dismissVersionWarning: (ids: string[], dismiss: boolean) => Promise<void>;
  setRules: (r: RulesInfo) => void;
  setProfiles: (p: ProfileSummary[]) => void;
  /** After a modpack changed a profile: reloads the list, and the profile if it is in use. */
  reloadProfiles: (changed: string) => Promise<void>;
  refreshGameList: () => Promise<void>;
}

export type RimWorldStore = State & Actions & WorkshopList<ProfileEntry>;

const shell = () => useShell.getState();

let rimInit: Promise<void> | null = null;

/** The Workshop item of a list entry: known by the profile, or the id of a placeholder. */
export const entryItem = (e: ProfileEntry) => e.workshopId ?? (e.id.startsWith("steam:") ? e.id.slice(6) : null);

export const useRimWorld = create<RimWorldStore>((set, get) => {
  // The checker only sees ids; the profile knows the Workshop id of mods not installed.
  const check = async (ids: string[]) => {
    const issues = await api.orderCheck("rimworld", ids);
    const info = get().entryInfo;
    for (const i of issues) {
      const key = i.key ?? "";
      const ws = entryItem(info.get(key) ?? { id: key });
      if (i.kind === "notInstalled" && !i.fetch && ws) i.fetch = { source: "workshop", id: ws };
    }
    return issues;
  };

  return {
    ...orderedSlice<ProfileEntry>("rimworld", set, get, check),
    ...workshopSlice<ProfileEntry>("rimworld", set, get, entryItem, rw.steamcmdDownload),
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    rules: null,
    scan: null,
    profiles: [],
    profile: null,
    gameList: null,

    setLaunchArgs: async (id, args) => {
      const p = await shell().run("Saving launch options…", () => rw.setProfileLaunchArgs(id, args));
      if (!p) return false;
      const cur = get().profile;
      if (cur?.id === id) set({ profile: { ...cur, launchArgs: p.launchArgs, modified: p.modified } });
      return true;
    },

    init: async () => {
      // React runs mount effects twice in development; one load at a time.
      if (rimInit) return rimInit;
      rimInit = (async () => {
        try {
          const d = await rw.init();
          get().setMods(d.scan.mods);
          set({
            ready: true,
            loadError: null,
            env: d.env,
            settings: d.settings,
            rules: d.rules,
            steamcmd: d.steamcmd,
            scan: { problems: d.scan.problems, millis: d.scan.millis },
            profiles: d.profiles,
            profile: d.profile,
            gameList: d.gameList ?? null,
          });
          get().loadList(d.profile.mods);
          void get().checkWorkshop();
        } catch (e) {
          set({ loadError: errorText(e) });
        }
      })();
      try {
        await rimInit;
      } finally {
        rimInit = null;
      }
    },

    save: async () => {
      const { profile, active, entryInfo } = get();
      if (!profile) return false;
      const mods = active.map((id) => entryInfo.get(id) ?? { id });
      const r = await shell().run("Saving…", () => unlessStale(() => rw.saveProfile(profile.id, mods, profile.revision), get().init));
      if (!r) return false;
      set({ profile: r.profile, profiles: r.profiles });
      get().markSaved(r.profile.mods);
      shell().toast("success", r.appliedTo ? "Saved and written to the game's mod list." : "Saved.");
      if (r.appliedTo && !r.profile.isolated) set({ gameList: get().saved.filter((id) => get().byId.has(id)) });
      return true;
    },

    loadProfile: (p, profiles) => {
      set({ profile: p, profiles: profiles ?? get().profiles });
      get().loadList(p.mods);
    },

    switchProfile: async (id) => {
      const r = await shell().run("Switching profile…", async () => {
        const appliedTo = await api.switchProfile("rimworld", id);
        return { appliedTo, profile: await rw.getProfile(id) };
      });
      if (!r) return;
      get().loadProfile(r.profile);
      const s = get().settings;
      if (s) set({ settings: { ...s, activeProfile: id } });
      if (r.appliedTo && !r.profile.isolated) await get().refreshGameList();
      shell().toast("success", `Switched to ${r.profile.name}.`);
    },

    launch: async () => {
      const profile = get().profile;
      if (!profile) return;
      if (isDirty(get()) && !(await get().save())) return;
      const ok = await shell().run("Starting RimWorld…", () => api.launch("rimworld", profile.id));
      if (ok !== undefined) {
        shell().toast("success", `RimWorld is starting with ${profile.name}.`);
        if (!profile.isolated) await get().refreshGameList();
      }
    },

    rescan: async (quiet) => {
      const r = await shell().run("Scanning mods…", () => rw.rescan());
      if (!r) return;
      get().setMods(r.mods);
      set({ scan: { problems: r.problems, millis: r.millis } });
      // Entries that were only known by Workshop id resolve once the mod is installed.
      const { active, entryInfo } = get();
      const byWs = new Map(r.mods.filter((m) => workshopId(m)).map((m) => [workshopId(m)!, m.key]));
      const resolved = active.map((id) => (id.startsWith("steam:") ? (byWs.get(id.slice(6)) ?? id) : id));
      if (resolved.some((id, i) => id !== active[i])) {
        const info = new Map(entryInfo);
        resolved.forEach((id, i) => {
          if (id !== active[i]) info.set(id, { id, workshopId: active[i].slice(6) });
        });
        set({ entryInfo: info });
        get().setActive([...new Set(resolved)]);
      } else {
        get().recheck();
      }
      void get().checkWorkshop(!quiet);
      if (!quiet) shell().toast("info", `Found ${r.mods.length} mods in ${r.millis} ms.`);
    },

    setSettings: async (s) => {
      const ok = await shell().run("Saving settings…", () => rw.saveSettings(s));
      if (ok === undefined) return false;
      set({ settings: s });
      const rules = await rw.rulesInfo();
      set({ rules });
      get().recheck();
      return true;
    },
    dismissVersionWarning: async (ids, dismiss) => {
      if (!ids.length) return;
      try {
        set({ settings: await rw.dismissVersionWarning(ids, dismiss) });
        get().recheck();
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },
    setRules: (rules) => {
      set({ rules });
      get().recheck();
    },
    setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),

    reloadProfiles: async (changed) => {
      try {
        const profiles = await api.profiles("rimworld");
        if (get().profile?.id !== changed) return get().setProfiles(profiles);
        const [fresh, r] = await Promise.all([rw.getProfile(changed), rw.rescan()]);
        get().setMods(r.mods);
        set({ profile: fresh, profiles, scan: { problems: r.problems, millis: r.millis } });
        await get().takeList(fresh.name, fresh.mods);
        if (!fresh.isolated) await get().refreshGameList();
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },

    refreshGameList: async () => {
      try {
        set({ gameList: (await rw.readGameList()) ?? null });
      } catch {
        /* the game's file is optional */
      }
    },
  };
});

/** Whether `m` isn't marked for the installed game version and the user hasn't dismissed that. */
export function versionWarned(s: Pick<RimWorldStore, "settings" | "env">, m: ModRow): boolean {
  if (m.supportsCurrent || isOfficial(m)) return false;
  return !versionDismissed(s, m);
}

/** The newest game version `m` is marked for, such as "1.6": the installed version when it is among them. */
export function newestVersion(m: ModRow, installed: string | undefined): string | null {
  if (installed && (m.supportsCurrent || isOfficial(m))) return installed;
  const parts = (v: string) => v.trim().split(".").slice(0, 2).map((n) => parseInt(n, 10) || 0);
  let best: number[] | null = null;
  for (const p of m.supportedVersions.map(parts)) {
    if (!best || p[0] > best[0] || (p[0] === best[0] && (p[1] ?? 0) > (best[1] ?? 0))) best = p;
  }
  return best && best.join(".");
}

/** Whether the user dismissed `m`'s game version warning for the installed version. */
export function versionDismissed(s: Pick<RimWorldStore, "settings" | "env">, m: ModRow): boolean {
  return !m.supportsCurrent && !!s.env && s.settings?.versionWarningsDismissed?.[m.package.toLowerCase()] === s.env.version;
}
