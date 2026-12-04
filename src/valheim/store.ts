import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "../api";
import { useStore } from "../store";
import { confirmAction } from "../components/ui";
import {
  FOREIGN,
  packageName,
  sourceId,
  vh,
  type InstallResult,
  type Plan,
  type Progress,
  type Request,
  type Scan,
  type SourceStatus,
  type VEnv,
  type VProfile,
  type VProfileSummary,
  type VSettings,
} from "./api";
import { usePacks } from "./packs";
import { useAuthor } from "./publish";

export type ModFilter = "all" | "enabled" | "disabled" | "updates" | "problems" | "local";

interface VState {
  ready: boolean;
  loadError: string | null;
  env: VEnv | null;
  settings: VSettings | null;
  profiles: VProfileSummary[];
  profile: VProfile | null;
  scan: Scan | null;
  sources: SourceStatus[];
  dataDir: string;
  selected: string | null;
  search: string;
  filter: ModFilter;
  /** A plan waiting for the user to confirm it. */
  pendingPlan: { plan: Plan; title: string; resolve: (ok: boolean) => void } | null;
}

interface VActions {
  init: () => Promise<void>;
  rescan: (quiet?: boolean) => Promise<void>;
  setScan: (scan: Scan) => void;
  select: (key: string | null) => void;
  setSearch: (s: string) => void;
  setFilter: (f: ModFilter) => void;
  switchProfile: (id: string) => Promise<void>;
  setProfiles: (p: VProfileSummary[]) => void;
  setProfile: (p: VProfile) => void;
  setEnabled: (keys: string[], enabled: boolean) => Promise<void>;
  remove: (keys: string[]) => Promise<void>;
  /** Works out what installing these brings along, asks when it is more than one package, installs. */
  install: (requests: Request[], title?: string) => Promise<boolean>;
  updateMods: (keys?: string[]) => Promise<void>;
  installLoader: () => Promise<void>;
  launch: (vanilla?: boolean, join?: boolean) => Promise<void>;
  saveSettings: (s: VSettings) => Promise<boolean>;
  refreshSources: (force: boolean) => Promise<void>;
  /** Copies in linked local mods that were rebuilt, then rescans. */
  syncLinked: (quiet?: boolean) => Promise<void>;
  /** Installs archives or folders (picked or dropped on the window), after showing what they hold. */
  installFiles: (paths: string[]) => Promise<void>;
  applyResult: (r: InstallResult) => void;
  /** Installs a Nexus file; without Premium, sends the user to the file's page for an nxm:// link. */
  installNexus: (modId: number, fileId: number, link?: string) => Promise<boolean>;
  /** Links handed to the app, after asking: nxm:// from Nexus Mods' "Mod Manager Download" button,
   * strata:// from a Strata Mod Host server's "Add to Strata Modmanager" and modpack "Subscribe in Strata" buttons. */
  handleLinks: () => Promise<void>;
  checkNexusUpdates: () => Promise<void>;
}

export type VStore = VState & VActions;

const shell = () => useStore.getState();

let listening = false;
const vh_takeLinks = () => api.takePendingLinks().catch(() => [] as string[]);
let initRun: Promise<void> | null = null;

function progressText(p: Progress): string | null {
  if (p.stage === "done") return null;
  const name = packageName(p.fullName) || p.fullName;
  if (p.stage === "install") return `Installing ${name}…`;
  const pct = p.total ? ` ${Math.round((p.done / p.total) * 100)}%` : "";
  return `Downloading ${name}${pct}`;
}

