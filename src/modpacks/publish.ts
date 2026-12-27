import { create } from "zustand";
import { api, errorText, type AuthorStatus, type ModhostAccount, type PushOutcome, type SettingRef } from "../api";
import { useShell } from "../shell/store";
import { choose } from "../components/ui";
import { gameUi } from "../games/registry";
import { active, packTitle, usePacks } from "./follow";

/** Live sync waits this long after the last change, so a burst of edits becomes one revision. */
const SETTLE_MS = 10_000;

interface AuthorState {
  /** The active profile's published modpack and what is not published yet; null when it publishes none. */
  status: AuthorStatus | null;
  profileId: string | null;
  checking: boolean;
  pushing: boolean;
  /** Live sync waits after the author put off deciding about a version published from elsewhere, until they publish from Review. */
  held: boolean;
  reviewing: boolean;
  choosing: boolean;
  /** The profile the publish dialog is open for. */
  publishing: string | null;
  accounts: ModhostAccount[];
  /** The sign-in dialog: its server, and the state of a sign-in waiting for the browser (null to sign in with an API token). */
  signIn: { state: string | null; server: string } | null;
  check: () => Promise<void>;
  /** After a change to the profile: checks soon, and with live sync on publishes once changes settle. */
  schedule: () => void;
  push: (changelog: string, quiet?: boolean) => Promise<boolean>;
  setReviewing: (on: boolean) => void;
  setChoosing: (on: boolean) => void;
  setPublishing: (id: string | null) => void;
  loadAccounts: () => Promise<void>;
  startSignIn: (server: string) => Promise<void>;
  signInWithToken: (server: string) => void;
  /** Finishes a sign-in with the code the page showed or its strata://auth link. */
  finishSignIn: (code: string) => Promise<ModhostAccount | null>;
  /** Shows what a publish brought back; true when it was published. */
  outcome: (r: PushOutcome, title: string, retry: () => Promise<boolean>) => Promise<boolean>;
}

const shell = () => useShell.getState();
const game = () => gameUi(useShell.getState().game);
let soon: number | undefined;
let settled: number | undefined;

export const sameSetting = (a: SettingRef, b: SettingRef) => a.path === b.path && a.section === b.section && a.key === b.key;

export function editCount(s: AuthorStatus | null): number {
  if (!s) return 0;
  const { mods, files, order, environment } = s.edits;
  return mods.length + files.length + (order ? 1 : 0) + (environment ? 1 : 0);
}

export const useAuthor = create<AuthorState>((set, get) => ({
  status: null,
  profileId: null,
  checking: false,
  pushing: false,
  held: false,
  reviewing: false,
  choosing: false,
  publishing: null,
  accounts: [],
  signIn: null,

  check: async () => {
    const p = active();
    if (!p?.publishes) {
      set({ status: null, profileId: p?.id ?? null });
      return;
    }
    if (get().checking) return;
    if (get().profileId !== p.id) set({ status: null, held: false });
    set({ checking: true, profileId: p.id });
    try {
      const status = await api.packAuthorStatus(game().id, p.id);
      if (active()?.id === p.id) set({ status });
    } catch (e) {
      shell().toast("error", errorText(e));
    } finally {
      set({ checking: false });
    }
  },

  schedule: () => {
    if (!active()?.publishes) return;
    window.clearTimeout(soon);
    window.clearTimeout(settled);
    soon = window.setTimeout(() => get().check(), 1500);
    settled = window.setTimeout(async () => {
      await get().check();
      const s = get().status;
      if (s?.auto && editCount(s) && !s.newFiles.length && !s.inUse && s.signedIn && !get().reviewing && !get().held) await get().push(s.changelog, true);
    }, SETTLE_MS);
  },

  push: async (changelog, quiet = false) => {
    const p = active();
    const s = get().status;
    if (!p || !s || get().pushing) return false;
    if (!quiet) set({ held: false });
    // Stays set while the author decides what to do about a newer version, so live sync cannot ask twice.
    set({ pushing: true });
    try {
      const title = packTitle(s.origin);
      const r = await api.packPush(game().id, p.id, changelog, false);
      const done = await get().outcome(r, title, async () => get().outcome(await api.packPush(game().id, p.id, changelog, true), title, async () => false));
      if (done) set({ reviewing: false });
      if (!quiet && r.outcome === "unchanged") shell().toast("info", "Nothing to publish: the modpack matches the profile.");
      return done;
    } catch (e) {
      shell().toast("error", errorText(e));
      return false;
    } finally {
      set({ pushing: false });
      await get().check();
    }
  },

  outcome: async (r, title, retry) => {
    if (r.outcome === "published") {
      await game().modpacks!.changed(active()?.id ?? "");
      shell().toast("success", `Published version ${r.revision} of ${title}.`);
      return true;
    }
    if (r.outcome !== "taken") return false;
    const p = active();
    const publishing = !!p?.publishes;
    const pick = await choose(
      publishing ? `${title} has a newer version` : `${title} exists already`,
      publishing
        ? `Version ${r.latest} was published from somewhere else since this profile last published. Replace it with this profile, or follow it from now on (your changes stay as your own).`
        : `There is a modpack with that name on the server, at version ${r.latest}. Replace it with this profile?`,
      [
        ...(publishing ? [{ label: "Follow it instead", value: "follow" }] : []),
        { label: "Replace it", value: "replace", kind: "danger" as const },
      ],
    );
    if (pick === "replace") return retry();
    if (!pick && publishing) set({ held: true });
    if (pick === "follow" && p) {
      const ok = await shell().run("Saving…", () => api.packFollowInstead(game().id, p.id).then(() => true));
      if (ok) {
        set({ status: null });
        await game().modpacks!.changed(p.id);
        await usePacks.getState().review();
      }
    }
    return false;
  },

  setReviewing: (on) => set({ reviewing: on }),
  setChoosing: (on) => set({ choosing: on }),
  setPublishing: (id) => set({ publishing: id }),

  loadAccounts: async () => {
    try {
      set({ accounts: await api.modhostAccounts() });
    } catch (e) {
      shell().toast("error", errorText(e));
    }
  },

  startSignIn: async (server) => {
    const state = await shell().run("Opening the browser…", () => api.modhostSignIn(server));
    if (state) set({ signIn: { state, server } });
  },
  signInWithToken: (server) => set({ signIn: { state: null, server } }),

  finishSignIn: async (code) => {
    const a = await shell().run("Signing in…", () => api.modhostFinishSignIn(get().signIn?.state ?? null, code));
    if (!a) return null;
    set({ signIn: null });
    await get().loadAccounts();
    shell().toast("success", `Signed in to ${a.server} as ${a.name}.`);
    get().schedule();
    return a;
  },
}));

