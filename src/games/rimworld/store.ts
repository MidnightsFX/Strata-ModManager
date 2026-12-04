import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, withListedName, type ProfileSummary, type SteamCmdInfo, type SteamEvent, type SteamOutcome } from "../../api";
import { useShell } from "../../shell/store";
import { isDirty, orderedSlice, type OrderedList } from "../../mods/ordered";
import { rw, type GameEnv, type ModRow, type Profile, type ProfileEntry, type RulesInfo, type ScanResult, type Settings, isOfficial, workshopId } from "./api";

interface State {
  /** RimWorld's data is loaded. */
  ready: boolean;
  loadError: string | null;
  env: GameEnv | null;
  settings: Settings | null;
  rules: RulesInfo | null;
  steamcmd: SteamCmdInfo | null;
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
  setSettings: (s: Settings) => Promise<void>;
  /** Dismisses (or brings back) the "not marked for this game version" warning of these mods. */
  dismissVersionWarning: (ids: string[], dismiss: boolean) => Promise<void>;
  setRules: (r: RulesInfo) => void;
  setSteamCmd: (s: SteamCmdInfo) => void;
  setProfiles: (p: ProfileSummary[]) => void;
  refreshGameList: () => Promise<void>;
  /**
   * Subscribes to Workshop items through Steam and waits for the downloads. With `activate`,
   * the installed mods are switched on (at `at` in the list, or at the end). `names` labels
   * items that are not installed yet.
   */
  subscribe: (workshopIds: string[], opts?: { names?: Record<string, string>; activate?: boolean; at?: number }) => Promise<SteamOutcome[] | undefined>;
  /** Unsubscribes from installed Workshop mods and takes them off the list. Ask first. */
  unsubscribe: (modIds: string[]) => Promise<void>;
  /** Asks Steam to download the latest version of Workshop items now. */
  updateItems: (workshopIds: string[]) => Promise<void>;
}

export type RimWorldStore = State & Actions & OrderedList<ProfileEntry>;

const shell = () => useShell.getState();

let rimInit: Promise<void> | null = null;

