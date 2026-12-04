import { create } from "zustand";
import { api, errorText, type ModRow, type Origin, type PackApplied, type PackSource, type PackStatus } from "../api";
import { packageName } from "../format";
import { useShell } from "../shell/store";
import { choose, confirmAction, prompt } from "../components/ui";
import { gameUi } from "../games/registry";
import { switchProfile } from "../pages/Profiles";

/** The key a modpack knows an installed mod by. */
export function packKey(m: ModRow): string {
  return m.fetch?.source === "nexus" ? `nexus:${m.fetch.id}` : m.package.toLowerCase();
}

interface PackState {
  /** The active profile's modpack and what its newest revision changes; null when it follows none. */
  status: PackStatus | null;
  profileId: string | null;
  checking: boolean;
  checkedAt: number;
  reviewing: boolean;
  /** Looks for a new revision; with `auto` on, applies it when nothing needs the subscriber's say. */
  check: (quiet?: boolean) => Promise<void>;
  review: () => Promise<void>;
  closeReview: () => void;
  apply: (choices: Record<string, boolean>, quiet?: boolean) => Promise<boolean>;
  setOptions: (auto: boolean, mirror: boolean) => Promise<void>;
  unlink: () => Promise<void>;
  subscribe: (origin: Origin, name: string) => Promise<void>;
  /** A modpack link or page address: asks for a profile name, adds the mod sources the modpack needs, and follows it. */
  offerModpack: (link: string) => Promise<void>;
  addSources: (sources: PackSource[]) => Promise<boolean>;
  /** Before a launch, offers an update of the profile's modpack that is already known (it never
   * waits on the network). False cancels the launch. */
  beforeLaunch: () => Promise<boolean>;
}

const shell = () => useShell.getState();
const game = () => gameUi(useShell.getState().game);
/** The active game's profile in use. */
export const active = () => game().profiles.active();
export const gameName = () => useShell.getState().games.find((g) => g.id === useShell.getState().game)?.name ?? "The game";

export function packTitle(o: Origin): string {
  return (o.kind === "package" ? packageName(o.fullName) : o.name).replace(/_/g, " ");
}

export function changeCount(s: PackStatus | null): number {
  if (!s) return 0;
  return s.plan.mods.length + s.plan.files.reduce((n, f) => n + (f.action === "settings" ? f.settings.length : 1), 0);
}

function hasUpdate(s: PackStatus | null): s is PackStatus & { latest: string } {
  return !!s?.latest && s.latest !== s.applied && changeCount(s) > 0;
}

export const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

export function packLink(server: string, owner: string, name: string): string {
  const q = new URLSearchParams({ server, community: game().modpacks!.community, owner, name });
  return `strata://modpack?${q}`;
}

async function afterApply(r: PackApplied, quiet: boolean) {
  await game().modpacks!.changed(r.profile);
  if (r.problems.length) shell().toast("error", `Some changes did not work and will be offered again: ${r.problems.join("; ")}`);
  if (r.nexus.length && !quiet) {
    const names = r.nexus.map((n) => n.name).join(", ");
    const ok = await confirmAction(
      "Download from Nexus Mods",
      `Nexus Mods only lets Premium members download directly, so ${names} still need${r.nexus.length === 1 ? "s" : ""} a download. On each page that opens, click Mod Manager Download and it comes back here.`,
      "Open the pages",
    );
    if (ok) for (const n of r.nexus) await game().modpacks!.openNexus(n.modId, n.fileId).catch(() => {});
  }
}

