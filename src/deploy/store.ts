import { create, type StoreApi, type UseBoundStore } from "zustand";
import { api, errorText, withListedName, type GameId, type ProfileSummary, type Scan } from "../api";
import { confirmAction } from "../components/ui";
import { createModsStore, type ModsStore } from "../mods/store";
import { useShell } from "../shell/store";
import { deployApi, type DeployApi, type DeployLocation, type DeploySettings } from "./api";

interface Current {
  id: string;
  name: string;
}

interface State<S, E> {
  ready: boolean;
  loadError: string | null;
  env: E | null;
  settings: S | null;
  profiles: ProfileSummary[];
  profile: Current | null;
}

interface Actions<S> {
  init: () => Promise<void>;
  switchProfile: (id: string) => Promise<void>;
  /** After a modpack changed a profile: reloads the list, and the profile if it is in use. */
  reloadProfiles: (changed: string) => Promise<void>;
  setProfiles: (p: ProfileSummary[]) => void;
  launch: (vanilla?: boolean) => Promise<void>;
  setSettings: (s: S) => Promise<boolean>;
  /** Asks Nexus Mods for newer files of the profile's mods. */
  checkUpdates: (quiet?: boolean) => Promise<void>;
  installFiles: (paths: string[]) => Promise<void>;
  reinstall: (key: string) => Promise<void>;
  /** Puts the profile's mods in the order of `keys`; the last wins where they share files. */
  orderMods: (keys: string[]) => Promise<void>;
  deploy: () => Promise<void>;
  purge: () => Promise<void>;
  /** Installs a Nexus file; without Premium, sends the user to the file's page for an nxm:// link. */
  installNexus: (modId: number, fileId: number, link?: string) => Promise<boolean>;
  handleLinks: (links: string[]) => Promise<void>;
}

export type GameStore<S, E> = UseBoundStore<StoreApi<State<S, E> & Actions<S>>>;

/** What a game adds to the shared steps. */
export interface DeployHooks {
  /** After a profile was loaded: at start, on a switch, and after a modpack changed it. */
  loaded?: (switched: boolean) => Promise<void>;
  /** Before a launch with mods; false stops it. */
  beforeLaunch?: () => Promise<boolean>;
}

export interface Deploy<S extends DeploySettings = DeploySettings, E extends DeployLocation = DeployLocation> {
  game: GameId;
  api: DeployApi<S, E>;
  useGame: GameStore<S, E>;
  useMods: ModsStore;
}

const shell = () => useShell.getState();

