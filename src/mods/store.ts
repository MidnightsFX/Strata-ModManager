import { create, type StoreApi, type UseBoundStore } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type GameId, type InstallProgress, type InstallRequest, type InstallResult, type Issue, type ModRow, type Plan, type PlanItem, type Scan } from "../api";
import { useShell, type JobControl } from "../shell/store";
import { packageName } from "../format";
import { showPending } from "./PendingDialog";

interface ModsState {
  /** The profile the scan is of. */
  profile: string | null;
  scan: Scan | null;
  selected: string | null;
  search: string;
  /** "all", a filter of the Mods page or one of the game's own. */
  filter: string;
  /** A plan waiting for the user to confirm it. */
  pendingPlan: { plan: Plan; title: string; resolve: (ok: boolean) => void } | null;
}

interface ModsActions {
  /** Shows a profile's mods; the selection is kept only when it is the same profile. */
  show: (profile: string, scan: Scan) => void;
  setScan: (scan: Scan) => void;
  rescan: (quiet?: boolean) => Promise<void>;
  /** Scans again when one of the profile's logs changed since the last look. */
  checkLogs: () => Promise<void>;
  select: (key: string | null) => void;
  setSearch: (s: string) => void;
  setFilter: (f: string) => void;
  setEnabled: (keys: string[], enabled: boolean) => Promise<void>;
  remove: (keys: string[]) => Promise<void>;
  /** Works out what installing these brings along, asks when it is more than one package, installs. */
  install: (requests: InstallRequest[], title?: string) => Promise<boolean>;
  updateMods: (keys?: string[]) => Promise<void>;
  /** Takes the scan of an install, and tells of the packages that failed. */
  applyResult: (r: InstallResult) => void;
  /** Hides a problem a log shows until the game runs again, or in every profile for good, or shows it again. */
  hideIssue: (issue: Issue, how: "dismiss" | "ignore" | "show") => Promise<void>;
}

export type ModsStore = UseBoundStore<StoreApi<ModsState & ModsActions>>;

const shell = () => useShell.getState();

let listening = false;

/** An install under way: its items' names by full name, the ones done, and its job. */
interface Install {
  names: Map<string, string>;
  done: Set<string>;
  job: JobControl;
}

const installs: Install[] = [];

function showProgress(p: InstallProgress) {
  const i = installs.find((x) => x.names.has(p.fullName)) ?? installs[installs.length - 1];
  if (!i) return;
  const n = i.names.size;
  if (p.stage === "done") {
    i.done.add(p.fullName);
    i.job.update({ progress: i.done.size / n });
    return;
  }
  const name = i.names.get(p.fullName) ?? (packageName(p.fullName) || p.fullName);
  const part = p.stage === "install" ? 1 : p.total ? p.done / p.total : 0;
  const of = n > 1 ? ` · ${Math.min(i.done.size + 1, n)} of ${n}` : "";
  i.job.update({ detail: `${p.stage === "install" ? "Installing" : "Downloading"} ${name}${of}`, progress: (i.done.size + part) / n });
}