export const usePacks = create<PackState>((set, get) => ({
  status: null,
  profileId: null,
  checking: false,
  checkedAt: 0,
  reviewing: false,

  check: async (quiet = true) => {
    const p = active();
    if (!p?.modpack || p.publishes) {
      set({ status: null, profileId: p?.id ?? null });
      return;
    }
    if (get().checking) return;
    if (get().profileId !== p.id) set({ status: null });
    set({ checking: true, profileId: p.id });
    let take: PackStatus | null = null;
    try {
      const status = await api.packCheck(game().id, p.id);
      if (active()?.id !== p.id) return;
      set({ status, checkedAt: Date.now() });
      const newer = !!status?.latest && status.latest !== status.applied && !status.inUse && !status.error && !status.missingSources.length;
      // A version that changes nothing here is taken without asking, so the profile names the modpack's current version.
      if (newer && (changeCount(status) === 0 || (status.auto && !status.conflicts))) take = status;
    } catch (e) {
      if (!quiet) shell().toast("error", errorText(e));
    } finally {
      set({ checking: false });
    }
    // After the check has finished, so the check that follows the update can run.
    if (take) await get().apply(take.choices, true);
  },

  review: async () => {
    await get().check(false);
    if (get().status && changeCount(get().status) > 0) set({ reviewing: true });
    else shell().toast("success", "The profile matches the modpack.");
  },
  closeReview: () => set({ reviewing: false }),

  apply: async (choices, quiet = false) => {
    const s = get().status;
    const p = active();
    if (!s?.latest || !p) return false;
    const r = await shell().run(`Updating ${packTitle(s.origin)}…`, () => api.packApply(game().id, p.id, s.latest!, choices));
    set({ reviewing: false });
    if (!r) {
      await get().check(true);
      return false;
    }
    if (changeCount(s) > 0) shell().toast("success", `Updated ${packTitle(s.origin)} to version ${s.latest}.`);
    await afterApply(r, quiet);
    await get().check(true);
    return true;
  },

  setOptions: async (auto, mirror) => {
    const p = active();
    if (!p) return;
    try {
      await api.packSetOptions(game().id, p.id, auto, mirror);
      await get().check(true);
    } catch (e) {
      shell().toast("error", errorText(e));
    }
  },

  unlink: async () => {
    const p = active();
    const s = get().status;
    if (!p || !s) return;
    const ok = await confirmAction(
      `Stop following ${packTitle(s.origin)}?`,
      "The profile keeps its mods and settings but no longer gets the modpack's updates.",
      "Stop following",
      true,
    );
    if (!ok) return;
    const saved = await shell().run("Saving…", () => api.packUnlink(game().id, p.id).then(() => true));
    if (saved) {
      set({ status: null });
      await game().modpacks!.changed(p.id);
    }
  },

  subscribe: async (origin, name) => {
    const ui = game();
    const r = await shell().run(`Setting up ${name}…`, () => api.packSubscribe(ui.id, origin, name));
    if (!r) return;
    await afterApply(r, false);
    await switchProfile(ui, r.profile);
    shell().setView(ui.pages[0].id);
    const title = packTitle(origin);
    const made = active()?.name ?? name;
    shell().toast("success", `${made === title ? "This profile" : made} follows ${title} now; its updates arrive here.`);
  },

  offerModpack: async (link) => {
    const info = await shell().run("Reading the modpack…", () => api.packLinkInfo(game().id, link));
    if (!info) return;
    const title = packTitle(info.origin);
    if (!info.summary.latestRevision) {
      shell().toast("info", `${title} has nothing published yet.`);
      return;
    }
    const missing = info.missingSources;
    if (missing.length) {
      const names = missing.map((s) => `${s.name} (${s.api_base})`).join(", ");
      const ok = await confirmAction(
        `Add ${missing.length === 1 ? missing[0].name : plural(missing.length, "mod source")}?`,
        `${title} has mods from ${names}. ${missing.length === 1 ? "It is" : "They are"} added to your mod sources, next to Thunderstore.`,
        missing.length === 1 ? "Add source" : "Add sources",
      );
      if (!ok) return;
    }
    const already = info.following.length ? ` ${info.following.join(", ")} already follow${info.following.length === 1 ? "s" : ""} it.` : "";
    const name = await prompt(`Follow ${title}`, `A new profile gets the modpack's mods and settings, and its updates as they come out.${already} Name it:`, title);
    if (!name?.trim()) return;
    if (missing.length && !(await get().addSources(missing))) return;
    await get().subscribe(info.origin, name.trim());
  },

  addSources: (sources) => game().modpacks!.addSources(sources),

  beforeLaunch: async () => {
    const p = active();
    const s = get().status;
    if (!p || get().profileId !== p.id || !hasUpdate(s) || s.inUse || s.error) return true;
    const pick = await choose(
      `Version ${s.latest} of ${packTitle(s.origin)} is out`,
      `It has ${plural(changeCount(s), "change")} for ${p.name}${s.conflicts ? ", some to things you changed too" : ""}.`,
      [
        { label: "Launch anyway", value: "launch" },
        { label: "Update first", value: "update", kind: "primary" },
      ],
    );
    if (pick !== "update") return pick === "launch";
    if (s.auto && !s.conflicts && !s.missingSources.length) return get().apply(s.choices);
    set({ reviewing: true });
    return false;
  },
}));
