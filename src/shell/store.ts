import { create } from "zustand";
import { api, errorText, type CliInfo, type GameId, type GameInfo } from "../api";

/** A message in the sidebar's activity area. */
export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
  /** When it was said, in milliseconds. */
  at: number;
}

/** Something the app is doing, shown in the sidebar's activity area. */
export interface Job {
  id: number;
  label: string;
  /** How far it is, such as "Downloading Jotunn · 2 of 3". */
  detail: string | null;
  /** From 0 to 1, when known. */
  progress: number | null;
  /** Set once it has run a moment, so quick jobs such as a toggle never flash up. */
  shown: boolean;
}

export interface JobControl {
  update: (patch: Partial<Pick<Job, "label" | "detail" | "progress">>) => void;
  end: () => void;
}

/** A page's unsaved edits, made with `useUnsaved`. */
export interface Unsaved {
  /** What the edits change, after "Your changes to". */
  what: string;
  save: () => Promise<boolean>;
  discard: () => void;
  /** Asks to save or discard the edits; false means stay. */
  ask: () => Promise<boolean>;
}

interface State {
  /** The app knows which game is active. */
  booted: boolean;
  bootError: string | null;
  /** The welcome setup shows instead of the app: at the first start, or again from Settings. */
  onboarding: "first" | "again" | null;
  games: GameInfo[];
  game: GameId;
  appVersion: string;
  /** This copy can update itself from GitHub. */
  appUpdates: boolean;
  cli: CliInfo | null;
  /** The active game's page that is showing. */
  view: string;
  /** The page each game showed last, which it opens on again. */
  views: Partial<Record<GameId, string>>;
  /** Whether each game's dedicated server runs, for games that have one. */
  servers: Partial<Record<GameId, boolean>>;
  /** Open dialogs. The native Workshop webview hides while any are open. */
  modals: number;
  /** Messages showing until they time out; errors show longer. */
  toasts: Toast[];
  /** The latest messages, newest first. */
  history: Toast[];
  jobs: Job[];
  /** The newest running job's label: buttons that start one wait while it is set. */
  busy: string | null;
  unsaved: Unsaved | null;
}

interface Actions {
  boot: () => Promise<void>;
  /** Shows the welcome setup again, once the page's unsaved edits are saved or discarded. */
  runOnboarding: () => Promise<void>;
  /** Closes the welcome setup for good and shows the app, on `show` if given. */
  endOnboarding: (show?: GameId) => Promise<void>;
  /** Makes `game` the active game, showing its page `view`. */
  switchGame: (game: GameId, view: string) => Promise<void>;
  /** Shows another page of the game, once the page's unsaved edits are saved or discarded. */
  setView: (v: string) => Promise<void>;
  /** Asks about the page's unsaved edits, if it has any; false means stay. */
  leavePage: () => Promise<boolean>;
  toast: (kind: Toast["kind"], text: string) => void;
  /** Forgets every message, the ones still showing too. */
  clearMessages: () => void;
  modalOpened: () => void;
  modalClosed: () => void;
  setServerRunning: (game: GameId, running: boolean) => void;
  /** Shows a job until its `end`. */
  startJob: (label: string) => JobControl;
  /** Runs `f` as a job, which it can tell how far it is; an error becomes a message. */
  run: <T>(label: string, f: (job: JobControl) => Promise<T>) => Promise<T | undefined>;
}

export type Shell = State & Actions;

let toastId = 1;
let jobId = 1;
const SHOW_AFTER_MS = 400;
const MESSAGE_MS = 6000;
const ERROR_MS = 15000;
const HISTORY = 40;
const newestLabel = (jobs: Job[]) => jobs[jobs.length - 1]?.label ?? null;

const VIEWS = "strata.pages";
const savedViews = (): Partial<Record<GameId, string>> => {
  try {
    return JSON.parse(localStorage.getItem(VIEWS) ?? "{}");
  } catch {
    return {};
  }
};

export const useShell = create<Shell>((set, get) => ({
  booted: false,
  bootError: null,
  onboarding: null,
  games: [],
  game: "rimworld",
  appVersion: "",
  appUpdates: false,
  cli: null,
  view: "mods",
  views: savedViews(),
  servers: {},
  modals: 0,
  toasts: [],
  history: [],
  jobs: [],
  busy: null,
  unsaved: null,

  boot: async () => {
    try {
      const info = await api.appInfo();
      set({
        booted: true,
        bootError: null,
        onboarding: info.onboarding ? "first" : get().onboarding,
        games: info.games,
        game: info.active,
        view: get().views[info.active] ?? get().view,
        appVersion: info.version,
        appUpdates: info.updates,
        cli: info.cli,
      });
    } catch (e) {
      set({ bootError: errorText(e) });
    }
  },

  runOnboarding: async () => {
    if (await get().leavePage()) set({ onboarding: "again" });
  },

  endOnboarding: async (show) => {
    await api.onboardingDone().catch(() => {});
    if (show) await api.setActiveGame(show).catch(() => {});
    set({ onboarding: null });
    await get().boot();
  },

  switchGame: async (game, view) => {
    if (game === get().game) return;
    const ok = await get().run("Switching game…", async () => {
      await api.setActiveGame(game);
      return true;
    });
    if (!ok) return;
    set({ game, view });
  },

  setView: async (view) => {
    if (view === get().view || !(await get().leavePage())) return;
    const views = { ...get().views, [get().game]: view };
    localStorage.setItem(VIEWS, JSON.stringify(views));
    set({ view, views });
  },

  leavePage: async () => {
    const u = get().unsaved;
    return !u || (await u.ask());
  },

  toast: (kind, text) => {
    const t: Toast = { id: toastId++, kind, text, at: Date.now() };
    set({ toasts: [...get().toasts, t], history: [t, ...get().history].slice(0, HISTORY) });
    window.setTimeout(() => set({ toasts: get().toasts.filter((x) => x.id !== t.id) }), kind === "error" ? ERROR_MS : MESSAGE_MS);
  },
  clearMessages: () => set({ toasts: [], history: [] }),

  modalOpened: () => set({ modals: get().modals + 1 }),
  modalClosed: () => set({ modals: Math.max(0, get().modals - 1) }),
  setServerRunning: (game, running) => {
    if (!!get().servers[game] !== running) set({ servers: { ...get().servers, [game]: running } });
  },

  startJob: (label) => {
    const id = jobId++;
    const setJobs = (jobs: Job[]) => set({ jobs, busy: newestLabel(jobs) });
    const update = (patch: Partial<Job>) => {
      if (get().jobs.some((j) => j.id === id)) setJobs(get().jobs.map((j) => (j.id === id ? { ...j, ...patch } : j)));
    };
    setJobs([...get().jobs, { id, label, detail: null, progress: null, shown: false }]);
    window.setTimeout(() => update({ shown: true }), SHOW_AFTER_MS);
    return { update, end: () => setJobs(get().jobs.filter((j) => j.id !== id)) };
  },

  run: async (label, f) => {
    const job = get().startJob(label);
    try {
      return await f(job);
    } catch (e) {
      get().toast("error", errorText(e));
      return undefined;
    } finally {
      job.end();
    }
  },
}));
