import { createElement } from "react";
import { create } from "zustand";
import { api, errorText, type Origin, type PackApplied, type PackSource, type PackStatus, type ProfileSummary } from "../api";
import { packageName } from "../format";
import { useShell } from "../shell/store";
import { choose, confirmAction, prompt } from "../components/ui";
import { PackHeader } from "../components/parts";
import { gameUi, type GameUi } from "../games/registry";
import { switchProfile } from "../pages/Profiles";
import { showPending } from "../mods/PendingDialog";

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

export function packTitle(o: Origin): string {
  if (o.kind === "code") return o.name;
  return (o.kind === "package" ? packageName(o.fullName) : o.name).replace(/_/g, " ");
}

/** The modpack a profile follows or publishes; one imported from a code has none. */
export const packOf = (p: ProfileSummary) => (p.modpack?.kind === "code" ? null : p.modpack);

export function changeCount(s: PackStatus | null): number {
  if (!s) return 0;
  const p = s.plan;
  return p.mods.length + p.files.reduce((n, f) => n + (f.action === "settings" ? f.settings.length : 1), 0) + (p.order ? 1 : 0) + (p.environment?.choice ? 1 : 0);
}

function hasUpdate(s: PackStatus | null): s is PackStatus & { latest: string } {
  return !!s?.latest && s.origin.kind !== "code" && s.latest !== s.applied && changeCount(s) > 0;
}

/** What a file that a modpack carries for the profile itself is; undefined for a settings file. */
export const fileName = (path: string) => game().modpacks?.fileNames?.[path];

export const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** A few names, then how many more. */
export function someOf(names: string[], shown = 4): string {
  return names.length > shown ? `${names.slice(0, shown).join(", ")} and ${names.length - shown} more` : names.join(", ");
}

export function packLink(server: string, owner: string, name: string): string {
  const q = new URLSearchParams({ server, community: game().modpacks!.community, owner, name });
  return `strata://modpack?${q}`;
}

async function afterApply(ui: GameUi, r: PackApplied, quiet: boolean) {
  await ui.modpacks!.changed(r.profile);
  if (r.problems.length) shell().toast("error", `Some changes did not work and will be offered again: ${r.problems.join("; ")}`);
  if (!quiet) showPending(ui.id, r.profile, r.pending);
}

/** Shows a profile just made from a modpack or a code. */
export async function showNew(ui: GameUi, r: PackApplied) {
  await afterApply(ui, r, false);
  await switchProfile(ui, r.profile);
  shell().setView(ui.pages[0].id);
}

/** Asks to add the mod sources that `title` has mods from. */
export function confirmSources(title: string, missing: PackSource[]): Promise<boolean> {
  const names = missing.map((s) => `${s.name} (${s.api_base})`).join(", ");
  return confirmAction(
    `Add ${missing.length === 1 ? missing[0].name : plural(missing.length, "mod source")}?`,
    `${title} has mods from ${names}. ${missing.length === 1 ? "It is" : "They are"} added to your mod sources.`,
    missing.length === 1 ? "Add source" : "Add sources",
  );
}

/** Starts the game the way every game does: first offers an update of the profile's modpack that is already known. */
export async function launchWith(ui: GameUi, run: () => unknown) {
  if (ui.modpacks && !(await usePacks.getState().beforeLaunch())) return;
  await run();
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
    else shell().toast("success", `The profile matches the ${get().status?.origin.kind === "code" ? "code" : "modpack"}.`);
  },
  closeReview: () => set({ reviewing: false }),

  apply: async (choices, quiet = false) => {
    const s = get().status;
    const p = active();
    const ui = game();
    if (!s?.latest || !p) return false;
    // The update rewrites the profile, so a draft of it would overwrite the update when saved.
    const draft = shell().unsaved;
    if (draft && (quiet || !(await draft.ask()))) return false;
    const code = s.origin.kind === "code";
    const r = await shell().run(`${code ? "Importing" : "Updating"} ${packTitle(s.origin)}…`, () => api.packApply(ui.id, p.id, s.latest!, choices));
    set({ reviewing: false });
    if (!r) {
      await get().check(true);
      return false;
    }
    // Without the modpack's game version, the engine holds every install and update.
    const env = s.plan.environment;
    const held = env?.choice && !choices.environment ? s.plan.mods.filter((m) => m.version && choices[m.id]).length : 0;
    if (held) shell().toast("success", `Version ${s.latest} of ${packTitle(s.origin)} is applied, except ${plural(held, "mod")} that ${held === 1 ? "waits" : "wait"} until you switch to ${env!.to}.`);
    else if (code) {
      if (!r.problems.length && !r.pending.length) shell().toast("success", `The rest of ${packTitle(s.origin)} is installed.`);
    } else if (changeCount(s) > 0) shell().toast("success", `Updated ${packTitle(s.origin)} to version ${s.latest}.`);
    await afterApply(ui, r, quiet);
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
    const code = s.origin.kind === "code";
    const ok = await confirmAction(
      code ? "Leave out what is not installed?" : `Stop following ${packTitle(s.origin)}?`,
      code ? `The profile stays as it is, and the rest of what the code for ${packTitle(s.origin)} has is no longer offered.` : "The profile keeps its mods and settings but no longer gets the modpack's updates.",
      code ? "Leave out" : "Stop following",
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
    await showNew(ui, r);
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
    if (missing.length && !(await confirmSources(title, missing))) return;
    const already = info.following.length ? ` ${info.following.join(", ")} already follow${info.following.length === 1 ? "s" : ""} it.` : "";
    const intro = info.origin.kind === "modhost" ? createElement(PackHeader, { pack: info.summary }) : undefined;
    const name = await prompt(`Follow ${title}`, `A new profile gets the modpack's mods and settings, and its updates as they come out.${already} Name it:`, title, intro);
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