/** The stores of a game whose mods Strata keeps in a mods folder and puts into the game folder. */
export function createDeploy<S extends DeploySettings, E extends DeployLocation>(game: GameId, hooks: DeployHooks = {}): Deploy<S, E> {
  const d = deployApi<S, E>(game);
  const useMods = createModsStore(game);
  const mods = () => useMods.getState();
  const gameName = () => shell().games.find((g) => g.id === game)?.name ?? game;
  let loading: Promise<void> | null = null;

  const open = async (id: string, profiles: ProfileSummary[]): Promise<Current> => {
    const scan = await api.modsScan(game, id);
    mods().show(id, scan);
    return { id, name: profiles.find((p) => p.id === id)?.name ?? id };
  };

  /** Runs an install that may stop to ask the mod's installer questions, and shows its scan. */
  const installing = async (label: string, f: (profile: string) => Promise<{ scan: Scan; errors: string[] }>): Promise<boolean> => {
    const p = useGame.getState().profile;
    if (!p) return false;
    const r = await shell().run(label, () => f(p.id));
    if (!r) return false;
    mods().applyResult(r);
    return true;
  };

  const useGame: GameStore<S, E> = create<State<S, E> & Actions<S>>((set, get) => ({
    ready: false,
    loadError: null,
    env: null,
    settings: null,
    profiles: [],
    profile: null,

    init: async () => {
      // React runs mount effects twice in development; one load at a time.
      if (loading) return loading;
      loading = (async () => {
        try {
          const i = await d.init();
          set({ env: i.env, settings: i.settings, profiles: i.profiles });
          const profile = await open(i.active, i.profiles);
          set({ ready: true, loadError: null, profile });
          await hooks.loaded?.(false);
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
        await api.switchProfile(game, id);
        return open(id, get().profiles);
      });
      if (!profile) return;
      const s = get().settings;
      set({ profile, settings: s && { ...s, activeProfile: id } });
      await hooks.loaded?.(true);
      shell().toast("success", `Switched to ${profile.name}. Its mods are in the game folder.`);
      void get().checkUpdates(true);
    },

    reloadProfiles: async (changed) => {
      try {
        const profiles = await api.profiles(game);
        if (get().profile?.id !== changed) return get().setProfiles(profiles);
        set({ profiles, profile: await open(changed, profiles) });
        await hooks.loaded?.(true);
      } catch (e) {
        shell().toast("error", errorText(e));
      }
    },

    setProfiles: (profiles) => set((s) => ({ profiles, profile: withListedName(s.profile, profiles) })),

    launch: async (vanilla = false) => {
      const p = get().profile;
      if (!p) return;
      if (!vanilla && hooks.beforeLaunch && !(await hooks.beforeLaunch())) return;
      const r = await shell().run(`Starting ${gameName()}…`, () => api.launch(game, p.id, { vanilla }));
      if (r === undefined) return;
      for (const w of r.warnings) shell().toast("error", w);
      shell().toast("success", vanilla ? `${gameName()} is starting without mods.` : `${gameName()} is starting with ${p.name}.`);
      await mods().rescan(true);
    },

    setSettings: async (s) => {
      const env = await shell().run("Saving settings…", () => d.saveSettings(s));
      if (!env) return false;
      set({ settings: s, env });
      await mods().rescan(true);
      return true;
    },

    checkUpdates: async (quiet) => {
      const p = get().profile;
      if (!p || !mods().scan?.mods.some((m) => m.fetch?.source === "nexus")) return;
      try {
        const scan = quiet ? await d.checkUpdates(p.id) : await shell().run("Checking Nexus Mods for updates…", () => d.checkUpdates(p.id));
        if (!scan || get().profile?.id !== p.id) return;
        mods().setScan(scan);
        const n = scan.mods.filter((m) => m.latest).length;
        if (!quiet) shell().toast(n ? "info" : "success", n ? `${n} mod${n === 1 ? " has" : "s have"} a newer file.` : "Your mods are up to date.");
      } catch (e) {
        if (!quiet) shell().toast("error", errorText(e));
      }
    },

    installFiles: async (paths) => {
      for (const path of paths) {
        const name = path.split(/[\\/]/).pop() ?? path;
        await installing(`Installing ${name}…`, (p) => d.installFile(p, path));
      }
    },

    reinstall: async (key) => {
      const name = mods().scan?.mods.find((m) => m.key === key)?.name ?? key;
      await installing(`Reinstalling ${name}…`, (p) => d.reinstall(p, key));
    },

    orderMods: async (keys) => {
      const p = get().profile;
      if (!p) return;
      const scan = await shell().run("Moving…", () => d.orderMods(p.id, keys));
      if (scan) mods().setScan(scan);
    },

    deploy: async () => {
      const r = await shell().run("Putting the mods in the game folder…", () => d.deploy());
      if (!r) return;
      await mods().rescan(true);
      shell().toast(r.blocked.length ? "error" : "success", r.blocked.length ? `${r.blocked.length} file${r.blocked.length === 1 ? "" : "s"} could not go in. See the Mods page.` : `The game folder is up to date (${r.placed} placed, ${r.removed} taken out).`);
    },

    purge: async () => {
      const ok = await confirmAction(
        "Take the mods out of the game folder?",
        `Every file Strata put in ${gameName()}'s folder is removed, and the game's own files they replaced come back. Any change to the mods, or the next launch, puts them back.`,
        "Take out",
      );
      if (!ok) return;
      const r = await shell().run("Taking the mods out…", () => d.purge());
      if (!r) return;
      await mods().rescan(true);
      shell().toast("success", `Took ${r.removed} file${r.removed === 1 ? "" : "s"} out of the game folder.`);
    },

    installNexus: async (modId, fileId, link) => {
      const p = get().profile;
      if (!p) return false;
      const job = shell().startJob("Downloading from Nexus Mods…");
      try {
        mods().applyResult(await d.nexusInstall(p.id, modId, fileId, link ?? null));
        return true;
      } catch (e) {
        const msg = errorText(e);
        if (!link && msg.includes("Premium")) {
          shell().toast("info", "Nexus Mods only lets Premium members download directly. On the page that opens, click Mod Manager Download and it comes back here.");
          await d.nexusOpenDownload(modId, fileId).catch(() => {});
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
        const p = get().profile;
        if (!p) return;
        const info = await shell().run("Reading the Nexus link…", () => d.nexusLinkInfo(link));
        if (!info) continue;
        const ok = await confirmAction(`Install ${info.modName}?`, `${info.fileName}${info.version ? ` ${info.version}` : ""} from Nexus Mods, into ${p.name}.`, "Install");
        if (ok) await get().installNexus(info.modId, info.fileId, link);
      }
    },
  }));

  return { game, api: d, useGame, useMods };
}
