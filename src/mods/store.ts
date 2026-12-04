import { create, type StoreApi, type UseBoundStore } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type GameId, type InstallProgress, type InstallRequest, type InstallResult, type ModRow, type Plan, type Scan } from "../api";
import { useShell } from "../shell/store";
import { packageName } from "../format";

export type ModFilter = "all" | "enabled" | "disabled" | "updates" | "problems" | "local";

interface ModsState {
  /** The profile the scan is of. */
  profile: string | null;
  scan: Scan | null;
  selected: string | null;
  search: string;
  filter: ModFilter;
  /** A plan waiting for the user to confirm it. */
  pendingPlan: { plan: Plan; title: string; resolve: (ok: boolean) => void } | null;
}

interface ModsActions {
  /** Shows a profile's mods; the selection is kept only when it is the same profile. */
  show: (profile: string, scan: Scan) => void;
  setScan: (scan: Scan) => void;
  rescan: (quiet?: boolean) => Promise<void>;
  select: (key: string | null) => void;
  setSearch: (s: string) => void;
  setFilter: (f: ModFilter) => void;
  setEnabled: (keys: string[], enabled: boolean) => Promise<void>;
  remove: (keys: string[]) => Promise<void>;
  /** Works out what installing these brings along, asks when it is more than one package, installs. */
  install: (requests: InstallRequest[], title?: string) => Promise<boolean>;
  updateMods: (keys?: string[]) => Promise<void>;
  /** Takes the scan of an install, and tells of the packages that failed. */
  applyResult: (r: InstallResult) => void;
}

export type ModsStore = UseBoundStore<StoreApi<ModsState & ModsActions>>;

const shell = () => useShell.getState();

let listening = false;

function progressText(p: InstallProgress): string | null {
  if (p.stage === "done") return null;
  const name = packageName(p.fullName) || p.fullName;
  if (p.stage === "install") return `Installing ${name}…`;
  const pct = p.total ? ` ${Math.round((p.done / p.total) * 100)}%` : "";
  return `Downloading ${name}${pct}`;
}

/** The installed mods of the profile a game has in use. */
export function createModsStore(game: GameId): ModsStore {
  return create<ModsState & ModsActions>((set, get) => {
    const run = async <T>(label: string, f: (profile: string) => Promise<T>): Promise<T | undefined> => {
      const p = get().profile;
      return p ? shell().run(label, () => f(p)) : undefined;
    };

    const runPlan = async (plan: Plan, title: string): Promise<boolean> => {
      if (!plan.items.length) {
        if (plan.missing.length) shell().toast("error", `Not found in any source: ${plan.missing.join(", ")}`);
        else shell().toast("info", "Nothing to install.");
        return false;
      }
      if (plan.items.length > 1 || plan.missing.length) {
        const ok = await new Promise<boolean>((resolve) => set({ pendingPlan: { plan, title, resolve } }));
        set({ pendingPlan: null });
        if (!ok) return false;
      }
      const r = await run("Installing…", (p) => api.modsInstall(game, p, plan.items));
      if (!r) return false;
      get().applyResult(r);
      const n = plan.items.length;
      shell().toast("success", n === 1 ? `Installed ${packageName(plan.items[0].fullName)} ${plan.items[0].version}.` : `Installed ${n} packages.`);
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
          listen<InstallProgress>("mods-progress", (e) => useShell.setState({ busy: progressText(e.payload) }));
        }
        set((s) => ({ profile, scan, selected: s.profile === profile ? s.selected : null }));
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
    };
  });
}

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
