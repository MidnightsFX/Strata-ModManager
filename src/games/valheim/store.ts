import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, FOREIGN, withListedName, type ProfileSummary, type Scan } from "../../api";
import { useShell } from "../../shell/store";
import { confirmAction } from "../../components/ui";
import { sourceId, vh, type SourceStatus, type VEnv, type VProfile, type VSettings } from "./api";
import { usePacks } from "../../modpacks/follow";
import { useAuthor } from "../../modpacks/publish";
import { createModsStore } from "../../mods/store";

export const useValheimMods = createModsStore("valheim");
const mods = () => useValheimMods.getState();

interface VState {
  ready: boolean;
  loadError: string | null;
  env: VEnv | null;
  settings: VSettings | null;
  profiles: ProfileSummary[];
  profile: VProfile | null;
  sources: SourceStatus[];
  dataDir: string;
}

interface VActions {
  init: () => Promise<void>;
  switchProfile: (id: string) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  setProfile: (p: VProfile) => void;
  /** Reloads the profile list, and the active profile when `changed` is it. */
  reloadProfiles: (changed: string) => Promise<void>;
  installLoader: () => Promise<void>;
  launch: (vanilla?: boolean, join?: boolean) => Promise<void>;
  saveSettings: (s: VSettings) => Promise<boolean>;
  refreshSources: (force: boolean) => Promise<void>;
  /** Copies in linked local mods that were rebuilt, then rescans. */
  syncLinked: (quiet?: boolean) => Promise<void>;
  /** Installs archives or folders (picked or dropped on the window), after showing what they hold. */
  installFiles: (paths: string[]) => Promise<void>;
  /** Installs a Nexus file; without Premium, sends the user to the file's page for an nxm:// link. */
  installNexus: (modId: number, fileId: number, link?: string) => Promise<boolean>;
  /** Links handed to the app, after asking: nxm:// from Nexus Mods' "Mod Manager Download" button,
   * strata:// from a Strata Mod Host server's "Add to Strata Modmanager" and modpack "Subscribe in Strata" buttons. */
  handleLinks: () => Promise<void>;
  checkNexusUpdates: () => Promise<void>;
}

export type VStore = VState & VActions;

const shell = () => useShell.getState();

let listening = false;
const vh_takeLinks = () => api.takePendingLinks("valheim").catch(() => [] as string[]);
let initRun: Promise<void> | null = null;