/** The installed mods of the profile a game has in use. */
export function createModsStore(game: GameId): ModsStore {
  return create<ModsState & ModsActions>((set, get) => {
    let logStamp: string | undefined;
    let watching = false;

    /** After a game or server Strata started has quit: shows what its log says. */
    const exited = async (profile: string) => {
      if (profile !== get().profile) return;
      await get().rescan(true);
      logStamp = undefined;
      void get().checkLogs();
      const n = get().scan?.issues.filter((i) => i.log && i.severity !== "info").length ?? 0;
      const name = shell().games.find((g) => g.id === game)?.name ?? "The game";
      if (n) shell().toast("error", `${name} has quit, and its log shows ${n} problem${n === 1 ? "" : "s"} with mods. See the Mods page.`);
    };

    const run = async <T>(label: string, f: (profile: string, job: JobControl) => Promise<T>): Promise<T | undefined> => {
      const p = get().profile;
      return p ? shell().run(label, (job) => f(p, job)) : undefined;
    };

    const runPlan = async (plan: Plan, title: string): Promise<boolean> => {
      const pending = () => {
        const p = get().profile;
        if (p) showPending(game, p, plan.pending);
      };
      if (!plan.items.length && !plan.pending.length) {
        if (plan.missing.length) shell().toast("error", `Not found in any source: ${plan.missing.join(", ")}`);
        else shell().toast("info", "Nothing to install.");
        return false;
      }
      if (plan.items.length + plan.pending.length > 1 || plan.missing.length) {
        const ok = await new Promise<boolean>((resolve) => set({ pendingPlan: { plan, title, resolve } }));
        set({ pendingPlan: null });
        if (!ok) return false;
      }
      if (!plan.items.length) {
        pending();
        return false;
      }
      const n = plan.items.length;
      const r = await run(n === 1 ? `Installing ${itemName(plan.items[0])}…` : `Installing ${n} packages…`, (p, job) => {
        const install: Install = { names: new Map(plan.items.map((i) => [i.fullName, itemName(i)])), done: new Set(), job };
        installs.push(install);
        return api.modsInstall(game, p, plan.items).finally(() => installs.splice(installs.indexOf(install), 1));
      });
      if (!r) return false;
      get().applyResult(r);
      pending();
      return true;
    };

    return {
      profile: null,
      scan: null,
      selected: null,
      search: "",
      filter: "all",
      pendingPlan: null,

      show: (profile, scan) => {
        if (!listening) {
          listening = true;
          listen<InstallProgress>("mods-progress", (e) => showProgress(e.payload));
        }
        if (!watching) {
          watching = true;
          listen<{ game: GameId; profile: string }>("game-exited", (e) => e.payload.game === game && exited(e.payload.profile));
        }
        set((s) => ({ profile, scan, selected: s.profile === profile ? s.selected : null }));
        logStamp = undefined;
        void get().checkLogs();
      },
      setScan: (scan) => set({ scan }),
      rescan: async (quiet) => {
        const p = get().profile;
        if (!p) return;
        try {
          set({ scan: await api.modsScan(game, p) });
        } catch (e) {
          if (!quiet) shell().toast("error", errorText(e));
        }
      },
      checkLogs: async () => {
        const p = get().profile;
        if (!p) return;
        const stamp = await api.logsStamp(game, p).catch(() => null);
        if (stamp === null || p !== get().profile || stamp === logStamp) return;
        const first = logStamp === undefined;
        logStamp = stamp;
        if (!first) await get().rescan(true);
      },
      select: (selected) => set({ selected }),
      setSearch: (search) => set({ search }),
      setFilter: (filter) => set({ filter }),

      setEnabled: async (keys, enabled) => {
        if (!keys.length) return;
        const scan = await run(enabled ? "Turning on…" : "Turning off…", (p) => api.modsSetEnabled(game, p, keys, enabled));
        if (scan) set({ scan });
      },
      remove: async (keys) => {
        if (!keys.length) return;
        const scan = await run("Removing…", (p) => api.modsRemove(game, p, keys));
        if (scan) set({ scan, selected: null });
      },
      install: async (requests, title = "Install") => {
        const plan = await run("Working out dependencies…", (p) => api.modsPlan(game, p, requests));
        return plan ? runPlan(plan, title) : false;
      },
      updateMods: async (keys) => {
        const plan = await run("Checking for updates…", (p) => api.modsPlanUpdates(game, p, keys ?? null));
        if (plan) await runPlan(plan, keys?.length === 1 ? "Update" : "Update mods");
      },
      applyResult: (r) => {
        set({ scan: r.scan });
        if (r.errors.length) shell().toast("error", `Some packages failed: ${r.errors.join("; ")}`);
      },
      hideIssue: async (issue, how) => {
        const p = get().profile;
        if (!p || !issue.log) return;
        try {
          if (how === "show") await api.logsUnhide(game, issue.message);
          else await api.logsHide(game, p, issue.log.path, issue.message, how === "ignore");
        } catch (e) {
          shell().toast("error", errorText(e));
          return;
        }
        await get().rescan(true);
      },
    };
  });
}

/** What to call a plan's item. */
export const itemName = (i: PlanItem) => i.name ?? packageName(i.fullName);

/** Installed by Strata, which updates and removes it; the rest was put in the profile by hand or by a build. */
export const isManaged = (m: ModRow) => m.installedBy === "strata";

/** The source a mod came from, or "local" for a mod from no source. */
export const sourceOf = (m: ModRow) => m.fetch?.source ?? "local";

export function compareVersions(a: string, b: string): number {
  const pa = a.split(/[-+]/)[0].split(".").map((x) => parseInt(x, 10) || 0);
  const pb = b.split(/[-+]/)[0].split(".").map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < 3; i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return d;
  }
  return 0;
}
