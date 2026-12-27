import { create, type StoreApi, type UseBoundStore } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, FOREIGN, withListedName, type GameId, type ProfileSummary, type Scan } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "../components/ui";
import { bepApi, sourceId, type BepApi, type BepEnv, type BepLoader, type BepProfile, type BepSettings, type SourceStatus } from "./api";
import { createModsStore, type ModsStore } from "../mods/store";

interface State {
  ready: boolean;
  loadError: string | null;
  env: BepEnv | null;
  settings: BepSettings | null;
  profiles: ProfileSummary[];
  profile: BepProfile | null;
  sources: SourceStatus[];
  dataDir: string;
}

interface Actions {
  init: () => Promise<void>;
  switchProfile: (id: string) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  setProfile: (p: BepProfile) => void;
  /** Reloads the profile list, and the active profile when `changed` is it. */
  reloadProfiles: (changed: string) => Promise<void>;
  installLoader: () => Promise<void>;
  /** `join` is the profile whose running server to join: the game starts with that profile. */
  launch: (vanilla?: boolean, join?: string) => Promise<void>;
  saveSettings: (s: BepSettings) => Promise<boolean>;
  refreshSources: (force: boolean) => Promise<void>;
  /** Copies in linked local mods that were rebuilt, then rescans. */
  syncLinked: (quiet?: boolean) => Promise<void>;
  /** Installs archives or folders (picked or dropped on the window), after showing what they hold. */
  installFiles: (paths: string[]) => Promise<void>;
  /** Installs a Nexus file; without Premium, sends the user to the file's page for an nxm:// link. */
  installNexus: (modId: number, fileId: number, link?: string) => Promise<boolean>;
  /** Links handed to the app, after asking: nxm:// from Nexus Mods' "Mod Manager Download" button,
   * strata:// from a Strata Mod Host server's "Add to Strata Modmanager" button. */
  handleLinks: (links: string[]) => Promise<void>;
  checkNexusUpdates: () => Promise<void>;
}

export type BepStore = UseBoundStore<StoreApi<State & Actions>>;

/** What sets a BepInEx game apart in its pages. */
export interface BepGame {
  game: GameId;
  name: string;
  /** Its Thunderstore community. */
  community: string;
  /** Its program, for "Where … is." */
  exe: string;
  loader: BepLoader;
  /** Can start straight into a server (`+connect`), and has a console (`-console`). */
  joins?: boolean;
}

export interface Bep extends BepGame {
  api: BepApi;
  useGame: BepStore;
  useMods: ModsStore;
  /** Whether a package is the mod loader. */
  isLoader: (fullName: string) => boolean;
}

const shell = () => useShell.getState();

/** The stores of a BepInEx game. */
export function createBep(g: BepGame): Bep {
  const { game, name } = g;
  const vh = bepApi(game);
  const useMods = createModsStore(game);
  const mods = () => useMods.getState();
  let listening = false;
  let initRun: Promise<void> | null = null;

  const useGame: BepStore = create<State & Actions>((set, get) => {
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
      const count = `${n.toLocaleString()} ${info.community === g.community ? `${name} ` : ""}package${n === 1 ? "" : "s"}`;
      const from = info.community === g.community ? info.url : `${info.url} (community ${info.community})`;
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
          listen<{ game: GameId; sources: SourceStatus[] }>("bepinex-sources", (e) => e.payload.game === game && set({ sources: e.payload.sources }));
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
          const profiles = await api.profiles(game);
          if (get().profile?.id !== changed) return set({ profiles });
          const [profile, scan] = await Promise.all([vh.getProfile(changed), api.modsScan(game, changed)]);
          mods().show(changed, scan);
          set({ profiles, profile });
        } catch (e) {
          shell().toast("error", errorText(e));
        }
      },

      switchProfile: async (id) => {
        const r = await shell().run("Switching profile…", async () => {
          await api.switchProfile(game, id);
          const [profile, scan] = await Promise.all([vh.getProfile(id), api.modsScan(game, id)]);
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
        const r = await shell().run(`Installing ${g.loader.name}…`, () => vh.installLoader(p.id));
        if (r) {
          mods().applyResult(r);
          if (!r.errors.length) shell().toast("success", `${g.loader.name} is installed.`);
        }
      },

      launch: async (vanilla = false, joining) => {
        const current = get().profile;
        const p = joining ? get().profiles.find((x) => x.id === joining) : current;
        if (!p) return;
        const join = !!joining;
        const label = vanilla ? `Starting ${name} without mods…` : `Starting ${name}…`;
        let job = shell().startJob(label);
        try {
          let r;
          try {
            r = await api.launch(game, p.id, { vanilla, join });
          } catch (e) {
            const msg = errorText(e);
            if (!msg.startsWith(FOREIGN)) throw e;
            const files = msg.slice(FOREIGN.length).split("\n");
            job.end();
            const ok = await confirmAction(
              "Replace files in the game folder?",
              `To load this profile, the game folder needs this profile's copy of ${files.join(", ")}. The ones there now were not put there by this app (another mod manager, or a manual install). They are kept next to the new ones as .strata-backup and come back with Settings → Restore the vanilla game folder.`,
              "Replace",
            );
            if (!ok) return;
            job = shell().startJob(label);
            r = await api.launch(game, p.id, { vanilla, join, replaceForeign: true });
          }
          for (const w of r.warnings) shell().toast("info", w);
          shell().toast("success", vanilla ? `${name} is starting without mods.` : `${name} is starting with ${p.name}.`);
          if (current?.id === p.id) set({ profile: { ...current, lastLaunched: Math.floor(Date.now() / 1000) } });
        } catch (e) {
          shell().toast("error", errorText(e));
        } finally {
          job.end();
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
            : "Not a Thunderstore package, so its files are placed by their folder names (${g.loader.folders}), or else in plugins.";
          const ok = await confirmAction(`Install ${info.name}${info.version ? ` ${info.version}` : ""}?`, `${kind} Into ${p.name}:\n\n${shown}`, "Install");
          if (!ok) continue;
          const r = await shell().run(`Installing ${info.name}…`, () => vh.installFile(p.id, path));
          if (r) mods().applyResult(r);
        }
      },

      installNexus: async (modId, fileId, link) => {
        const p = get().profile;
        if (!p) return false;
        const job = shell().startJob("Downloading from Nexus Mods…");
        try {
          mods().applyResult(await vh.nexusInstall(p.id, modId, fileId, link ?? null));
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
          job.end();
        }
      },

      handleLinks: async (links) => {
        for (const link of links) {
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
        const ups = await shell().run("Checking Nexus Mods for updates…", () => api.sourceUpdates(game, rows.map((m) => m.fetch!)));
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

  return { ...g, api: vh, useGame, useMods, isLoader: (n) => g.loader.packages.includes(n.toLowerCase()) };
}

export function installedPackage(scan: Scan | null, fullName: string) {
  const n = fullName.toLowerCase();
  return scan?.mods.find((m) => m.installedBy === "strata" && m.package.toLowerCase() === n);
}