export const useRimWorld = create<RimWorldStore>((set, get) => {
  // The checker only sees ids; the profile knows the Workshop id of mods not installed.
  const check = async (ids: string[]) => {
    const issues = await api.orderCheck("rimworld", ids);
    const info = get().entryInfo;
    for (const i of issues) {
      const key = i.key ?? "";
      const ws = info.get(key)?.workshopId ?? (key.startsWith("steam:") ? key.slice(6) : null);
      if (i.kind === "notInstalled" && !i.fetch && ws) i.fetch = { source: "workshop", id: ws };
    }
    return issues;
  };

  /** A Workshop item's name from the installed mods or the profile, for messages. */
  const nameOfItem = (ws: string, names?: Record<string, string>) => {
    const st = get();
    return (
      names?.[ws] ??
      st.mods.find((m) => workshopId(m) === ws)?.name ??
      [...st.entryInfo.values()].find((e) => e.workshopId === ws)?.name ??
      `Workshop item ${ws}`
    );
  };

  /** Runs a Steam worker job, showing its progress in the status pill. */
  const steamJob = async (
    op: "subscribe" | "unsubscribe" | "update",
    ids: string[],
    nameOf: (ws: string) => string,
    call: (ids: string[]) => Promise<SteamOutcome[]>,
  ): Promise<SteamOutcome[] | undefined> => {
    const busy = (text: string | null) => useShell.setState({ busy: text });
    const verb = op === "subscribe" ? "Subscribing to" : op === "unsubscribe" ? "Unsubscribing from" : "Updating";
    busy(`${verb} ${ids.length === 1 ? nameOf(ids[0]) : `${ids.length} mods`}…`);
    let installed = 0;
    const progressOf = () => (ids.length > 1 ? ` · ${installed} of ${ids.length} done` : "");
    const unlisten = await listen<SteamEvent>("steam-progress", (e) => {
      const p = e.payload;
      if (p.event === "progress" && p.total > 0) {
        busy(`Downloading ${nameOf(p.id)}… ${Math.floor((p.downloaded * 100) / p.total)}%${progressOf()}`);
      } else if (p.event === "installed") {
        installed++;
        busy(ids.length > 1 ? `${installed} of ${ids.length} installed…` : `${nameOf(p.id)} installed.`);
      } else if (p.event === "result" && p.ok && op === "subscribe") {
        busy(`Subscribed to ${nameOf(p.id)}. Waiting for Steam to download it…`);
      }
    });
    try {
      return await call(ids);
    } catch (e) {
      shell().toast("error", errorText(e));
      return undefined;
    } finally {
      unlisten();
      busy(null);
    }
  };

  return {
    ...orderedSlice<ProfileEntry>("rimworld", set, get, check),
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    rules: null,
    steamcmd: null,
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
      const r = await shell().run("Saving…", () => rw.saveProfile({ ...profile, mods }));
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
      if (!quiet) shell().toast("info", `Found ${r.mods.length} mods in ${r.millis} ms.`);
    },

    subscribe: async (ids, opts = {}) => {
      if (!ids.length) return undefined;
      const r = await steamJob("subscribe", ids, (ws) => opts.names?.[ws] ?? nameOfItem(ws), rw.steamSubscribe);
      if (!r) return undefined;
      await get().rescan(true);
      const ok = r.filter((o) => o.ok);
      const failed = r.filter((o) => !o.ok);
      if (opts.activate) {
        const st = get();
        const modIds = ok.map((o) => st.mods.find((m) => workshopId(m) === o.id && !m.problem)?.key).filter((x): x is string => !!x);
        if (modIds.length) st.activate(modIds, opts.at);
      }
      const waiting = ok.filter((o) => !o.installed).length;
      const parts = [
        ok.length ? `Subscribed to ${ok.length === 1 ? nameOfItem(ok[0].id, opts.names) : `${ok.length} mods`}.` : "",
        waiting ? `Steam is still downloading ${waiting}; press F5 when it is done.` : "",
        failed.length ? `Failed: ${failed.map((f) => `${nameOfItem(f.id, opts.names)} (${f.message})`).join(", ")}` : "",
      ];
      shell().toast(failed.length ? "error" : "success", parts.filter(Boolean).join(" "));
      return r;
    },

    unsubscribe: async (modIds) => {
      const st = get();
      const mods = modIds.map((id) => st.byId.get(id)).filter((m): m is ModRow => !!m && m.installedBy === "steam" && !!workshopId(m));
      if (!mods.length) return;
      // Names are taken now: once unsubscribed, the mods are no longer there to ask.
      const names: Record<string, string> = Object.fromEntries(mods.map((m) => [workshopId(m)!, m.name]));
      const r = await steamJob("unsubscribe", mods.map((m) => workshopId(m)!), (ws) => nameOfItem(ws, names), rw.steamUnsubscribe);
      if (!r) return;
      const gone = new Set(r.filter((o) => o.ok).map((o) => o.id));
      const drop = new Set(mods.filter((m) => gone.has(workshopId(m)!)).map((m) => m.key));
      const wasActive = get().active.filter((id) => drop.has(id));
      if (wasActive.length) get().setActive(get().active.filter((id) => !drop.has(id)));
      await get().rescan(true);
      const failed = r.filter((o) => !o.ok);
      shell().toast(
        failed.length ? "error" : "success",
        [
          gone.size ? `Unsubscribed from ${gone.size === 1 ? nameOfItem([...gone][0], names) : `${gone.size} mods`}.` : "",
          wasActive.length ? "It was taken off this profile's list; save to keep that." : "",
          failed.length ? `Failed: ${failed.map((f) => f.message).join(", ")}` : "",
        ]
          .filter(Boolean)
          .join(" "),
      );
    },

    updateItems: async (ids) => {
      const r = await steamJob("update", ids, (ws) => nameOfItem(ws), rw.steamUpdate);
      if (!r) return;
      await get().rescan(true);
      const waiting = r.filter((o) => !o.installed).length;
      shell().toast("success", waiting ? `Steam is updating ${r.length} mods; ${waiting} still downloading.` : `Updated ${r.length} mod${r.length > 1 ? "s" : ""}.`);
    },

    setSettings: async (s) => {
      const ok = await shell().run("Saving settings…", () => rw.saveSettings(s));
      if (ok === undefined) return;
      set({ settings: s });
      const rules = await rw.rulesInfo();
      set({ rules });
      get().recheck();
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
    setSteamCmd: (steamcmd) => set({ steamcmd }),
    setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),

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

/** Whether the user dismissed `m`'s game version warning for the installed version. */
export function versionDismissed(s: Pick<RimWorldStore, "settings" | "env">, m: ModRow): boolean {
  return !m.supportsCurrent && !!s.env && s.settings?.versionWarningsDismissed?.[m.package.toLowerCase()] === s.env.version;
}

/** Removes Unity rich text tags (`<color=...>`, `<b>`, ...) that mod descriptions use. */
export function plainText(s: string): string {
  return s.replace(/<\/?(color|b|i|size|material|quad|u|s)(=[^>]*)?>/gi, "").replace(/\r\n/g, "\n");
}
