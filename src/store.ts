import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  type SteamEvent,
  type SteamOutcome,
  type GameEnv,
  type Issue,
  type ModInfo,
  type Profile,
  type ProfileEntry,
  type ProfileSummary,
  type RulesInfo,
  type ScanResult,
  type Settings,
  type SortMethod,
  type SteamCmdInfo,
  type GameId,
  type GameInfo,
} from "./api";

export type View = "mods" | "saves" | "workshop" | "browse" | "modpacks" | "config" | "server" | "profiles" | "settings";
export type ListName = "active" | "inactive";
export type Filter = "all" | "workshop" | "local" | "official" | "issues" | "outdated";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
}

interface State {
  /** The app knows which game is active. */
  booted: boolean;
  bootError: string | null;
  games: GameInfo[];
  game: GameId;
  appVersion: string;
  /** RimWorld's data is loaded. */
  ready: boolean;
  loadError: string | null;
  env: GameEnv | null;
  settings: Settings | null;
  rules: RulesInfo | null;
  steamcmd: SteamCmdInfo | null;
  mods: ModInfo[];
  byId: Map<string, ModInfo>;
  scan: Omit<ScanResult, "mods"> | null;
  profiles: ProfileSummary[];
  profile: Profile | null;
  /** Active mod ids in load order: the working copy being edited. */
  active: string[];
  /** The order as last saved to the profile. */
  saved: string[];
  /** What the profile remembers about each entry (Workshop id, name), for missing mods. */
  entryInfo: Map<string, ProfileEntry>;
  history: string[][];
  future: string[][];
  issues: Issue[];
  issuesByMod: Map<string, Issue[]>;
  selected: Set<string>;
  selList: ListName;
  anchor: string | null;
  focused: string | null;
  search: string;
  filter: Filter;
  view: View;
  gameList: string[] | null;
  /** Open dialogs. The native Workshop webview hides while any are open. */
  modals: number;
  toasts: Toast[];
  busy: string | null;
}