export const useValheim = create<VStore>((set, get) => {
  const applyInstall = (r: InstallResult) => {
    set({ scan: r.scan, profile: r.profile });
    if (r.errors.length) shell().toast("error", `Some packages failed: ${r.errors.join("; ")}`);
  };

  const runPlan = async (plan: Plan, title: string): Promise<boolean> => {
    const p = get().profile;
    if (!p) return false;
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
    const r = await shell().run("Installing…", () => vh.install(p.id, plan.items));
    if (!r) return false;
    applyInstall(r);
    const n = plan.items.length;
    shell().toast("success", n === 1 ? `Installed ${packageName(plan.items[0].fullName)} ${plan.items[0].version}.` : `Installed ${n} packages.`);
    return true;
  };

  const offerSource = async (link: string) => {
    const info = await shell().run("Checking the mod server…", () => vh.sourceLinkInfo(link));
    if (!info) return;
    if (info.existing) {
      const off = info.existing.enabled ? "" : " It is turned off: turn it on in Settings under Mod sources.";
      shell().toast("info", `${info.existing.name} is already one of your mod sources.${off}`);
      return;
    }
    const s = get().settings;
    if (!info.found || !s) return;
    const n = info.found.packages;
    const count = `${n.toLocaleString()} ${info.community === "valheim" ? "Valheim " : ""}package${n === 1 ? "" : "s"}`;
    const from = info.community === "valheim" ? info.url : `${info.url} (community ${info.community})`;
    const ok = await confirmAction(
      `Add ${info.name} as a mod source?`,
      `${count} from ${from}. Its mods show up under Browse, next to Thunderstore's.`,
      "Add source",
    );
    if (!ok) return;
    const id = sourceId(info.name, [...get().sources.map((x) => x.id), ...s.sources.map((x) => x.id)]);
    const source = { id, name: info.name, listingUrl: info.found.listingUrl, apiBase: info.found.apiBase };
    if (await get().saveSettings({ ...s, sources: [...s.sources, source] })) shell().toast("success", `Added ${info.name} to your mod sources.`);
  };

  return {
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    profiles: [],
    profile: null,
    scan: null,
    sources: [],
    dataDir: "",
    selected: null,
    search: "",
    filter: "all",
    pendingPlan: null,

    init: async () => {
      if (!listening) {
        listening = true;
        listen<Progress>("vh-progress", (e) => {
          const text = progressText(e.payload);
          useStore.setState({ busy: text });
        });
        listen<SourceStatus[]>("vh-sources", (e) => set({ sources: e.payload }));
      }
      // React runs mount effects twice in development; one load at a time.
      initRun ??= vh
        .init()
        .then((d) => set({ ready: true, loadError: null, env: d.env, settings: d.settings, profiles: d.profiles, profile: d.profile, scan: d.scan, sources: d.sources, dataDir: d.dataDir }))
        .catch((e) => set({ loadError: errorText(e) }))
        .finally(() => (initRun = null));
      await initRun;
    },

    rescan: async (quiet) => {
      const p = get().profile;
      if (!p) return;
      try {
        set({ scan: await vh.scan(p.id) });
      } catch (e) {
        if (!quiet) shell().toast("error", errorText(e));
      }
    },
    setScan: (scan) => set({ scan }),
    select: (selected) => set({ selected }),
    setSearch: (search) => set({ search }),
    setFilter: (filter) => set({ filter }),
    setProfiles: (profiles) => set({ profiles }),
    setProfile: (profile) => set({ profile }),

    switchProfile: async (id) => {
      const r = await shell().run("Switching profile…", () => vh.switchProfile(id));
      if (!r) return;
      set({ profile: r.profile, profiles: r.profiles, scan: r.scan, selected: null, settings: get().settings && { ...get().settings!, activeProfile: id } });
      shell().toast("success", `Switched to ${r.profile.name}.`);
    },

    setEnabled: async (keys, enabled) => {
      const p = get().profile;
      if (!p || !keys.length) return;
      const scan = await shell().run(enabled ? "Turning on…" : "Turning off…", () => vh.setEnabled(p.id, keys, enabled));
      if (scan) set({ scan });
    },

    remove: async (keys) => {
      const p = get().profile;
      if (!p || !keys.length) return;
      const scan = await shell().run("Removing…", () => vh.remove(p.id, keys));
      if (scan) set({ scan, selected: null });
    },

    install: async (requests, title = "Install") => {
      const p = get().profile;
      if (!p) return false;
      const plan = await shell().run("Working out dependencies…", () => vh.plan(p.id, requests));
      if (!plan) return false;
      return runPlan(plan, title);
    },

    updateMods: async (keys) => {
      const p = get().profile;
      if (!p) return;
      const plan = await shell().run("Checking for updates…", () => vh.planUpdates(p.id, keys ?? null));
      if (!plan) return;
      await runPlan(plan, keys?.length === 1 ? "Update" : "Update mods");
    },

    installLoader: async () => {
      const p = get().profile;
      if (!p) return;
      const r = await shell().run("Installing BepInEx…", () => vh.installLoader(p.id));
      if (r) {
        applyInstall(r);
        if (!r.errors.length) shell().toast("success", "BepInEx is installed.");
      }
    },

    launch: async (vanilla = false, join = false) => {
      const p = get().profile;
      if (!p) return;
      if (!vanilla && !(await usePacks.getState().beforeLaunch())) return;
      const label = vanilla ? "Starting Valheim without mods…" : "Starting Valheim…";
      useStore.setState({ busy: label });
      try {
        let r;
        try {
          r = await vh.launch(p.id, vanilla, false, join);
        } catch (e) {
          const msg = errorText(e);
          if (!msg.startsWith(FOREIGN)) throw e;
          const files = msg.slice(FOREIGN.length).split("\n");
          useStore.setState({ busy: null });
          const ok = await confirmAction(
            "Replace files in the game folder?",
            `To load this profile, the game folder needs this profile's copy of ${files.join(", ")}. The ones there now were not put there by this app (another mod manager, or a manual install). They are kept next to the new ones as .strata-backup and come back with Settings → Restore the vanilla game folder.`,
            "Replace",
          );
          if (!ok) return;
          useStore.setState({ busy: label });
          r = await vh.launch(p.id, vanilla, true, join);
        }
        for (const w of r.warnings) shell().toast("info", w);
        shell().toast("success", vanilla ? "Valheim is starting without mods." : `Valheim is starting with ${p.name}.`);
        set({ profile: { ...p, lastLaunched: Math.floor(Date.now() / 1000) } });
      } catch (e) {
        shell().toast("error", errorText(e));
      } finally {
        if (useStore.getState().busy === label) useStore.setState({ busy: null });
      }
    },

    saveSettings: async (s) => {
      const env = await shell().run("Saving settings…", () => vh.saveSettings(s));
      if (!env) return false;
      set({ settings: s, env });
      return true;
    },

    syncLinked: async (quiet) => {
      const p = get().profile;
      if (!p) return;
      try {
        const r = await vh.syncLinked(p.id);
        set({ scan: r.scan });
        if (r.synced.length) shell().toast("info", `Copied in the latest build of ${r.synced.join(", ")}.`);
      } catch (e) {
        if (!quiet) shell().toast("error", errorText(e));
      }
    },

    installFiles: async (paths) => {
      const p = get().profile;
      if (!p) return;
      for (const path of paths) {
        const info = await shell().run("Looking at the file…", () => vh.inspectFile(path));
        if (!info) continue;
        const shown = info.layout.slice(0, 12).join("\n") + (info.fileCount > 12 ? `\n… and ${info.fileCount - 12} more` : "");
        const kind = info.thunderstore
          ? "A Thunderstore package."
          : "Not a Thunderstore package, so its files are placed by their folder names (plugins, patchers, config), or else in plugins.";
        const ok = await confirmAction(`Install ${info.name}${info.version ? ` ${info.version}` : ""}?`, `${kind} Into ${p.name}:\n\n${shown}`, "Install");
        if (!ok) continue;
        const r = await shell().run(`Installing ${info.name}…`, () => vh.installFile(p.id, path));
        if (r) {
          applyInstall(r);
          shell().toast("success", `Installed ${info.name}.`);
        }
      }
    },
    applyResult: (r) => applyInstall(r),

    installNexus: async (modId, fileId, link) => {
      const p = get().profile;
      if (!p) return false;
      try {
        useStore.setState({ busy: "Downloading from Nexus Mods…" });
        const r = await vh.nexusInstall(p.id, modId, fileId, link ?? null);
        applyInstall(r);
        const m = r.profile.mods.find((x) => x.nexus?.modId === modId);
        shell().toast("success", `Installed ${m?.displayName ?? "the mod"} ${m?.version ?? ""} from Nexus Mods.`);
        return true;
      } catch (e) {
        const msg = errorText(e);
        if (!link && msg.includes("Premium")) {
          shell().toast("info", "Nexus Mods only lets Premium members download directly. On the page that opens, click Mod Manager Download and it comes back here.");
          await vh.nexusOpenDownload(modId, fileId).catch(() => {});
        } else {
          shell().toast("error", msg);
        }
        return false;
      } finally {
        useStore.setState({ busy: null });
      }
    },

    handleLinks: async () => {
      const links = await vh_takeLinks();
      for (const link of links) {
        if (/^strata:\/\/auth\b/i.test(link.trim())) {
          await useAuthor.getState().finishSignIn(link);
          continue;
        }
        if (/^strata:\/\/modpack\b/i.test(link.trim())) {
          await usePacks.getState().offerModpack(link);
          continue;
        }
        if (/^strata:\/\//i.test(link.trim())) {
          await offerSource(link);
          continue;
        }
        const p = get().profile;
        if (!p) return;
        const info = await shell().run("Reading the Nexus link…", () => vh.nexusLinkInfo(link));
        if (!info) continue;
        const ok = await confirmAction(
          `Install ${info.modName}?`,
          `${info.fileName}${info.version ? ` ${info.version}` : ""} from Nexus Mods, into ${p.name}.`,
          "Install",
        );
        if (ok) await get().installNexus(info.link.modId, info.link.fileId, link);
      }
    },

    checkNexusUpdates: async () => {
      const p = get().profile;
      if (!p) return;
      const ups = await shell().run("Checking Nexus Mods for updates…", () => vh.nexusUpdates(p.id));
      if (!ups) return;
      if (!ups.length) {
        shell().toast("success", "Your Nexus mods are up to date.");
        return;
      }
      const ok = await confirmAction(
        `${ups.length} Nexus mod update${ups.length === 1 ? "" : "s"}`,
        ups.map((u) => `${u.name} → ${u.version || "newer file"}`).join("\n"),
        "Update",
      );
      if (!ok) return;
      for (const u of ups) if (!(await get().installNexus(u.modId, u.fileId))) break;
    },

    refreshSources: async (force) => {
      try {
        set({ sources: await vh.refreshSources(force) });
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },
  };
});

export function profileHas(s: Pick<VStore, "profile">, fullName: string) {
  return s.profile?.mods.find((m) => m.fullName.toLowerCase() === fullName.toLowerCase());
}