export const useValheim = create<VStore>((set, get) => {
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
    sources: [],
    dataDir: "",

    init: async () => {
      if (!listening) {
        listening = true;
        listen<SourceStatus[]>("vh-sources", (e) => set({ sources: e.payload }));
      }
      // React runs mount effects twice in development; one load at a time.
      initRun ??= vh
        .init()
        .then((d) => {
          mods().show(d.profile.id, d.scan);
          set({ ready: true, loadError: null, env: d.env, settings: d.settings, profiles: d.profiles, profile: d.profile, sources: d.sources, dataDir: d.dataDir });
        })
        .catch((e) => set({ loadError: errorText(e) }))
        .finally(() => (initRun = null));
      await initRun;
    },

    setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),
    setProfile: (profile) => set({ profile }),
    reloadProfiles: async (changed) => {
      try {
        const profiles = await api.profiles("valheim");
        if (get().profile?.id !== changed) return set({ profiles });
        const [profile, scan] = await Promise.all([vh.getProfile(changed), api.modsScan("valheim", changed)]);
        mods().show(changed, scan);
        set({ profiles, profile });
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },

    switchProfile: async (id) => {
      const r = await shell().run("Switching profile…", async () => {
        await api.switchProfile("valheim", id);
        const [profile, scan] = await Promise.all([vh.getProfile(id), api.modsScan("valheim", id)]);
        return { profile, scan };
      });
      if (!r) return;
      mods().show(id, r.scan);
      set({ profile: r.profile, settings: get().settings && { ...get().settings!, activeProfile: id } });
      shell().toast("success", `Switched to ${r.profile.name}.`);
    },

    installLoader: async () => {
      const p = get().profile;
      if (!p) return;
      const r = await shell().run("Installing BepInEx…", () => vh.installLoader(p.id));
      if (r) {
        mods().applyResult(r);
        if (!r.errors.length) shell().toast("success", "BepInEx is installed.");
      }
    },

    launch: async (vanilla = false, join = false) => {
      const p = get().profile;
      if (!p) return;
      if (!vanilla && !(await usePacks.getState().beforeLaunch())) return;
      const label = vanilla ? "Starting Valheim without mods…" : "Starting Valheim…";
      useShell.setState({ busy: label });
      try {
        let r;
        try {
          r = await api.launch("valheim", p.id, { vanilla, join });
        } catch (e) {
          const msg = errorText(e);
          if (!msg.startsWith(FOREIGN)) throw e;
          const files = msg.slice(FOREIGN.length).split("\n");
          useShell.setState({ busy: null });
          const ok = await confirmAction(
            "Replace files in the game folder?",
            `To load this profile, the game folder needs this profile's copy of ${files.join(", ")}. The ones there now were not put there by this app (another mod manager, or a manual install). They are kept next to the new ones as .strata-backup and come back with Settings → Restore the vanilla game folder.`,
            "Replace",
          );
          if (!ok) return;
          useShell.setState({ busy: label });
          r = await api.launch("valheim", p.id, { vanilla, join, replaceForeign: true });
        }
        for (const w of r.warnings) shell().toast("info", w);
        shell().toast("success", vanilla ? "Valheim is starting without mods." : `Valheim is starting with ${p.name}.`);
        set({ profile: { ...p, lastLaunched: Math.floor(Date.now() / 1000) } });
      } catch (e) {
        shell().toast("error", errorText(e));
      } finally {
        if (useShell.getState().busy === label) useShell.setState({ busy: null });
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
        mods().setScan(r.scan);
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
          mods().applyResult(r);
          shell().toast("success", `Installed ${info.name}.`);
        }
      }
    },

    installNexus: async (modId, fileId, link) => {
      const p = get().profile;
      if (!p) return false;
      try {
        useShell.setState({ busy: "Downloading from Nexus Mods…" });
        const r = await vh.nexusInstall(p.id, modId, fileId, link ?? null);
        mods().applyResult(r);
        const m = installedNexus(r.scan, modId);
        shell().toast("success", `Installed ${m?.name ?? "the mod"} ${m?.version ?? ""} from Nexus Mods.`);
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
        useShell.setState({ busy: null });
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
      const rows = mods().scan?.mods.filter((m) => m.fetch?.source === "nexus") ?? [];
      const ups = await shell().run("Checking Nexus Mods for updates…", () => api.sourceUpdates("valheim", rows.map((m) => m.fetch!)));
      if (!ups) return;
      if (!ups.length) {
        shell().toast("success", "Your Nexus mods are up to date.");
        return;
      }
      const ok = await confirmAction(
        `${ups.length} Nexus mod update${ups.length === 1 ? "" : "s"}`,
        ups.map((u) => `${rows.find((m) => m.fetch!.id === u.current.id)?.name ?? u.current.id} → ${u.version || "newer file"}`).join("\n"),
        "Update",
      );
      if (!ok) return;
      for (const u of ups) if (!(await get().installNexus(Number(u.latest.id), Number(u.latest.version)))) break;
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

export function installedPackage(scan: Scan | null, fullName: string) {
  const n = fullName.toLowerCase();
  return scan?.mods.find((m) => m.installedBy === "strata" && m.package.toLowerCase() === n);
}

export function installedNexus(scan: Scan | null, modId: number) {
  return scan?.mods.find((m) => m.fetch?.source === "nexus" && m.fetch.id === String(modId));
}