interface Actions {
  boot: () => Promise<void>;
  switchGame: (game: GameId) => Promise<void>;
  /** Loads RimWorld's mods and profiles. */
  init: () => Promise<void>;
  /** Takes a profile's new launch options without touching the working list. */
  setLaunchArgs: (id: string, args: string) => Promise<boolean>;
  setView: (v: View) => void;
  setSearch: (s: string) => void;
  setFilter: (f: Filter) => void;
  setActive: (ids: string[]) => void;
  activate: (ids: string[], at?: number) => void;
  deactivate: (ids: string[]) => void;
  move: (ids: string[], at: number) => void;
  replace: (oldId: string, newId: string) => void;
  /** Replaces the whole working list, e.g. with a save's mods. Undoable; not saved yet. */
  replaceList: (entries: ProfileEntry[]) => void;
  undo: () => void;
  redo: () => void;
  autoSort: (method?: SortMethod) => Promise<void>;
  save: () => Promise<boolean>;
  revert: () => void;
  switchProfile: (id: string) => Promise<void>;
  loadProfile: (p: Profile, profiles?: ProfileSummary[]) => void;
  launch: () => Promise<void>;
  rescan: (quiet?: boolean) => Promise<void>;
  select: (list: ListName, id: string, mode: "single" | "toggle" | "range", visible: string[]) => void;
  setSelection: (list: ListName, ids: string[]) => void;
  focus: (id: string | null) => void;
  toast: (kind: Toast["kind"], text: string) => void;
  dismissToast: (id: number) => void;
  setSettings: (s: Settings) => Promise<void>;
  /** Dismisses (or brings back) the "not marked for this game version" warning of these mods. */
  dismissVersionWarning: (ids: string[], dismiss: boolean) => Promise<void>;
  setRules: (r: RulesInfo) => void;
  setSteamCmd: (s: SteamCmdInfo) => void;
  setProfiles: (p: ProfileSummary[]) => void;
  refreshGameList: () => Promise<void>;
  modalOpened: () => void;
  modalClosed: () => void;
  run: <T>(label: string, f: () => Promise<T>) => Promise<T | undefined>;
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

export type Store = State & Actions;

const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

let checkTimer: number | undefined;
let rimInit: Promise<void> | null = null;
let toastId = 1;

export const useStore = create<Store>((set, get) => {
  const scheduleCheck = () => {
    window.clearTimeout(checkTimer);
    checkTimer = window.setTimeout(async () => {
      const ids = get().active;
      try {
        const issues = await api.checkOrder(ids);
        if (get().active !== ids) return;
        // The checker only sees ids; the profile knows the Workshop id of mods not installed.
        const info = get().entryInfo;
        for (const i of issues) {
          if (i.kind === "notInstalled" && !i.workshopId) {
            i.workshopId = info.get(i.modId)?.workshopId ?? (i.modId.startsWith("steam:") ? i.modId.slice(6) : null);
          }
        }
        const byMod = new Map<string, Issue[]>();
        for (const i of issues) {
          const list = byMod.get(i.modId);
          if (list) list.push(i);
          else byMod.set(i.modId, [i]);
        }
        set({ issues, issuesByMod: byMod });
      } catch (e) {
        console.error(e);
      }
    }, 30);
  };

  const commit = (next: string[]) => {
    const { active, history } = get();
    if (sameList(active, next)) return;
    set({ active: next, history: [...history.slice(-99), active], future: [] });
    scheduleCheck();
  };

  const entriesFor = (p: Profile) => new Map(p.mods.map((e) => [e.id, e]));

  /** A Workshop item's name from the installed mods or the profile, for messages. */
  const nameOfItem = (ws: string, names?: Record<string, string>) => {
    const st = get();
    return (
      names?.[ws] ??
      st.mods.find((m) => m.workshopId === ws)?.name ??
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
    const verb = op === "subscribe" ? "Subscribing to" : op === "unsubscribe" ? "Unsubscribing from" : "Updating";
    set({ busy: `${verb} ${ids.length === 1 ? nameOf(ids[0]) : `${ids.length} mods`}…` });
    let installed = 0;
    const progressOf = () => (ids.length > 1 ? ` · ${installed} of ${ids.length} done` : "");
    const unlisten = await listen<SteamEvent>("steam-progress", (e) => {
      const p = e.payload;
      if (p.event === "progress" && p.total > 0) {
        set({ busy: `Downloading ${nameOf(p.id)}… ${Math.floor((p.downloaded * 100) / p.total)}%${progressOf()}` });
      } else if (p.event === "installed") {
        installed++;
        set({ busy: ids.length > 1 ? `${installed} of ${ids.length} installed…` : `${nameOf(p.id)} installed.` });
      } else if (p.event === "result" && p.ok && op === "subscribe") {
        set({ busy: `Subscribed to ${nameOf(p.id)}. Waiting for Steam to download it…` });
      }
    });
    try {
      return await call(ids);
    } catch (e) {
      get().toast("error", errorText(e));
      return undefined;
    } finally {
      unlisten();
      set({ busy: null });
    }
  };

  const setMods = (mods: ModInfo[]) => set({ mods, byId: new Map(mods.map((m) => [m.id, m])) });

  return {
    booted: false,
    bootError: null,
    games: [],
    game: "rimworld",
    appVersion: "",
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    rules: null,
    steamcmd: null,
    mods: [],
    byId: new Map(),
    scan: null,
    profiles: [],
    profile: null,
    active: [],
    saved: [],
    entryInfo: new Map(),
    history: [],
    future: [],
    issues: [],
    issuesByMod: new Map(),
    selected: new Set(),
    selList: "inactive",
    anchor: null,
    focused: null,
    search: "",
    filter: "all",
    view: "mods",
    gameList: null,
    modals: 0,
    toasts: [],
    busy: null,

    boot: async () => {
      try {
        const info = await api.appInfo();
        set({ booted: true, bootError: null, games: info.games, game: info.active, appVersion: info.version });
      } catch (e) {
        set({ bootError: errorText(e) });
      }
    },

    switchGame: async (game) => {
      if (game === get().game) return;
      const ok = await get().run("Switching game…", () => api.setActiveGame(game));
      if (ok === undefined) return;
      set({ game, view: "mods", search: "", selected: new Set(), focused: null, anchor: null });
    },

    setLaunchArgs: async (id, args) => {
      const p = await get().run("Saving launch options…", () => api.setProfileLaunchArgs(id, args));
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
          const d = await api.init();
          setMods(d.scan.mods);
          const ids = d.profile.mods.map((e) => e.id);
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
            active: ids,
            saved: ids,
            entryInfo: entriesFor(d.profile),
            history: [],
            future: [],
            gameList: d.gameList ?? null,
          });
          scheduleCheck();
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

    setView: (view) => set({ view }),
    setSearch: (search) => set({ search }),
    setFilter: (filter) => set({ filter }),
    setActive: (ids) => commit(ids),

    activate: (ids, at) => {
      const { active } = get();
      const present = new Set(active);
      const adding = ids.filter((id) => !present.has(id));
      if (!adding.length) return;
      const index = at === undefined ? active.length : Math.max(0, Math.min(at, active.length));
      commit([...active.slice(0, index), ...adding, ...active.slice(index)]);
      set({ selList: "active", selected: new Set(adding) });
    },

    deactivate: (ids) => {
      const drop = new Set(ids);
      const { active } = get();
      commit(active.filter((id) => !drop.has(id)));
      set({ selList: "inactive", selected: new Set(ids.filter((id) => get().byId.has(id))) });
    },

    move: (ids, at) => {
      const { active } = get();
      const moving = new Set(ids);
      const ordered = active.filter((id) => moving.has(id));
      const before = active.slice(0, at).filter((id) => !moving.has(id));
      const after = active.slice(at).filter((id) => !moving.has(id));
      commit([...before, ...ordered, ...after]);
    },

    replace: (oldId, newId) => {
      const { active } = get();
      if (active.includes(newId)) commit(active.filter((id) => id !== oldId));
      else commit(active.map((id) => (id === oldId ? newId : id)));
    },

    replaceList: (entries) => {
      // Keep what is known about each entry, so mods that are not installed still have their
      // Workshop id for Subscribe.
      const info = new Map(get().entryInfo);
      for (const e of entries) {
        const old = info.get(e.id);
        info.set(e.id, { id: e.id, workshopId: e.workshopId ?? old?.workshopId, name: e.name ?? old?.name });
      }
      set({ entryInfo: info, selected: new Set(), focused: null });
      commit([...new Set(entries.map((e) => e.id))]);
    },

    undo: () => {
      const { history, active, future } = get();
      const prev = history[history.length - 1];
      if (!prev) return;
      set({ active: prev, history: history.slice(0, -1), future: [active, ...future] });
      scheduleCheck();
    },

    redo: () => {
      const { history, active, future } = get();
      const next = future[0];
      if (!next) return;
      set({ active: next, history: [...history, active], future: future.slice(1) });
      scheduleCheck();
    },

    autoSort: async (method) => {
      const r = await get().run("Sorting…", () => api.autoSort(get().active, method));
      if (!r) return;
      commit(r.order);
      const name = (id: string) => get().byId.get(id)?.name ?? id;
      if (r.ignored.length) {
        const first = r.ignored[0];
        get().toast(
          "info",
          `Sorted. ${r.ignored.length} conflicting rule${r.ignored.length > 1 ? "s were" : " was"} skipped, e.g. "${name(first.before)} before ${name(first.after)}" (${first.source}).`,
        );
      } else {
        get().toast("success", r.moved ? `Sorted: ${r.moved} mod${r.moved > 1 ? "s" : ""} moved.` : "Already in order.");
      }
    },

    save: async () => {
      const { profile, active, entryInfo } = get();
      if (!profile) return false;
      const mods = active.map((id) => entryInfo.get(id) ?? { id });
      const r = await get().run("Saving…", () => api.saveProfile({ ...profile, mods }));
      if (!r) return false;
      const ids = r.profile.mods.map((e) => e.id);
      set({ profile: r.profile, profiles: r.profiles, saved: ids, active: ids, entryInfo: entriesFor(r.profile) });
      get().toast("success", r.appliedTo ? "Saved and written to the game's mod list." : "Saved.");
      if (r.appliedTo && !r.profile.isolated) set({ gameList: ids.filter((id) => get().byId.has(id)) });
      return true;
    },

    revert: () => commit(get().saved),

    loadProfile: (p, profiles) => {
      const ids = p.mods.map((e) => e.id);
      set({
        profile: p,
        profiles: profiles ?? get().profiles,
        active: ids,
        saved: ids,
        entryInfo: entriesFor(p),
        history: [],
        future: [],
        selected: new Set(),
        focused: null,
      });
      scheduleCheck();
    },

    switchProfile: async (id) => {
      const r = await get().run("Switching profile…", () => api.setActiveProfile(id));
      if (!r) return;
      get().loadProfile(r.profile, r.profiles);
      const s = get().settings;
      if (s) set({ settings: { ...s, activeProfile: id } });
      if (r.appliedTo && !r.profile.isolated) await get().refreshGameList();
      get().toast("success", `Switched to ${r.profile.name}.`);
    },

    launch: async () => {
      const { profile, active, saved } = get();
      if (!profile) return;
      if (!sameList(active, saved) && !(await get().save())) return;
      const ok = await get().run("Starting RimWorld…", () => api.launchGame(profile.id));
      if (ok !== undefined) {
        get().toast("success", `RimWorld is starting with ${profile.name}.`);
        if (!profile.isolated) await get().refreshGameList();
      }
    },

    rescan: async (quiet) => {
      const r = await get().run("Scanning mods…", () => api.rescan());
      if (!r) return;
      setMods(r.mods);
      set({ scan: { problems: r.problems, millis: r.millis } });
      // Entries that were only known by Workshop id resolve once the mod is installed.
      const { active, entryInfo } = get();
      const byWs = new Map(r.mods.filter((m) => m.workshopId).map((m) => [m.workshopId!, m.id]));
      const resolved = active.map((id) => (id.startsWith("steam:") ? (byWs.get(id.slice(6)) ?? id) : id));
      if (!sameList(resolved, active)) {
        const info = new Map(entryInfo);
        resolved.forEach((id, i) => {
          if (id !== active[i]) info.set(id, { id, workshopId: active[i].slice(6) });
        });
        set({ entryInfo: info });
        commit([...new Set(resolved)]);
      } else {
        scheduleCheck();
      }
      if (!quiet) get().toast("info", `Found ${r.mods.length} mods in ${r.millis} ms.`);
    },

    subscribe: async (ids, opts = {}) => {
      if (!ids.length) return undefined;
      const r = await steamJob("subscribe", ids, (ws) => opts.names?.[ws] ?? nameOfItem(ws), api.steamSubscribe);
      if (!r) return undefined;
      await get().rescan(true);
      const ok = r.filter((o) => o.ok);
      const failed = r.filter((o) => !o.ok);
      if (opts.activate) {
        const st = get();
        const modIds = ok.map((o) => st.mods.find((m) => m.workshopId === o.id && !m.problem)?.id).filter((x): x is string => !!x);
        if (modIds.length) st.activate(modIds, opts.at);
      }
      const waiting = ok.filter((o) => !o.installed).length;
      const parts = [
        ok.length ? `Subscribed to ${ok.length === 1 ? nameOfItem(ok[0].id, opts.names) : `${ok.length} mods`}.` : "",
        waiting ? `Steam is still downloading ${waiting}; press F5 when it is done.` : "",
        failed.length ? `Failed: ${failed.map((f) => `${nameOfItem(f.id, opts.names)} (${f.message})`).join(", ")}` : "",
      ];
      get().toast(failed.length ? "error" : "success", parts.filter(Boolean).join(" "));
      return r;
    },

    unsubscribe: async (modIds) => {
      const st = get();
      const mods = modIds.map((id) => st.byId.get(id)).filter((m): m is ModInfo => !!m && m.source === "workshop" && !!m.workshopId);
      if (!mods.length) return;
      // Names are taken now: once unsubscribed, the mods are no longer there to ask.
      const names: Record<string, string> = Object.fromEntries(mods.map((m) => [m.workshopId!, m.name]));
      const r = await steamJob("unsubscribe", mods.map((m) => m.workshopId!), (ws) => nameOfItem(ws, names), api.steamUnsubscribe);
      if (!r) return;
      const gone = new Set(r.filter((o) => o.ok).map((o) => o.id));
      const drop = new Set(mods.filter((m) => gone.has(m.workshopId!)).map((m) => m.id));
      const wasActive = get().active.filter((id) => drop.has(id));
      if (wasActive.length) commit(get().active.filter((id) => !drop.has(id)));
      await get().rescan(true);
      const failed = r.filter((o) => !o.ok);
      get().toast(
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
      const r = await steamJob("update", ids, (ws) => nameOfItem(ws), api.steamUpdate);
      if (!r) return;
      await get().rescan(true);
      const waiting = r.filter((o) => !o.installed).length;
      get().toast("success", waiting ? `Steam is updating ${r.length} mods; ${waiting} still downloading.` : `Updated ${r.length} mod${r.length > 1 ? "s" : ""}.`);
    },

    select: (list, id, mode, visible) => {
      const { selected, selList, anchor } = get();
      if (mode === "single" || list !== selList) {
        set({ selList: list, selected: new Set([id]), anchor: id, focused: id });
        return;
      }
      if (mode === "toggle") {
        const next = new Set(selected);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        set({ selected: next, anchor: id, focused: id });
        return;
      }
      const a = anchor ? visible.indexOf(anchor) : -1;
      const b = visible.indexOf(id);
      if (a < 0 || b < 0) {
        set({ selected: new Set([id]), anchor: id, focused: id });
        return;
      }
      const [lo, hi] = a < b ? [a, b] : [b, a];
      set({ selected: new Set(visible.slice(lo, hi + 1)), focused: id });
    },

    setSelection: (list, ids) => set({ selList: list, selected: new Set(ids), focused: ids[ids.length - 1] ?? null }),
    focus: (id) => set({ focused: id }),

    toast: (kind, text) => {
      const id = toastId++;
      set({ toasts: [...get().toasts, { id, kind, text }] });
      window.setTimeout(() => get().dismissToast(id), kind === "error" ? 9000 : 4500);
    },
    dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),

    setSettings: async (s) => {
      const ok = await get().run("Saving settings…", () => api.saveSettings(s));
      if (ok === undefined) return;
      set({ settings: s });
      const rules = await api.rulesInfo();
      set({ rules });
      scheduleCheck();
    },
    dismissVersionWarning: async (ids, dismiss) => {
      if (!ids.length) return;
      try {
        set({ settings: await api.dismissVersionWarning(ids, dismiss) });
        scheduleCheck();
      } catch (e) {
        get().toast("error", errorText(e));
      }
    },
    setRules: (rules) => {
      set({ rules });
      scheduleCheck();
    },
    setSteamCmd: (steamcmd) => set({ steamcmd }),
    setProfiles: (profiles) => set({ profiles }),

    refreshGameList: async () => {
      try {
        set({ gameList: (await api.readGameList()) ?? null });
      } catch {
        /* the game's file is optional */
      }
    },

    modalOpened: () => set({ modals: get().modals + 1 }),
    modalClosed: () => set({ modals: Math.max(0, get().modals - 1) }),

    run: async (label, f) => {
      set({ busy: label });
      try {
        return await f();
      } catch (e) {
        get().toast("error", errorText(e));
        return undefined;
      } finally {
        if (get().busy === label) set({ busy: null });
      }
    },
  };
});

export const isDirty = (s: Store) => !sameList(s.active, s.saved);

/** Whether `m` isn't marked for the installed game version and the user hasn't dismissed that. */
export function versionWarned(s: Pick<Store, "settings" | "env">, m: ModInfo): boolean {
  if (m.supportsCurrent || m.source === "core" || m.source === "dlc") return false;
  return !versionDismissed(s, m);
}

/** Whether the user dismissed `m`'s game version warning for the installed version. */
export function versionDismissed(s: Pick<Store, "settings" | "env">, m: ModInfo): boolean {
  return !m.supportsCurrent && !!s.env && s.settings?.versionWarningsDismissed?.[m.packageId.toLowerCase()] === s.env.version;
}

/** Removes Unity rich text tags (`<color=...>`, `<b>`, ...) that mod descriptions use. */
export function plainText(s: string): string {
  return s.replace(/<\/?(color|b|i|size|material|quad|u|s)(=[^>]*)?>/gi, "").replace(/\r\n/g, "\n");
}

export function formatBytes(n?: number | null): string {
  if (!n) return "";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${units[i]}`;
}

export function formatDate(ts?: number | null): string {
  if (!ts) return "";
  return new Date(ts * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function timeAgo(ts?: number | null): string {
  if (!ts) return "never";
  const s = Date.now() / 1000 - ts;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 86400 * 2) return "yesterday";
  if (s < 86400 * 30) return `${Math.floor(s / 86400)} days ago`;
  return formatDate(ts);
}
